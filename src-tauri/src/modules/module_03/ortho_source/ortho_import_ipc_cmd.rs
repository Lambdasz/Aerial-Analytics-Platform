//! IPC command handlers (Tauri commands) for managing orthomosaic and raster imagery (Module 3).
//!
//! IPC Command Handlers:
//! - `list_ortho_images`: Retrieves the list of stored orthomosaic image metadata.
//! - `get_ortho_image`: Retrieves a single orthomosaic image by ID.
//! - `update_ortho_image`: Updates an image's name or coordinate bounds.
//! - `get_ortho_cascade_summary`: Computes cascade dependency counts before deleting an image.
//! - `delete_ortho_image`: Deletes an orthomosaic image along with its linked layers and annotations.
//! - `get_instance_status`: Checks application instance status (primary vs. read-only secondary).
//! - `start_import_ortho_job`: Starts an asynchronous image import job (Dual-mode: Option A or Option B).
//! - `cancel_import_job`: Cancels a currently running image import job.
//! - `get_import_job_status`: Checks the progress and status of an import job.
//! - `inspect_geotiff_header`: Inspects GeoTIFF header and CRS projection without running a full import.
//! - `get_storage_root_path`: Returns the canonical path of the `map_storage` directory.

pub use super::ortho_import_ipc_struct::{GeotiffInspectionResult, InstanceStatus};
use super::ortho_metadata_struct::{
    DeleteOrthoSummary, StoredImageMetadata, UpdateOrthoImagePayload,
};
use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::state::get_global_state;
use crate::plugin_manager::error::CommandError;

/// Lists orthomosaic images stored in Module 3 storage for the active project.
/// Includes images with corrupted metadata (`is_corrupted = true`).
#[tauri::command]
pub fn list_ortho_images(
    store: tauri::State<'_, MapStore>,
    project_id: Option<String>,
) -> Result<Vec<StoredImageMetadata>, CommandError> {
    ipc_handler::handle_command(|| {
        get_global_state().list_ortho_images(&store, project_id.as_deref())
    })
}

/// Retrieves metadata for a single orthomosaic image by ID.
#[tauri::command]
pub fn get_ortho_image(
    store: tauri::State<'_, MapStore>,
    id: String,
) -> Result<StoredImageMetadata, CommandError> {
    ipc_handler::handle_command(|| get_global_state().get_ortho_image(&store, &id))
}

/// Updates the name or coordinate bounds of an orthomosaic image.
#[tauri::command]
pub fn update_ortho_image(
    store: tauri::State<'_, MapStore>,
    payload: UpdateOrthoImagePayload,
) -> Result<StoredImageMetadata, CommandError> {
    ipc_handler::handle_write_command(|| get_global_state().update_ortho_image(&store, payload))
}

/// Computes cascade dependency counts (linked layers and annotations) prior to deletion.
#[tauri::command]
pub fn get_ortho_cascade_summary(
    store: tauri::State<'_, MapStore>,
    id: String,
) -> Result<DeleteOrthoSummary, CommandError> {
    ipc_handler::handle_command(|| get_global_state().get_ortho_cascade_summary(&store, &id))
}

/// Permanently deletes an orthomosaic image along with its linked layers and annotations.
#[tauri::command]
pub fn delete_ortho_image(
    store: tauri::State<'_, MapStore>,
    id: String,
) -> Result<DeleteOrthoSummary, CommandError> {
    ipc_handler::handle_write_command(|| get_global_state().delete_ortho_image(&store, &id))
}

/// Checks the application instance status (primary vs. read-only secondary).
#[tauri::command]
pub fn get_instance_status() -> Result<InstanceStatus, CommandError> {
    ipc_handler::handle_command(|| -> Result<InstanceStatus, CommandError> {
        let is_primary = super::instance_lock::is_primary_instance();
        Ok(InstanceStatus {
            is_primary,
            is_read_only: !is_primary,
        })
    })
}

