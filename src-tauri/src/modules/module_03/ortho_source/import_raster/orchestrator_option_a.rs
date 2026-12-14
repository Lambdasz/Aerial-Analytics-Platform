//! Orchestrator for the Option A image import pipeline (JPG/PNG images with external/manual georeferencing).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::exif_metadata_io;
use super::image_decoder_io::{
    decode_and_scale_jpeg_idct, decode_and_scale_png, detect_jpeg_progressive_and_dimensions,
};
use super::raster_import_struct::{ResolvedRasterGeoref, ValidatedRasterSource};
use super::sidecar_json_io;
use super::world_file_io;
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::imaging::adaptive_encoder_io::adaptive_encode_display;
use crate::modules::module_03::ortho_source::imaging::adaptive_encoder_struct::AdaptiveEncodeResult;
use crate::modules::module_03::ortho_source::imaging::pipeline_validation_logic::{
    check_disk_space_preflight, stream_copy_with_cancellation, validate_image_dimensions,
    validate_magic_bytes, validate_wgs84_bounds,
};
use crate::modules::module_03::ortho_source::job_manager::{
    save_job_record, CancellationToken, JobRegistrationGuard, StagingGuard,
};
use crate::modules::module_03::ortho_source::ortho_constants::{
    DISPLAY_TARGET_DIMENSION_PX, MAX_IMAGE_DIMENSION_PX, MAX_IMAGE_FILE_SIZE_BYTES,
    MAX_OPTION_A_PIXELS, MAX_PROGRESSIVE_JPEG_PIXELS,
};
use crate::modules::module_03::ortho_source::ortho_scope_logic::normalize_project_scope;
use crate::modules::module_03::ortho_source::store::{commit_imported_ortho, get_images_dir};
use crate::modules::module_03::ortho_source::types::{
    BoundsMetadata, ExifSummary, ImageCategory, ImportBoundsPayload, ImportDualModePayload,
    JobRecord, StoredImageMetadata, TechnicalMetadata,
};

/// Persists a running progress update for `job_id`.
fn save_running_progress(store: &MapStore, job_id: &str, stage: &str, pct: f64, msg: &str) {
    let record = JobRecord {
        job_id: job_id.to_string(),
        status: "running".to_string(),
        stage: stage.to_string(),
        progress_percent: pct,
        message: msg.to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        updated_at: chrono::Utc::now().to_rfc3339(),
        error: None,
        result_image_id: None,
    };
    let _ = save_job_record(store, &record);
}

/// Validates file existence, 50 MB size cap, magic bytes, and pixel/progressive limits.
fn validate_raster_source(source_path: &Path) -> Result<ValidatedRasterSource, OrthoImportError> {
    if !source_path.is_file() {
        return Err(OrthoImportError::FileKorup(format!(
            "Image file not found on disk: {}",
            source_path.display()
        )));
    }
    let source_size_bytes = fs::metadata(source_path)
        .map(|m| m.len())
        .map_err(|e| OrthoImportError::FileKorup(e.to_string()))?;
    if source_size_bytes > MAX_IMAGE_FILE_SIZE_BYTES {
        return Err(OrthoImportError::MelebihiBatas {
            width: 0,
            height: 0,
            max_dimension: 0,
            message: format!(
                "File size ({:.1} MB) exceeds the 50 MB maximum limit.",
                source_size_bytes as f64 / (1024.0 * 1024.0)
            ),
        });
    }

    let ext = validate_magic_bytes(source_path)
        .map_err(|e| OrthoImportError::FormatTidakDidukung(e.to_string()))?;
    let (orig_width, orig_height) = validate_raster_dimensions(source_path, &ext)?;

    Ok(ValidatedRasterSource {
        source_size_bytes,
        ext,
        orig_width,
        orig_height,
    })
}

