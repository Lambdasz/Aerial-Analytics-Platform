//! Thin Tauri IPC command for preparing AOI-scoped orthomosaic clips before
//! launching a single-image analysis plugin from the Map Explorer context menu.

use crate::modules::module_03::ortho_source::clipper::{
    clip_orthomosaic_for_aoi_single, AoiOrthoClipResult,
};
use crate::modules::module_03::MapStore;
use crate::plugin_manager::error::CommandError;

const MAX_AOI_CLIP_DIMENSION_PX: u32 = 2048;

/// Clips a georeferenced orthomosaic to the bounding box of an AOI polygon so
/// single-image plugins can analyse the AOI without loading the full raster.
#[tauri::command]
pub async fn prepare_aoi_ortho_clip(
    map_store: tauri::State<'_, MapStore>,
    ortho_id: String,
    aoi_id: String,
    polygon_coords: Vec<[f64; 2]>,
) -> Result<AoiOrthoClipResult, CommandError> {
    if ortho_id.trim().is_empty() {
        return Err(CommandError {
            code: "INVALID_INPUT".to_string(),
            message: "ortho_id must not be empty".to_string(),
        });
    }
    if polygon_coords.len() < 3 {
        return Err(CommandError {
            code: "INVALID_GEOMETRY".to_string(),
            message: "AOI polygon requires at least 3 coordinates".to_string(),
        });
    }

    let store = map_store.inner().clone();
    tokio::task::spawn_blocking(move || {
        let staging_dir = std::env::temp_dir().join("aap_aoi_clips");
        clip_orthomosaic_for_aoi_single(
            &store,
            &ortho_id,
            &polygon_coords,
            &staging_dir,
            &aoi_id,
            MAX_AOI_CLIP_DIMENSION_PX,
        )
        .map_err(|err| CommandError {
            code: "AOI_CLIP_FAILED".to_string(),
            message: err.to_string(),
        })
    })
    .await
    .map_err(|err| CommandError {
        code: "TASK_JOIN_ERROR".to_string(),
        message: format!("Failed to execute AOI clip: {err}"),
    })?
}