/// Records worker failure or cancellation in SQLite if the job is still marked `"running"`.
fn record_import_worker_error(
    store: &MapStore,
    job_id: &str,
    err: crate::modules::module_03::error::OrthoImportError,
) {
    let Ok(Some(mut rec)) = super::job_manager::load_job_record(store, job_id) else {
        return;
    };
    if rec.status != "running" {
        return;
    }
    if err == crate::modules::module_03::error::OrthoImportError::Dibatalkan {
        rec.status = "cancelled".to_string();
        rec.message = "Proses impor telah dibatalkan oleh pengguna.".to_string();
    } else {
        rec.status = "failed".to_string();
        rec.error = Some(err.code().to_string());
        rec.message = err.user_friendly_message();
    }
    rec.updated_at = chrono::Utc::now().to_rfc3339();
    let _ = super::job_manager::save_job_record(store, &rec);
}

/// Executes the background worker thread for Option A or Option B import.
fn run_import_worker(
    store: MapStore,
    job_id: String,
    payload: super::types::ImportDualModePayload,
    token: super::job_manager::CancellationToken,
) {
    let _job_guard = super::job_manager::JobRegistrationGuard::new(job_id.clone());
    let res = match payload.mode.as_str() {
        "A" | "a" => super::import_raster::execute_import_option_a(&store, &job_id, payload, token),
        "B" | "b" => {
            super::import_geotiff::execute_import_option_b(&store, &job_id, payload, token)
        }
        other => Err(
            crate::modules::module_03::error::OrthoImportError::FormatTidakDidukung(format!(
                "Invalid import mode '{}'. Choose Option 'A' or 'B'.",
                other
            )),
        ),
    };
    if let Err(err) = res {
        record_import_worker_error(&store, &job_id, err);
    }
}

/// Starts an asynchronous orthomosaic image import job (Dual-mode: Option A or Option B).
/// Returns a unique `job_id` for monitoring progress or cancelling the job.
#[tauri::command]
pub fn start_import_ortho_job(
    store: tauri::State<'_, MapStore>,
    payload: super::types::ImportDualModePayload,
) -> Result<String, CommandError> {
    ipc_handler::handle_write_command(|| -> Result<String, CommandError> {
        let job_id = format!("job_{}", chrono::Utc::now().timestamp_millis());
        let token = super::job_manager::try_acquire_job(&job_id)?;

        let initial_record = super::types::JobRecord {
            job_id: job_id.clone(),
            status: "running".to_string(),
            stage: "validasi".to_string(),
            progress_percent: 0.0,
            message: "Memulai proses impor citra...".to_string(),
            created_at: chrono::Utc::now().to_rfc3339(),
            updated_at: chrono::Utc::now().to_rfc3339(),
            error: None,
            result_image_id: None,
        };
        super::job_manager::save_job_record(&store, &initial_record)?;

        let worker_job_id = job_id.clone();
        let worker_store = store.inner().clone();
        std::thread::Builder::new()
            .name(format!("ortho-worker-{}", worker_job_id))
            .spawn(move || run_import_worker(worker_store, worker_job_id, payload, token))
            .map_err(|e| CommandError {
                code: "THREAD_ERROR".to_string(),
                message: format!("Failed to spawn worker thread: {}", e),
            })?;

        Ok(job_id)
    })
}

/// Cancels an in-progress image import job.
#[tauri::command]
pub fn cancel_import_job(
    store: tauri::State<'_, MapStore>,
    job_id: String,
) -> Result<(), CommandError> {
    ipc_handler::handle_write_command(|| -> Result<(), CommandError> {
        if let Some(token) = super::job_manager::get_active_job_token(&job_id) {
            token.cancel();
        }

        if let Ok(Some(mut rec)) = super::job_manager::load_job_record(&store, &job_id) {
            if rec.status == "running" {
                rec.status = "cancelled".to_string();
                rec.message = "Process cancelled by user".to_string();
                rec.updated_at = chrono::Utc::now().to_rfc3339();
                let _ = super::job_manager::save_job_record(&store, &rec);
            }
        }

        super::job_manager::release_job(&job_id);

        Ok(())
    })
}

/// Retrieves the latest status and progress percentage of an import job from the SQLite `import_job` table.
#[tauri::command]
pub fn get_import_job_status(
    store: tauri::State<'_, MapStore>,
    job_id: String,
) -> Result<super::types::JobRecord, CommandError> {
    ipc_handler::handle_command(|| -> Result<super::types::JobRecord, CommandError> {
        match super::job_manager::load_job_record(&store, &job_id)? {
            Some(record) => Ok(record),
            None => Err(CommandError {
                code: "NOT_FOUND".to_string(),
                message: format!("Import job '{}' was not found.", job_id),
            }),
        }
    })
}

