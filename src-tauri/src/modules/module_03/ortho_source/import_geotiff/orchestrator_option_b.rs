//! Orchestrator for the Option B image import pipeline (GeoTIFF images with internal georeference reading).

use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::geotiff_struct::{
    GeoTiffHeaderSummary, ResampledGeoTiffOutput, StretchAnalysis, ValidatedGeoTiffContext,
};
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::imaging::adaptive_encoder_io::adaptive_encode_display;
use crate::modules::module_03::ortho_source::imaging::adaptive_encoder_struct::AdaptiveEncodeResult;
use crate::modules::module_03::ortho_source::imaging::pipeline_validation_logic::{
    check_disk_space_preflight, stream_copy_with_cancellation, validate_wgs84_bounds,
};
use crate::modules::module_03::ortho_source::imaging::streaming_resampler_logic::{
    ChannelCount, StreamingResampler,
};
use crate::modules::module_03::ortho_source::import_geotiff::{
    compute_16bit_percentiles, extract_geotiff_georeference, extract_tiff_technical_details,
    find_best_overview_ifd, stream_geotiff_to_resampler, validate_geotiff_header_fast,
};
use crate::modules::module_03::ortho_source::job_manager::{
    save_job_record, CancellationToken, JobRegistrationGuard, StagingGuard,
};
use crate::modules::module_03::ortho_source::ortho_constants::DISPLAY_TARGET_DIMENSION_PX;
use crate::modules::module_03::ortho_source::ortho_scope_logic::normalize_project_scope;
use crate::modules::module_03::ortho_source::store::{commit_imported_ortho, get_images_dir};
use crate::modules::module_03::ortho_source::types::{
    BoundsMetadata, ImageCategory, ImportDualModePayload, JobRecord, StoredImageMetadata,
    TechnicalMetadata,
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

/// Resolves GeoTIFF bounds from internal tags or falls back to validated manual bounds.
fn resolve_geotiff_bounds(
    decoder: &mut tiff::decoder::Decoder<BufReader<File>>,
    width: u32,
    height: u32,
    payload: &ImportDualModePayload,
) -> Result<([[f64; 2]; 2], String, String), OrthoImportError> {
    match extract_geotiff_georeference(decoder, width, height) {
        Ok(georef) => Ok((georef.bounds, "geotiff".to_string(), georef.crs_string)),
        Err(err) => {
            let Some(ref manual) = payload.manual_bounds else {
                return Err(err);
            };
            let manual_b =
                validate_wgs84_bounds(manual.west, manual.south, manual.east, manual.north)
                    .map_err(|e| OrthoImportError::KoordinatTidakValid(e.to_string()))?;
            Ok((manual_b, "manual".to_string(), "Manual (WGS84)".to_string()))
        }
    }
}

/// Stage 1: Fast-fail validates GeoTIFF headers, extracts bounds and technical details.
fn validate_and_inspect_geotiff(
    source_path: &Path,
    payload: &ImportDualModePayload,
) -> Result<ValidatedGeoTiffContext, OrthoImportError> {
    if !source_path.is_file() {
        return Err(OrthoImportError::FileKorup(format!(
            "GeoTIFF file not found on disk: {}",
            source_path.display()
        )));
    }
    let source_size_bytes = fs::metadata(source_path)
        .map(|m| m.len())
        .map_err(|e| OrthoImportError::FileKorup(e.to_string()))?;

    let header_summary = validate_geotiff_header_fast(source_path)?;
    let (orig_width, orig_height) = (header_summary.width, header_summary.height);

    let file = File::open(source_path).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to open GeoTIFF file: {}", e))
    })?;
    // Technical reason for `let mut decoder`: `tiff::decoder::Decoder` requires `&mut self` to seek/read TIFF tags.
    let mut decoder = tiff::decoder::Decoder::new(BufReader::new(file))?;

    let (bounds, bounds_source, detected_crs_name) =
        resolve_geotiff_bounds(&mut decoder, orig_width, orig_height, payload)?;
    let tiff_details = extract_tiff_technical_details(&mut decoder, orig_width, orig_height)?;

    Ok(ValidatedGeoTiffContext {
        source_size_bytes,
        header_summary,
        bounds,
        bounds_source,
        detected_crs_name,
        tiff_details,
    })
}

/// Computes optional 16-bit contrast stretch bounds and user-facing warning message.
fn compute_optional_16bit_stretch(
    decoder: &mut tiff::decoder::Decoder<BufReader<File>>,
    header: &GeoTiffHeaderSummary,
) -> Result<StretchAnalysis, OrthoImportError> {
    if header.bit_depth != 16 {
        return Ok(StretchAnalysis {
            range: None,
            warning: None,
        });
    }
    let (lo, hi, is_full_range) = compute_16bit_percentiles(
        decoder,
        header.width,
        header.height,
        header.has_alpha,
        header.nodata_value,
    )?;
    if is_full_range {
        Ok(StretchAnalysis {
            range: Some((0.0, 65535.0)),
            warning: Some(
                "16-bit image detected as full-range; contrast stretch skipped (linear mapping)."
                    .to_string(),
            ),
        })
    } else {
        Ok(StretchAnalysis {
            range: Some((lo, hi)),
            warning: Some(format!(
                "16-bit contrast stretch applied: p0.5 = {:.1}, p99.5 = {:.1}",
                lo, hi
            )),
        })
    }
}

