//! Orchestrator for the Option A image import pipeline (JPG/PNG images with external/manual georeferencing).
//!
//! Option A Pipeline Execution Flow:
//! 1. Fast-fail validation (file size, magic bytes signature, pixel dimensions, CRS bounds).
//! 2. Streaming copy of the original file to the storage folder with cancellation support (`CancellationToken`).
//! 3. Georeference coordinate extraction from World File (.jgw/.pgw) or Sidecar JSON.
//! 4. Memory-efficient image decompression and downscaling (IDCT-scaling for JPEG / row-by-row PNG).
//! 5. Adaptive display compression (producing an optimized derivative display file).
//! 6. RAII staging & atomic writing of image metadata to the layer registry.
//!
//! Functions:
//! - `execute_import_option_a`: Main orchestration function for Option A image import from validation to layer registration.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::constants::{
    DISPLAY_TARGET_DIMENSION_PX, MAX_IMAGE_DIMENSION_PX, MAX_IMAGE_FILE_SIZE_BYTES,
    MAX_OPTION_A_PIXELS, MAX_PROGRESSIVE_JPEG_PIXELS,
};
use crate::modules::module_03::ortho_source::job_manager::{
    save_job_record, CancellationToken, JobRegistrationGuard, StagingGuard,
};
use crate::modules::module_03::ortho_source::pipeline::adaptive_encoder_io::adaptive_encode_display;
use crate::modules::module_03::ortho_source::pipeline::image_decoder_io::{
    decode_and_scale_jpeg_idct, decode_and_scale_png, detect_jpeg_progressive_and_dimensions,
};
use crate::modules::module_03::ortho_source::pipeline::pipeline_validation_logic::{
    check_disk_space_preflight, stream_copy_with_cancellation, validate_image_dimensions,
    validate_magic_bytes, validate_wgs84_bounds,
};
use crate::modules::module_03::ortho_source::store::{commit_imported_ortho, get_images_dir};
use crate::modules::module_03::ortho_source::types::{
    BoundsMetadata, ImageCategory, ImportDualModePayload, JobRecord, StoredImageMetadata,
    TechnicalMetadata,
};
use crate::modules::module_03::ortho_source::{exif_reader, sidecar_reader, world_file_reader};

