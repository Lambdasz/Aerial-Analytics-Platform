//! Pure logic (zero I/O) for `project_id` isolation on Module 03 orthomosaic and map layer entities.

use crate::modules::module_03::layers::types::LayerState;

/// Pure: trims whitespace on `project_id` and converts empty strings to `None`.
pub fn normalize_project_scope(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

/// Pure: determines the effective `project_id` when saving or updating an `ortho_image` row.
///
/// A valid `incoming` value always wins; if `incoming` is empty (e.g., when editing name/bounds),
/// `existing` is preserved so project ownership is not lost.
pub fn resolve_ortho_project_id(incoming: Option<&str>, existing: Option<&str>) -> Option<String> {
    normalize_project_scope(incoming).or_else(|| normalize_project_scope(existing))
}

/// Pure: determines whether a `LayerState` from the `layer` table should be loaded
/// for the currently active project (`active_project_id`).
///
/// Business rules:
/// - Orthomosaic layers (`raster`) and spatial analysis results (`spatial_result`) **must**
///   be bound to the active `active_project_id`. When a new project is created or no project
///   is active (`None`), neither other projects' data nor legacy `NULL` rows are loaded.
/// - Other global preference layers are still loaded when they have no `project_id`
///   or when their `project_id` matches `active_project_id`.
pub fn should_include_layer_for_project(
    layer: &LayerState,
    active_project_id: Option<&str>,
) -> bool {
    let active_pid = normalize_project_scope(active_project_id);
    let layer_pid = normalize_project_scope(layer.project_id.as_deref());
    let is_strict_project_layer = layer.source_type.as_deref() == Some("raster")
        || layer.category.eq_ignore_ascii_case("raster")
        || layer.source_type.as_deref() == Some("spatial_result")
        || layer.category.eq_ignore_ascii_case("spatial_result");

    if is_strict_project_layer {
        match (active_pid, layer_pid) {
            (Some(active), Some(owner)) => active == owner,
            _ => false,
        }
    } else {
        match (active_pid, layer_pid) {
            (Some(active), Some(owner)) => active == owner,
            (_, None) => true,
            (None, Some(_)) => false,
        }
    }
}