/// Selects a suitable overview sub-IFD if available, returning `(stream_w, stream_h, warning)`.
fn select_stream_ifd(
    decoder: &mut tiff::decoder::Decoder<BufReader<File>>,
    orig_width: u32,
    orig_height: u32,
) -> Result<(u32, u32, Option<String>), OrthoImportError> {
    let best_overview_ifd = find_best_overview_ifd(decoder)?;
    let Some(ifd_idx) = best_overview_ifd else {
        return Ok((orig_width, orig_height, None));
    };
    if decoder.seek_to_image(ifd_idx).is_ok() {
        if let Ok((ow, oh)) = decoder.dimensions() {
            if ow >= DISPLAY_TARGET_DIMENSION_PX || oh >= DISPLAY_TARGET_DIMENSION_PX {
                let warn = format!(
                    "Internal overview pyramid IFD {} ({}x{}) was used to accelerate display decompression.",
                    ifd_idx, ow, oh
                );
                return Ok((ow, oh, Some(warn)));
            }
        }
        let _ = decoder.seek_to_image(0);
    }
    Ok((orig_width, orig_height, None))
}

/// Stage 3: Streams GeoTIFF chunks into `StreamingResampler` and wraps the result as `DynamicImage`.
fn decode_and_resample_geotiff(
    source_path: &Path,
    header: &GeoTiffHeaderSummary,
    cancel_token: &CancellationToken,
) -> Result<ResampledGeoTiffOutput, OrthoImportError> {
    let file_stream = File::open(source_path).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to open file for streaming: {}", e))
    })?;
    // Technical reason for `let mut stream_decoder`: `tiff::decoder::Decoder` requires `&mut self` to read chunks & switch IFDs.
    let mut stream_decoder = tiff::decoder::Decoder::new(BufReader::new(file_stream))?;

    let t_sample_start = Instant::now();
    let stretch = compute_optional_16bit_stretch(&mut stream_decoder, header)?;
    let (u16_stretch, stretch_warning) = (stretch.range, stretch.warning);
    println!(
        "STAGE_TIMING|stage=sampling_16bit|ms={}",
        t_sample_start.elapsed().as_millis()
    );

    let has_alpha_or_nodata = header.has_alpha || header.nodata_value.is_some();
    let nodata_warning = (header.nodata_value.is_some() && !header.has_alpha).then(|| {
        "GeoTIFF black border / NoData pixels were converted to transparency (alpha channel)."
            .to_string()
    });
    let channel_type = if has_alpha_or_nodata {
        ChannelCount::Rgba
    } else {
        ChannelCount::Rgb
    };

    let t_stream_start = Instant::now();
    let (stream_w, stream_h, overview_warning) =
        select_stream_ifd(&mut stream_decoder, header.width, header.height)?;

    // Technical reason for `let mut resampler`: `StreamingResampler::push_row_*` requires `&mut self` to keep streaming RAM at O(1).
    let mut resampler = StreamingResampler::new(
        stream_w,
        stream_h,
        DISPLAY_TARGET_DIMENSION_PX,
        channel_type,
    )?;
    stream_geotiff_to_resampler(
        &mut stream_decoder,
        stream_w,
        stream_h,
        &mut resampler,
        u16_stretch,
        header.nodata_value,
        header.is_min_is_white,
        Some(cancel_token),
    )?;
    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    let resampled = resampler.finish()?;
    println!(
        "STAGE_TIMING|stage=decode_resample|ms={}",
        t_stream_start.elapsed().as_millis()
    );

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

    let warnings = [stretch_warning, nodata_warning, overview_warning]
        .into_iter()
        .flatten()
        .collect();
    Ok(ResampledGeoTiffOutput {
        dynamic_image,
        has_alpha_or_nodata,
        warnings,
    })
}

