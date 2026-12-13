//! Orchestrator for the Option B image import pipeline (GeoTIFF images with internal georeference reading).
//!
//! Option B Pipeline Execution Flow:
//! 1. Fast-fail GeoTIFF file header validation (TIFF magic bytes, IFD).
//! 2. Internal georeference extraction (ModelTiepoint, ModelPixelScale, CRS metadata).
//! 3. Buffered streaming copy of the original file with cancellation support (`CancellationToken`).
//! 4. Streaming per-strip / per-tile decompression with 16-bit percentile stretch and overview IFD acceleration.
//! 5. Adaptive display compression into a lightweight display file.
//! 6. RAII staging & atomic layer registration into the layer registry.
//!
//! Functions:
//! - `execute_import_option_b`: Main orchestration function for asynchronous Option B (GeoTIFF) image import.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::constants::DISPLAY_TARGET_DIMENSION_PX;
use crate::modules::module_03::ortho_source::geotiff_reader;
use crate::modules::module_03::ortho_source::job_manager::{
    save_job_record, CancellationToken, JobRegistrationGuard, StagingGuard,
};
use crate::modules::module_03::ortho_source::pipeline::adaptive_encoder_io::adaptive_encode_display;
use crate::modules::module_03::ortho_source::pipeline::pipeline_validation_logic::{
    check_disk_space_preflight, stream_copy_with_cancellation, validate_wgs84_bounds,
};
use crate::modules::module_03::ortho_source::store::{commit_imported_ortho, get_images_dir};
use crate::modules::module_03::ortho_source::streaming_resampler::{
    ChannelCount, StreamingResampler,
};
use crate::modules::module_03::ortho_source::types::{
    BoundsMetadata, ImageCategory, ImportDualModePayload, JobRecord, StoredImageMetadata,
    TechnicalMetadata,
};

