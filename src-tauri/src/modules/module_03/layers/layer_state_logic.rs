//! Pure functional logic (zero I/O, zero `for`) for validating, filtering,
//! and sorting Module 03 map layer state.

use std::cmp::Ordering;
use std::collections::HashSet;

use super::layer_state_struct::LayerState;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ortho_source::ortho_scope_logic::{
    normalize_project_scope, should_include_layer_for_project,
};

/// Clamps an opacity value to the valid `[0.0, 1.0]` range.
/// Non-finite values (`NaN`, `±Infinity`) fall back to `1.0`.
pub fn clamp_opacity(value: f64) -> f64 {
    if !value.is_finite() {
        return 1.0;
    }
    value.clamp(0.0, 1.0)
}

/// Validates and normalizes `LayerState` before writing it to SQLite.
pub fn sanitize_layer_state(state: LayerState) -> Result<LayerState, MapControllerError> {
    let layer_id = state.layer_id.trim().to_string();
    if layer_id.is_empty() {
        return Err(MapControllerError::StorageError(
            "layer_id must not be empty".to_string(),
        ));
    }

    let layer_name = {
        let trimmed = state.layer_name.trim();
        if trimmed.is_empty() {
            layer_id.clone()
        } else {
            trimmed.to_string()
        }
    };

    let category = {
        let trimmed = state.category.trim();
        if trimmed.is_empty() {
            "other".to_string()
        } else {
            trimmed.to_string()
        }
    };

    Ok(LayerState {
        layer_id,
        layer_name,
        category,
        is_visible: state.is_visible,
        opacity: clamp_opacity(state.opacity),
        z_index: state.z_index,
        source_type: normalize_project_scope(state.source_type.as_deref()),
        source_id: normalize_project_scope(state.source_id.as_deref()),
        project_id: normalize_project_scope(state.project_id.as_deref()),
        session_id: normalize_project_scope(state.session_id.as_deref()),
    })
}

const SESSION_LAYER_PREFIXES: [&str; 3] =
    ["flight_session:", "aoi_session:", "annotation_session:"];

/// Extracts `session_id` if `layer` is a per-session layer (`flight_session:`,
/// `aoi_session:`, or `annotation_session:`), or returns `None` for non-session layers.
fn extract_session_layer_sid(layer: &LayerState) -> Option<String> {
    let prefix_sid = SESSION_LAYER_PREFIXES
        .iter()
        .find_map(|prefix| layer.layer_id.strip_prefix(prefix))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    if prefix_sid.is_some() {
        return prefix_sid;
    }

    if layer.source_type.as_deref() == Some("session_images") {
        return layer
            .session_id
            .as_deref()
            .or(layer.source_id.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned);
    }

    None
}

/// Returns `true` if a per-session layer row (`flight_session:`, `aoi_session:`,
/// `annotation_session:`, or `source_type == "session_images"`) references a Module 1 session
/// that has been permanently deleted from the `session` table.
pub fn is_orphan_session_layer(layer: &LayerState, live_session_ids: &HashSet<String>) -> bool {
    let is_session_bound = layer.source_type.as_deref() == Some("session_images")
        || SESSION_LAYER_PREFIXES
            .iter()
            .any(|prefix| layer.layer_id.starts_with(prefix));

    if !is_session_bound {
        return false;
    }

    match extract_session_layer_sid(layer) {
        Some(id) => !live_session_ids.contains(&id),
        None => true,
    }
}

/// Determines whether a `LayerState` row belongs to the active `project_id` and is still valid
/// (neither an orphaned session layer nor a `spatial_result` from an `archived` session).
fn should_include_layer_in_scope(
    layer: &LayerState,
    active_project_id: Option<&str>,
    live_session_ids: &HashSet<String>,
    archived_session_ids: &HashSet<String>,
) -> bool {
    if is_orphan_session_layer(layer, live_session_ids) {
        return false;
    }

    if layer.source_type.as_deref() == Some("spatial_result") {
        if let Some(sid) = normalize_project_scope(layer.session_id.as_deref()) {
            if archived_session_ids.contains(&sid) {
                return false;
            }
        }
    }

    let is_session_prefixed = layer.source_type.as_deref() == Some("session_images")
        || SESSION_LAYER_PREFIXES
            .iter()
            .any(|prefix| layer.layer_id.starts_with(prefix));

    if is_session_prefixed {
        let active = normalize_project_scope(active_project_id);
        let owner = normalize_project_scope(layer.project_id.as_deref());
        return match (active, owner) {
            (Some(a), Some(o)) => a == o,
            (None, _) => false,
            (Some(_), None) => true,
        };
    }

    should_include_layer_for_project(layer, active_project_id)
}

/// Filters layers for the active `project_id`, removes orphaned session rows and
/// `spatial_result` layers belonging to archived sessions, and sorts deterministically
/// (`z_index DESC` top-first, tie-breaker `layer_id ASC`).
pub fn filter_and_sort_layers_for_project_with_archived(
    layers: Vec<LayerState>,
    project_id: Option<&str>,
    live_session_ids: &HashSet<String>,
    archived_session_ids: &HashSet<String>,
) -> Vec<LayerState> {
    // Technical reason for `let mut`: Rust's `Vec::sort_by` sorts in place without extra allocation.
    let mut filtered: Vec<LayerState> = layers
        .into_iter()
        .filter(|item| {
            should_include_layer_in_scope(item, project_id, live_session_ids, archived_session_ids)
        })
        .collect();

    filtered.sort_by(|a, b| match b.z_index.cmp(&a.z_index) {
        Ordering::Equal => a.layer_id.cmp(&b.layer_id),
        ord => ord,
    });

    filtered
}