/// Inspects a GeoTIFF file header and georeference metadata without starting an import job.
fn inspect_geotiff_header_impl(file_path: String) -> Result<GeotiffInspectionResult, CommandError> {
    let path = std::path::PathBuf::from(&file_path);
    if !path.is_file() {
        return Err(CommandError {
            code: "NOT_FOUND".to_string(),
            message: format!("GeoTIFF file not found on disk: {}", file_path),
        });
    }

    let summary = super::import_geotiff::validate_geotiff_header_fast(&path)?;
    let filename = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("geotiff.tif")
        .to_string();
    let file_size_bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

    let file = std::fs::File::open(&path).map_err(|e| CommandError {
        code: "IO_ERROR".to_string(),
        message: format!("Failed to open GeoTIFF file: {}", e),
    })?;
    // Technical reason for `let mut decoder`: `tiff::decoder::Decoder` requires `&mut self` to seek/read TIFF tags.
    let mut decoder =
        tiff::decoder::Decoder::new(std::io::BufReader::new(file)).map_err(|e| CommandError {
            code: "TIFF_DECODE_ERROR".to_string(),
            message: format!("Failed to read GeoTIFF file structure: {}", e),
        })?;

    let georef_res = super::import_geotiff::extract_geotiff_georeference(
        &mut decoder,
        summary.width,
        summary.height,
    );
    Ok(build_geotiff_inspection_result(
        file_path,
        filename,
        file_size_bytes,
        summary,
        georef_res,
    ))
}

/// Pure: Assembles a `GeotiffInspectionResult` from header summary and optional georeference.
fn build_geotiff_inspection_result(
    file_path: String,
    filename: String,
    file_size_bytes: u64,
    summary: super::import_geotiff::GeoTiffHeaderSummary,
    georef_res: Result<
        super::import_geotiff::GeoTiffGeoreference,
        crate::modules::module_03::error::OrthoImportError,
    >,
) -> GeotiffInspectionResult {
    match georef_res {
        Ok(georef) => GeotiffInspectionResult {
            file_path,
            filename,
            file_size_bytes,
            width: summary.width,
            height: summary.height,
            bit_depth: summary.bit_depth,
            has_alpha: summary.has_alpha,
            compression: summary.compression_name,
            has_georeference: true,
            crs_code: Some(georef.crs_code),
            crs_name: Some(georef.crs_string),
            is_crs_supported: true,
            detected_bounds: Some(super::types::ImportBoundsPayload {
                south: georef.bounds[0][0],
                west: georef.bounds[0][1],
                north: georef.bounds[1][0],
                east: georef.bounds[1][1],
            }),
            error_code: None,
            error_message: None,
        },
        Err(e) => {
            let is_crs_error = matches!(
                e,
                crate::modules::module_03::error::OrthoImportError::CrsTidakDidukung(_)
            );
            GeotiffInspectionResult {
                file_path,
                filename,
                file_size_bytes,
                width: summary.width,
                height: summary.height,
                bit_depth: summary.bit_depth,
                has_alpha: summary.has_alpha,
                compression: summary.compression_name,
                has_georeference: !is_crs_error,
                crs_code: None,
                crs_name: None,
                is_crs_supported: false,
                detected_bounds: None,
                error_code: Some(e.code().to_string()),
                error_message: Some(e.user_friendly_message()),
            }
        }
    }
}

/// Validates a GeoTIFF header and extracts projection/bounding box metadata before starting an import job.
#[tauri::command]
pub fn inspect_geotiff_header(file_path: String) -> Result<GeotiffInspectionResult, CommandError> {
    ipc_handler::handle_command(|| inspect_geotiff_header_impl(file_path))
}

/// Returns the absolute canonical path of the `map_storage` directory for frontend `resolveImageSrc`.
#[tauri::command]
pub fn get_storage_root_path() -> Result<String, String> {
    let path = crate::modules::module_03::storage_utils::get_storage_root();
    let abs = std::fs::canonicalize(&path).unwrap_or(path);
    let s = abs.to_string_lossy().to_string();
    let clean = s.strip_prefix(r"\\?\").unwrap_or(&s).replace('\\', "/");
    Ok(clean)
}