/// Orchestrates Option A import execution asynchronously.
pub fn execute_import_option_a(
    store: &MapStore,
    job_id: &str,
    payload: ImportDualModePayload,
    cancel_token: CancellationToken,
) -> Result<StoredImageMetadata, OrthoImportError> {
    let _job_guard = JobRegistrationGuard::new(job_id.to_string());
    let source_path = PathBuf::from(&payload.file_path);

    let update_progress = |stage: &str, pct: f64, msg: &str| {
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
    };

    // 1. VALIDATION STAGE
    update_progress("validasi", 5.0, "Memvalidasi berkas dan koordinat...");
    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    if !source_path.is_file() {
        return Err(OrthoImportError::FileKorup(format!(
            "Image file not found on disk: {}",
            source_path.display()
        )));
    }

    let source_size_bytes = fs::metadata(&source_path)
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

    let ext = validate_magic_bytes(&source_path)
        .map_err(|e| OrthoImportError::FormatTidakDidukung(e.to_string()))?;

    // Fast-fail check for dimensions, 144 MP limit, and progressive JPEG > 40 MP
    let (orig_width, orig_height) = if ext == "jpg" {
        let (is_prog, w, h) = detect_jpeg_progressive_and_dimensions(&source_path)?;
        let total_pixels = w as u64 * h as u64;
        if is_prog && total_pixels > MAX_PROGRESSIVE_JPEG_PIXELS {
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
        if total_pixels > MAX_OPTION_A_PIXELS
            || w > MAX_IMAGE_DIMENSION_PX
            || h > MAX_IMAGE_DIMENSION_PX
        {
            return Err(OrthoImportError::MelebihiBatas {
                width: w,
                height: h,
                max_dimension: MAX_IMAGE_DIMENSION_PX,
                message: format!(
                    "JPEG dimensions {}x{} exceed the 144 MP safety limit.",
                    w, h
                ),
            });
        }
        (w, h)
    } else {
        let (w, h) = validate_image_dimensions(&source_path)
            .map_err(|e| OrthoImportError::FileKorup(e.to_string()))?;
        let total_pixels = w as u64 * h as u64;
        if total_pixels > MAX_OPTION_A_PIXELS
            || w > MAX_IMAGE_DIMENSION_PX
            || h > MAX_IMAGE_DIMENSION_PX
        {
            return Err(OrthoImportError::MelebihiBatas {
                width: w,
                height: h,
                max_dimension: MAX_IMAGE_DIMENSION_PX,
                message: format!("PNG dimensions {}x{} exceed the 144 MP safety limit.", w, h),
            });
        }
        (w, h)
    };

    // Determine Bounding Box (Hierarchy: World File -> Sidecar JSON -> Manual)
    let (bounds, bounds_source, detected_crs_code, bounds_warning) = if let Some(world_file) =
        world_file_reader::find_candidate_world_file(&source_path)
    {
        let prj = world_file_reader::find_candidate_prj_file(&source_path);
        match world_file_reader::read_world_file_envelope(
            &world_file,
            prj.as_deref(),
            orig_width,
            orig_height,
        ) {
            Ok(wf_res) => (
                wf_res.bounds,
                "world_file".to_string(),
                wf_res.detected_crs,
                None,
            ),
            Err(e) => {
                if let Some(ref manual) = payload.manual_bounds {
                    let b =
                        validate_wgs84_bounds(manual.west, manual.south, manual.east, manual.north)
                            .map_err(|err| {
                                OrthoImportError::KoordinatTidakValid(err.to_string())
                            })?;
                    (
                        b,
                        "manual_fallback".to_string(),
                        4326u32,
                        Some(format!(
                            "Failed to read World File: {}. Falling back to manual coordinate bounds.",
                            e.user_friendly_message()
                        )),
                    )
                } else {
                    return Err(e);
                }
            }
        }
    } else if let Some(sidecar_file) = sidecar_reader::find_candidate_sidecar_file(&source_path) {
        match sidecar_reader::read_sidecar_envelope(&sidecar_file) {
            Ok(s_bounds) => (s_bounds, "sidecar_json".to_string(), 4326u32, None),
            Err(e) => {
                if let Some(ref manual) = payload.manual_bounds {
                    let b =
                        validate_wgs84_bounds(manual.west, manual.south, manual.east, manual.north)
                            .map_err(|err| {
                                OrthoImportError::KoordinatTidakValid(err.to_string())
                            })?;
                    (
                        b,
                        "manual_fallback".to_string(),
                        4326u32,
                        Some(format!(
                            "Failed to read Sidecar JSON: {}. Falling back to manual coordinate bounds.",
                            e.user_friendly_message()
                        )),
                    )
                } else {
                    return Err(e);
                }
            }
        }
    } else if let Some(ref manual) = payload.manual_bounds {
        let b = validate_wgs84_bounds(manual.west, manual.south, manual.east, manual.north)
            .map_err(|e| OrthoImportError::KoordinatTidakValid(e.to_string()))?;
        (b, "manual".to_string(), 4326u32, None)
    } else {
        return Err(OrthoImportError::KoordinatTidakValid(
            "No georeference coordinate information found (World File / Sidecar JSON) and no manual coordinates were provided."
                .to_string(),
        ));
    };

    // Extract EXIF (drone camera point only)
    let exif_meta = exif_reader::read_exif_metadata(&source_path).unwrap_or(None);
    let orient_warning = exif_reader::check_exif_orientation_warning(&source_path);
    let pipeline_warnings: Vec<String> = [bounds_warning, orient_warning]
        .into_iter()
        .flatten()
        .collect();

    // Prepare safe RAII Staging Guard
    // Technical reason for `let mut staging_guard`: `StagingGuard::commit(&mut self)` disarms auto-cleanup upon successful rename.
    let mut staging_guard = StagingGuard::for_job(job_id)?;
    let staging_dir = staging_guard.staging_dir().to_path_buf();
    fs::create_dir_all(&staging_dir).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to create staging folder: {}", e))
    })?;

    // Preflight disk space check
    check_disk_space_preflight(&staging_dir, source_size_bytes, payload.save_original)?;

    // 2. STREAMING ORIGINAL COPY STAGE
    let normalized_ext = if ext == "png" { "png" } else { "jpg" };
    let original_staging_file = staging_dir.join(format!("original.{}", normalized_ext));

    if payload.save_original {
        update_progress("salin_asli", 15.0, "Menyalin berkas citra asli...");
        stream_copy_with_cancellation(
            &source_path,
            &original_staging_file,
            &cancel_token,
            |pct| {
                let overall = 15.0 + (pct * 0.20); // 15% to 35%
                update_progress("salin_asli", overall, "Menyalin berkas citra asli...");
            },
        )?;
    }

    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    // 3. DECODE & DOWNSCALING STAGE
    update_progress(
        "dekompresi",
        40.0,
        "Mendekompresi dan meresampling citra...",
    );

    let (dynamic_image, has_alpha) = if ext == "jpg" {
        let rgb = decode_and_scale_jpeg_idct(&source_path, DISPLAY_TARGET_DIMENSION_PX)?;
        (image::DynamicImage::ImageRgb8(rgb), false)
    } else {
        decode_and_scale_png(&source_path, DISPLAY_TARGET_DIMENSION_PX)?
    };

    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    // 4. ADAPTIVE DISPLAY LOOP STAGE (JPEG <= 5 MiB, PNG alpha <= 10 MiB)
    update_progress(
        "loop_adaptif",
        70.0,
        "Mengoptimalkan ukuran berkas display...",
    );
    let encode_res =
        adaptive_encode_display(&dynamic_image, &staging_dir, has_alpha, Some(&cancel_token))?;

    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    // 5. POINT OF NO RETURN STAGE: FOLDER RENAME & ATOMIC REGISTRATION
    update_progress(
        "registrasi",
        90.0,
        "Mendaftarkan layer dan menyimpan metadata...",
    );

    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let image_id = format!("ortho_{}", now_ms);
    let final_image_dir = get_images_dir().join(&image_id);

    // Assemble TechnicalMetadata & StoredImageMetadata to persist into the SQLite `ortho_image` table
    let tech_meta = TechnicalMetadata {
        schema_version: 1,
        image_id: image_id.clone(),
        import_mode: "A".to_string(),
        source_format: ext.clone(),
        source_filename: payload.custom_filename.clone().unwrap_or_else(|| {
            source_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("ortho_image")
                .to_string()
        }),
        source_dimensions: [orig_width, orig_height],
        display_dimensions: encode_res.final_dimensions,
        source_file_size_bytes: source_size_bytes,
        display_file_size_bytes: encode_res.display_size_bytes,
        display_format: encode_res.format.clone(),
        bounds: BoundsMetadata {
            south: bounds[0][0],
            west: bounds[0][1],
            north: bounds[1][0],
            east: bounds[1][1],
            source: bounds_source,
        },
        source_crs: if detected_crs_code == 4326 {
            "EPSG:4326 (WGS84)".to_string()
        } else {
            format!("EPSG:{}", detected_crs_code)
        },
        exif_summary: exif_meta,
        tiff_technical_details: None,
        imported_at: chrono::Utc::now().to_rfc3339(),
        warnings: encode_res
            .warnings
            .iter()
            .chain(pipeline_warnings.iter())
            .cloned()
            .collect(),
    };

    let final_size_bytes = if payload.save_original {
        source_size_bytes
    } else {
        encode_res.display_size_bytes
    };
    let final_ext = if payload.save_original {
        normalized_ext.to_string()
    } else {
        encode_res.format.clone()
    };

    let display_rel_url = format!(
        "/map_storage/images/{}/display.{}",
        image_id, encode_res.format
    );
    let original_rel_url = if payload.save_original {
        format!(
            "/map_storage/images/{}/original.{}",
            image_id, normalized_ext
        )
    } else {
        display_rel_url.clone()
    };

    let layer_name = payload
        .custom_filename
        .clone()
        .unwrap_or_else(|| tech_meta.source_filename.clone());

    let stored_meta = StoredImageMetadata {
        schema_version: 1,
        id: image_id.clone(),
        project_id:
            crate::modules::module_03::ortho_source::ortho_scope_logic::normalize_project_scope(
                payload.project_id.as_deref(),
            ),
        filename: layer_name.clone(),
        category: ImageCategory::Ortho,
        extension: final_ext,
        file_path: original_rel_url,
        size_bytes: final_size_bytes,
        dimensions: Some([orig_width, orig_height]),
        thumbnail_url: Some(display_rel_url),
        bounds: Some(bounds),
        aspect_ratio: Some(orig_width as f64 / orig_height as f64),
        display_size_bytes: Some(encode_res.display_size_bytes),
        display_dimensions: Some(encode_res.final_dimensions),
        warnings: Some(tech_meta.warnings.clone()),
        imported_at: Some(chrono::Utc::now().to_rfc3339()),
        updated_at: None,
        is_corrupted: Some(false),
    };

    // POINT OF NO RETURN: Rename binary staging folder to final destination
    fs::rename(&staging_dir, &final_image_dir).map_err(|e| {
        OrthoImportError::InternalError(format!(
            "Failed to move staging folder to final destination: {}",
            e
        ))
    })?;
    staging_guard.disarm(); // Disarm guard so the final folder is not deleted on drop

    // 6. COMPLETION STAGE: Save `ortho_image`, register `layer`, and complete `import_job` in 1 ACID transaction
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