/// Pure: Assembles `(StoredImageMetadata, TechnicalMetadata, layer_name)` for Option B commit.
fn build_geotiff_commit_metadata(
    image_id: &str,
    source_path: &Path,
    payload: &ImportDualModePayload,
    ctx: ValidatedGeoTiffContext,
    encode_res: &AdaptiveEncodeResult,
    pipeline_warnings: &[String],
) -> (StoredImageMetadata, TechnicalMetadata, String) {
    let (orig_width, orig_height) = (ctx.header_summary.width, ctx.header_summary.height);
    let source_filename = payload.custom_filename.clone().unwrap_or_else(|| {
        source_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("geotiff_image")
            .to_string()
    });
    let all_warnings: Vec<String> = encode_res
        .warnings
        .iter()
        .chain(pipeline_warnings.iter())
        .cloned()
        .collect();

    let tech_meta = TechnicalMetadata {
        schema_version: 1,
        image_id: image_id.to_string(),
        import_mode: "B".to_string(),
        source_format: "geotiff".to_string(),
        source_filename: source_filename.clone(),
        source_dimensions: [orig_width, orig_height],
        display_dimensions: encode_res.final_dimensions,
        source_file_size_bytes: ctx.source_size_bytes,
        display_file_size_bytes: encode_res.display_size_bytes,
        display_format: encode_res.format.clone(),
        bounds: BoundsMetadata {
            south: ctx.bounds[0][0],
            west: ctx.bounds[0][1],
            north: ctx.bounds[1][0],
            east: ctx.bounds[1][1],
            source: ctx.bounds_source,
        },
        source_crs: ctx.detected_crs_name,
        exif_summary: None,
        tiff_technical_details: Some(ctx.tiff_details),
        imported_at: chrono::Utc::now().to_rfc3339(),
        warnings: all_warnings.clone(),
    };

    let display_rel_url = format!(
        "/map_storage/images/{}/display.{}",
        image_id, encode_res.format
    );
    let (final_size_bytes, final_ext, original_rel_url) = if payload.save_original {
        (
            ctx.source_size_bytes,
            "tif".to_string(),
            format!("/map_storage/images/{}/original.tif", image_id),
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
        dimensions: Some([orig_width, orig_height]),
        thumbnail_url: Some(display_rel_url),
        bounds: Some(ctx.bounds),
        aspect_ratio: Some(orig_width as f64 / orig_height as f64),
        display_size_bytes: Some(encode_res.display_size_bytes),
        display_dimensions: Some(encode_res.final_dimensions),
        warnings: Some(all_warnings),
        imported_at: Some(chrono::Utc::now().to_rfc3339()),
        updated_at: None,
        is_corrupted: Some(false),
    };
    (stored_meta, tech_meta, layer_name)
}

/// Stage 5 & 6: Moves staging dir to final path and commits SQLite records atomically.
fn finalize_and_commit_geotiff(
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
    Ok(stored_meta)
}

/// Orchestrates Option B (GeoTIFF -> Conversion) import execution asynchronously.
pub fn execute_import_option_b(
    store: &MapStore,
    job_id: &str,
    payload: ImportDualModePayload,
    cancel_token: CancellationToken,
) -> Result<StoredImageMetadata, OrthoImportError> {
    let _job_guard = JobRegistrationGuard::new(job_id.to_string());
    let source_path = PathBuf::from(&payload.file_path);
    let t_total_start = Instant::now();

    let t_header_start = Instant::now();
    save_running_progress(
        store,
        job_id,
        "validasi",
        5.0,
        "Memvalidasi header berkas GeoTIFF dan batas dimensi...",
    );
    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    let ctx = validate_and_inspect_geotiff(&source_path, &payload)?;
    // Technical reason for `let mut staging_guard`: `StagingGuard::disarm(&mut self)` disarms auto-cleanup upon rename.
    let mut staging_guard = StagingGuard::for_job(job_id)?;
    let staging_dir = staging_guard.staging_dir().to_path_buf();
    fs::create_dir_all(&staging_dir).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to create staging folder: {}", e))
    })?;
    check_disk_space_preflight(&staging_dir, ctx.source_size_bytes, payload.save_original)?;
    println!(
        "STAGE_TIMING|stage=header_georef|ms={}",
        t_header_start.elapsed().as_millis()
    );

    if payload.save_original {
        save_running_progress(
            store,
            job_id,
            "salin_asli",
            15.0,
            "Menyalin berkas GeoTIFF asli...",
        );
        let original_staging_file = staging_dir.join("original.tif");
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
                    "Menyalin berkas GeoTIFF asli...",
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
        "Mendekompresi tile GeoTIFF dan meresampling...",
    );
    let resampled = decode_and_resample_geotiff(&source_path, &ctx.header_summary, &cancel_token)?;

    save_running_progress(
        store,
        job_id,
        "loop_adaptif",
        70.0,
        "Mengoptimalkan ukuran berkas display GeoTIFF...",
    );
    let t_encode_start = Instant::now();
    let encode_res = adaptive_encode_display(
        &resampled.dynamic_image,
        &staging_dir,
        resampled.has_alpha_or_nodata,
        Some(&cancel_token),
    )?;
    println!(
        "STAGE_TIMING|stage=encode_display|ms={}",
        t_encode_start.elapsed().as_millis()
    );
    if cancel_token.is_cancelled() {
        return Err(OrthoImportError::Dibatalkan);
    }

    let t_write_start = Instant::now();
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
    let (stored_meta, tech_meta, layer_name) = build_geotiff_commit_metadata(
        &image_id,
        &source_path,
        &payload,
        ctx,
        &encode_res,
        &resampled.warnings,
    );
    let stored_meta = finalize_and_commit_geotiff(
        store,
        job_id,
        image_id,
        stored_meta,
        tech_meta,
        layer_name,
        &mut staging_guard,
    )?;

    println!(
        "STAGE_TIMING|stage=write_register|ms={}",
        t_write_start.elapsed().as_millis()
    );
    println!(
        "STAGE_TIMING|stage=total|ms={}",
        t_total_start.elapsed().as_millis()
    );
    Ok(stored_meta)
}