/// Enforces Option A pixel/dimension limits and progressive JPEG 40 MP safety ceiling.
fn validate_raster_dimensions(
    source_path: &Path,
    ext: &str,
) -> Result<(u32, u32), OrthoImportError> {
    let (w, h, label) = if ext == "jpg" {
        let (is_prog, w, h) = detect_jpeg_progressive_and_dimensions(source_path)?;
        if is_prog && (w as u64 * h as u64) > MAX_PROGRESSIVE_JPEG_PIXELS {
            return Err(OrthoImportError::MelebihiBatas {
                width: w,
                height: h,
                max_dimension: 6324,
                message: format!(
                    "Progressive JPEG at {}x{} exceeds the 40 MP safety limit.",
                    w, h
                ),
            });
        }
        (w, h, "JPEG")
    } else {
        let (w, h) = validate_image_dimensions(source_path)
            .map_err(|e| OrthoImportError::FileKorup(e.to_string()))?;
        (w, h, "PNG")
    };

    if (w as u64 * h as u64) > MAX_OPTION_A_PIXELS
        || w > MAX_IMAGE_DIMENSION_PX
        || h > MAX_IMAGE_DIMENSION_PX
    {
        return Err(OrthoImportError::MelebihiBatas {
            width: w,
            height: h,
            max_dimension: MAX_IMAGE_DIMENSION_PX,
            message: format!(
                "{} dimensions {}x{} exceed the 144 MP safety limit.",
                label, w, h
            ),
        });
    }
    Ok((w, h))
}

/// Falls back to validated manual bounds when reading an external georef file fails.
fn fallback_to_manual_bounds(
    manual_bounds: Option<&ImportBoundsPayload>,
    source_label: &str,
    err: OrthoImportError,
) -> Result<ResolvedRasterGeoref, OrthoImportError> {
    let Some(manual) = manual_bounds else {
        return Err(err);
    };
    let bounds = validate_wgs84_bounds(manual.west, manual.south, manual.east, manual.north)
        .map_err(|e| OrthoImportError::KoordinatTidakValid(e.to_string()))?;
    Ok(ResolvedRasterGeoref {
        bounds,
        bounds_source: "manual_fallback".to_string(),
        crs_code: 4326,
        warning: Some(format!(
            "Failed to read {}: {}. Falling back to manual coordinate bounds.",
            source_label,
            err.user_friendly_message()
        )),
    })
}

/// Resolves Option A bounding box using hierarchy: World File -> Sidecar JSON -> Manual.
fn resolve_external_georeference(
    source_path: &Path,
    orig_width: u32,
    orig_height: u32,
    manual_bounds: Option<&ImportBoundsPayload>,
) -> Result<ResolvedRasterGeoref, OrthoImportError> {
    if let Some(world_file) = world_file_io::find_candidate_world_file(source_path) {
        let prj = world_file_io::find_candidate_prj_file(source_path);
        return match world_file_io::read_world_file_envelope(
            &world_file,
            prj.as_deref(),
            orig_width,
            orig_height,
        ) {
            Ok(wf) => Ok(ResolvedRasterGeoref {
                bounds: wf.bounds,
                bounds_source: "world_file".to_string(),
                crs_code: wf.detected_crs,
                warning: None,
            }),
            Err(err) => fallback_to_manual_bounds(manual_bounds, "World File", err),
        };
    }

    if let Some(sidecar_file) = sidecar_json_io::find_candidate_sidecar_file(source_path) {
        return match sidecar_json_io::read_sidecar_envelope(&sidecar_file) {
            Ok(bounds) => Ok(ResolvedRasterGeoref {
                bounds,
                bounds_source: "sidecar_json".to_string(),
                crs_code: 4326,
                warning: None,
            }),
            Err(err) => fallback_to_manual_bounds(manual_bounds, "Sidecar JSON", err),
        };
    }

    let Some(manual) = manual_bounds else {
        return Err(OrthoImportError::KoordinatTidakValid(
            "No georeference coordinate information found (World File / Sidecar JSON) and no manual coordinates were provided."
                .to_string(),
        ));
    };
    let bounds = validate_wgs84_bounds(manual.west, manual.south, manual.east, manual.north)
        .map_err(|e| OrthoImportError::KoordinatTidakValid(e.to_string()))?;
    Ok(ResolvedRasterGeoref {
        bounds,
        bounds_source: "manual".to_string(),
        crs_code: 4326,
        warning: None,
    })
}