/// Orchestrates Option B (GeoTIFF -> Conversion) import execution asynchronously.
pub fn execute_import_option_b(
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

    let t_total_start = Instant::now();

    // 1. FAST-FAIL VALIDATION STAGE BEFORE STAGING
    let t_header_start = Instant::now();
    update_progress(
        "validasi",
        5.0,
        "Memvalidasi header berkas GeoTIFF dan batas dimensi...",
    );
    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    if !source_path.is_file() {
        return Err(OrthoImportError::FileKorup(format!(
            "GeoTIFF file not found on disk: {}",
            source_path.display()
        )));
    }

    let source_size_bytes = fs::metadata(&source_path)
        .map(|m| m.len())
        .map_err(|e| OrthoImportError::FileKorup(e.to_string()))?;

    let header_summary = geotiff_reader::validate_geotiff_header_fast(&source_path)?;
    let (orig_width, orig_height) = (header_summary.width, header_summary.height);

    // Open file to read georeferencing and technical details
    let file = File::open(&source_path).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to open GeoTIFF file: {}", e))
    })?;
    // Technical reason for `let mut decoder`: `tiff::decoder::Decoder` requires `&mut self` to seek/read TIFF tags.
    let mut decoder = tiff::decoder::Decoder::new(BufReader::new(file))?;

    let georef_res =
        geotiff_reader::extract_geotiff_georeference(&mut decoder, orig_width, orig_height);

    let (bounds, bounds_source, detected_crs_name) = match georef_res {
        Ok(ref georef) => (
            georef.bounds,
            "geotiff".to_string(),
            georef.crs_string.clone(),
        ),
        Err(e) => {
            if let Some(ref manual) = payload.manual_bounds {
                let manual_b =
                    validate_wgs84_bounds(manual.west, manual.south, manual.east, manual.north)
                        .map_err(|err| OrthoImportError::KoordinatTidakValid(err.to_string()))?;
                (manual_b, "manual".to_string(), "Manual (WGS84)".to_string())
            } else {
                return Err(e);
            }
        }
    };

    let tiff_details =
        geotiff_reader::extract_tiff_technical_details(&mut decoder, orig_width, orig_height)?;

    // Prepare safe RAII Staging Guard
    // Technical reason for `let mut staging_guard`: `StagingGuard::commit(&mut self)` disarms auto-cleanup upon successful rename.
    let mut staging_guard = StagingGuard::for_job(job_id)?;
    let staging_dir = staging_guard.staging_dir().to_path_buf();
    fs::create_dir_all(&staging_dir).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to create staging folder: {}", e))
    })?;

    // Preflight disk space check
    check_disk_space_preflight(&staging_dir, source_size_bytes, payload.save_original)?;
    let t_header_ms = t_header_start.elapsed().as_millis();
    println!("STAGE_TIMING|stage=header_georef|ms={}", t_header_ms);

    // 2. STREAMING ORIGINAL COPY STAGE (IF THE "Save Original File" OPTION IS ENABLED)
    let original_staging_file = staging_dir.join("original.tif");
    if payload.save_original {
        update_progress("salin_asli", 15.0, "Menyalin berkas GeoTIFF asli...");
        stream_copy_with_cancellation(
            &source_path,
            &original_staging_file,
            &cancel_token,
            |pct| {
                let overall = 15.0 + (pct * 0.20); // 15% to 35%
                update_progress("salin_asli", overall, "Menyalin berkas GeoTIFF asli...");
            },
        )?;
    }

    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    // 3. DECODE & STREAMING RESAMPLING STAGE
    update_progress(
        "dekompresi",
        40.0,
        "Mendekompresi tile GeoTIFF dan meresampling...",
    );

    // Reopen decoder for streaming (fresh cursor position)
    let file_stream = File::open(&source_path).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to open file for streaming: {}", e))
    })?;
    // Technical reason for `let mut stream_decoder`: `tiff::decoder::Decoder` requires `&mut self` to read chunks & switch IFDs.
    let mut stream_decoder = tiff::decoder::Decoder::new(BufReader::new(file_stream))?;

    // 16-bit contrast stretch analysis when bit_depth == 16
    let t_sample_start = Instant::now();
    let (u16_stretch, stretch_warning) = if header_summary.bit_depth == 16 {
        let (lo, hi, is_full_range) = geotiff_reader::compute_16bit_percentiles(
            &mut stream_decoder,
            orig_width,
            orig_height,
            header_summary.has_alpha,
            header_summary.nodata_value,
        )?;
        if is_full_range {
            (
                Some((0.0, 65535.0)),
                Some(
                    "16-bit image detected as full-range; contrast stretch skipped (linear mapping)."
                        .to_string(),
                ),
            )
        } else {
            (
                Some((lo, hi)),
                Some(format!(
                    "16-bit contrast stretch applied: p0.5 = {:.1}, p99.5 = {:.1}",
                    lo, hi
                )),
            )
        }
    } else {
        (None, None)
    };
    let t_sample_ms = t_sample_start.elapsed().as_millis();
    println!("STAGE_TIMING|stage=sampling_16bit|ms={}", t_sample_ms);

    let has_alpha_or_nodata = header_summary.has_alpha || header_summary.nodata_value.is_some();
    let nodata_warning =
        (header_summary.nodata_value.is_some() && !header_summary.has_alpha).then(|| {
            "GeoTIFF black border / NoData pixels were converted to transparency (alpha channel)."
                .to_string()
        });
    let channel_type = if has_alpha_or_nodata {
        ChannelCount::Rgba
    } else {
        ChannelCount::Rgb
    };

    let t_stream_start = Instant::now();
    // Check whether a pyramid overview sub-IFD can be utilized
    let best_overview_ifd = geotiff_reader::find_best_overview_ifd(&mut stream_decoder)?;
    let overview_dims = best_overview_ifd.and_then(|ifd_idx| {
        stream_decoder.seek_to_image(ifd_idx).ok()?;
        let (ow, oh) = stream_decoder.dimensions().ok()?;
        if ow >= DISPLAY_TARGET_DIMENSION_PX || oh >= DISPLAY_TARGET_DIMENSION_PX {
            Some((ifd_idx, ow, oh))
        } else {
            let _ = stream_decoder.seek_to_image(0);
            None
        }
    });

    let (stream_w, stream_h, overview_warning) = match overview_dims {
        Some((ifd_idx, ow, oh)) => (
            ow,
            oh,
            Some(format!(
                "Internal overview pyramid IFD {} ({}x{}) was used to accelerate display decompression.",
                ifd_idx, ow, oh
            )),
        ),
        None => (orig_width, orig_height, None),
    };

    // Technical reason for `let mut resampler`: `StreamingResampler::push_row_*` requires `&mut self` to keep streaming RAM at O(1).
    let mut resampler = StreamingResampler::new(
        stream_w,
        stream_h,
        DISPLAY_TARGET_DIMENSION_PX,
        channel_type,
    )?;

    geotiff_reader::stream_geotiff_to_resampler(
        &mut stream_decoder,
        stream_w,
        stream_h,
        &mut resampler,
        u16_stretch,
        header_summary.nodata_value,
        header_summary.is_min_is_white,
        Some(&cancel_token),
    )?;

    let pipeline_warnings: Vec<String> = [stretch_warning, nodata_warning, overview_warning]
        .into_iter()
        .flatten()
        .collect();

    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    let resampled = resampler.finish()?;
    let t_stream_ms = t_stream_start.elapsed().as_millis();
    println!("STAGE_TIMING|stage=decode_resample|ms={}", t_stream_ms);

    let dynamic_image = if has_alpha_or_nodata {
        let rgba = image::RgbaImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError("Resampled RGBA buffer size mismatch".to_string())
            })?;
        image::DynamicImage::ImageRgba8(rgba)
    } else {
        let rgb = image::RgbImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError("Resampled RGB buffer size mismatch".to_string())
            })?;
        image::DynamicImage::ImageRgb8(rgb)
    };

    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    // 4. ADAPTIVE DISPLAY LOOP STAGE (JPEG <= 5 MiB, PNG alpha <= 10 MiB)
    update_progress(
        "loop_adaptif",
        70.0,
        "Mengoptimalkan ukuran berkas display GeoTIFF...",
    );
    let t_encode_start = Instant::now();
    let encode_res = adaptive_encode_display(
        &dynamic_image,
        &staging_dir,
        has_alpha_or_nodata,
        Some(&cancel_token),
    )?;
    let t_encode_ms = t_encode_start.elapsed().as_millis();
    println!("STAGE_TIMING|stage=encode_display|ms={}", t_encode_ms);

    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    // 5. POINT OF NO RETURN STAGE: FOLDER RENAME & ATOMIC REGISTRATION
    let t_write_start = Instant::now();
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
        import_mode: "B".to_string(),
        source_format: "geotiff".to_string(),
        source_filename: payload.custom_filename.clone().unwrap_or_else(|| {
            source_path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("geotiff_image")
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
        source_crs: detected_crs_name,
        exif_summary: None,
        tiff_technical_details: Some(tiff_details),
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
        "tif".to_string()
    } else {
        encode_res.format.clone()
    };

    let display_rel_url = format!(
        "/map_storage/images/{}/display.{}",
        image_id, encode_res.format
    );
    let original_rel_url = if payload.save_original {
        format!("/map_storage/images/{}/original.tif", image_id)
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
        message: "Impor GeoTIFF berhasil diselesaikan".to_string(),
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
            "Failed to save GeoTIFF metadata to SQLite (folder rolled back): {err}"
        )));
    }

    let t_write_ms = t_write_start.elapsed().as_millis();
    let t_total_ms = t_total_start.elapsed().as_millis();
    println!("STAGE_TIMING|stage=write_register|ms={}", t_write_ms);
    println!("STAGE_TIMING|stage=total|ms={}", t_total_ms);

    Ok(stored_meta)
}
