//! Pure logic (zero I/O) untuk isolasi `project_id` pada entitas orthomosaic dan layer peta Modul 03.

use crate::modules::module_03::layers::types::LayerState;

/// Pure: memangkas whitespace pada `project_id` dan mengubah string kosong menjadi `None`.
pub fn normalize_project_scope(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

/// Pure: menentukan `project_id` efektif saat menyimpan/memperbarui baris `ortho_image`.
///
/// Nilai `incoming` yang valid selalu menang; bila `incoming` kosong (mis. saat edit nama/bounds),
/// `existing` dipertahankan agar kepemilikan proyek tidak hilang.
pub fn resolve_ortho_project_id(incoming: Option<&str>, existing: Option<&str>) -> Option<String> {
    normalize_project_scope(incoming).or_else(|| normalize_project_scope(existing))
}

/// Pure: menentukan apakah sebuah `LayerState` dari tabel `layer` boleh dimuat
/// untuk proyek yang sedang aktif (`active_project_id`).
///
/// Aturan bisnis:
/// - Layer orthomosaic (`raster`) dan hasil analisis spasial (`spatial_result`) **wajib**
///   terikat ke `active_project_id` yang sedang aktif. Saat proyek baru dibuat atau tidak ada
///   proyek aktif (`None`), data proyek lain maupun baris legacy `NULL` tidak dimuat.
/// - Layer preferensi global lainnya tetap dimuat bila tidak memiliki `project_id`
///   atau memiliki `project_id` yang cocok dengan `active_project_id`.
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