/// Pure: Builds `(StoredImageMetadata, TechnicalMetadata, layer_name)` for Option A commit.
#[allow(clippy::too_many_arguments)]
fn build_raster_commit_metadata(
    image_id: &str,
    source_path: &Path,
    payload: &ImportDualModePayload,
    src: &ValidatedRasterSource,
    georef: ResolvedRasterGeoref,
    exif_meta: Option<ExifSummary>,
    encode_res: &AdaptiveEncodeResult,
    pipeline_warnings: &[String],
) -> (StoredImageMetadata, TechnicalMetadata, String) {
    let normalized_ext = if src.ext == "png" { "png" } else { "jpg" };
    let source_filename = payload.custom_filename.clone().unwrap_or_else(|| {
        source_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("ortho_image")
            .to_string()
    });
    let all_warnings: Vec<String> = encode_res
        .warnings
        .iter()
        .chain(pipeline_warnings.iter())
        .cloned()
        .collect();
    let source_crs = if georef.crs_code == 4326 {
        "EPSG:4326 (WGS84)".to_string()
    } else {
        format!("EPSG:{}", georef.crs_code)
    };

    let tech_meta = TechnicalMetadata {
        schema_version: 1,
        image_id: image_id.to_string(),
        import_mode: "A".to_string(),
        source_format: src.ext.clone(),
        source_filename: source_filename.clone(),
        source_dimensions: [src.orig_width, src.orig_height],
        display_dimensions: encode_res.final_dimensions,
        source_file_size_bytes: src.source_size_bytes,
        display_file_size_bytes: encode_res.display_size_bytes,
        display_format: encode_res.format.clone(),
        bounds: BoundsMetadata {
            south: georef.bounds[0][0],
            west: georef.bounds[0][1],
            north: georef.bounds[1][0],
            east: georef.bounds[1][1],
            source: georef.bounds_source,
        },
        source_crs,
        exif_summary: exif_meta,
        tiff_technical_details: None,
        imported_at: chrono::Utc::now().to_rfc3339(),
        warnings: all_warnings.clone(),
    };

    let display_rel_url = format!(
        "/map_storage/images/{}/display.{}",
        image_id, encode_res.format
    );
    let (final_size_bytes, final_ext, original_rel_url) = if payload.save_original {
        (
            src.source_size_bytes,
            normalized_ext.to_string(),
            format!(
                "/map_storage/images/{}/original.{}",
                image_id, normalized_ext
            ),
        )
    } else {
        (
            encode_res.display_size_bytes,
            encode_res.format.clone(),
            display_rel_url.clone(),
        )
    };
    let layer_name = payload.custom_filename.clone().unwrap_or(source_filename);

    let stored_meta = StoredImageMetadata {
        schema_version: 1,
        id: image_id.to_string(),
        project_id: normalize_project_scope(payload.project_id.as_deref()),
        filename: layer_name.clone(),
        category: ImageCategory::Ortho,
        extension: final_ext,
        file_path: original_rel_url,
        size_bytes: final_size_bytes,
        dimensions: Some([src.orig_width, src.orig_height]),
        thumbnail_url: Some(display_rel_url),
        bounds: Some(georef.bounds),
        aspect_ratio: Some(src.orig_width as f64 / src.orig_height as f64),
        display_size_bytes: Some(encode_res.display_size_bytes),
        display_dimensions: Some(encode_res.final_dimensions),
        warnings: Some(all_warnings),
        imported_at: Some(chrono::Utc::now().to_rfc3339()),
        updated_at: None,
        is_corrupted: Some(false),
    };
    (stored_meta, tech_meta, layer_name)
}

/// Moves staging folder to final destination and commits Option A records atomically.
fn finalize_and_commit_raster(
    store: &MapStore,
    job_id: &str,
    image_id: String,
    stored_meta: StoredImageMetadata,
    tech_meta: TechnicalMetadata,
    layer_name: String,
    staging_guard: &mut StagingGuard,
) -> Result<StoredImageMetadata, OrthoImportError> {
    let staging_dir = staging_guard.staging_dir().to_path_buf();
    let final_image_dir = get_images_dir().join(&image_id);

    fs::rename(&staging_dir, &final_image_dir).map_err(|e| {
        OrthoImportError::InternalError(format!(
            "Failed to move staging folder to final destination: {}",
            e
        ))
    })?;
    staging_guard.disarm();

    let final_record = JobRecord {
        job_id: job_id.to_string(),
        status: "completed".to_string(),
        stage: "selesai".to_string(),
        progress_percent: 100.0,
        message: "Impor citra berhasil diselesaikan".to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        updated_at: chrono::Utc::now().to_rfc3339(),
        error: None,
        result_image_id: Some(image_id),
    };
    if let Err(err) = commit_imported_ortho(
        store,
        &stored_meta,
        Some(&tech_meta),
        &layer_name,
        Some(&final_record),
    ) {
        let _ = fs::remove_dir_all(&final_image_dir);
        return Err(OrthoImportError::InternalError(format!(
            "Failed to save image metadata to SQLite (folder rolled back): {err}"
        )));
    }
    Ok(stored_meta)
}

/// Orchestrates Option A import execution asynchronously.
pub fn execute_import_option_a(
    store: &MapStore,
    job_id: &str,
    payload: ImportDualModePayload,
    cancel_token: CancellationToken,
) -> Result<StoredImageMetadata, OrthoImportError> {
    let _job_guard = JobRegistrationGuard::new(job_id.to_string());
    let source_path = PathBuf::from(&payload.file_path);

    save_running_progress(
        store,
        job_id,
        "validasi",
        5.0,
        "Memvalidasi berkas dan koordinat...",
    );
    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    let src = validate_raster_source(&source_path)?;
    let georef = resolve_external_georeference(
        &source_path,
        src.orig_width,
        src.orig_height,
        payload.manual_bounds.as_ref(),
    )?;

    let exif_meta = exif_metadata_io::read_exif_metadata(&source_path).unwrap_or(None);
    let orient_warning = exif_metadata_io::check_exif_orientation_warning(&source_path);
    let pipeline_warnings: Vec<String> = [georef.warning.clone(), orient_warning]
        .into_iter()
        .flatten()
        .collect();

    // Technical reason for `let mut staging_guard`: `StagingGuard::disarm(&mut self)` disarms auto-cleanup upon rename.
    let mut staging_guard = StagingGuard::for_job(job_id)?;
    let staging_dir = staging_guard.staging_dir().to_path_buf();
    fs::create_dir_all(&staging_dir).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to create staging folder: {}", e))
    })?;
    check_disk_space_preflight(&staging_dir, src.source_size_bytes, payload.save_original)?;

    let normalized_ext = if src.ext == "png" { "png" } else { "jpg" };
    if payload.save_original {
        save_running_progress(
            store,
            job_id,
            "salin_asli",
            15.0,
            "Menyalin berkas citra asli...",
        );
        let original_staging_file = staging_dir.join(format!("original.{}", normalized_ext));
        stream_copy_with_cancellation(
            &source_path,
            &original_staging_file,
            &cancel_token,
            |pct| {
                save_running_progress(
                    store,
                    job_id,
                    "salin_asli",
                    15.0 + (pct * 0.20),
                    "Menyalin berkas citra asli...",
                );
            },
        )?;
    }
    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    save_running_progress(
        store,
        job_id,
        "dekompresi",
        40.0,
        "Mendekompresi dan meresampling citra...",
    );
    let (dynamic_image, has_alpha) = if src.ext == "jpg" {
        let rgb = decode_and_scale_jpeg_idct(&source_path, DISPLAY_TARGET_DIMENSION_PX)?;
        (image::DynamicImage::ImageRgb8(rgb), false)
    } else {
        decode_and_scale_png(&source_path, DISPLAY_TARGET_DIMENSION_PX)?
    };
    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    save_running_progress(
        store,
        job_id,
        "loop_adaptif",
        70.0,
        "Mengoptimalkan ukuran berkas display...",
    );
    let encode_res =
        adaptive_encode_display(&dynamic_image, &staging_dir, has_alpha, Some(&cancel_token))?;
    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    save_running_progress(
        store,
        job_id,
        "registrasi",
        90.0,
        "Mendaftarkan layer dan menyimpan metadata...",
    );
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let image_id = format!("ortho_{}", now_ms);
    let (stored_meta, tech_meta, layer_name) = build_raster_commit_metadata(
        &image_id,
        &source_path,
        &payload,
        &src,
        georef,
        exif_meta,
        &encode_res,
        &pipeline_warnings,
    );
    finalize_and_commit_raster(
        store,
        job_id,
        image_id,
        stored_meta,
        tech_meta,
        layer_name,
        &mut staging_guard,
    )
}
