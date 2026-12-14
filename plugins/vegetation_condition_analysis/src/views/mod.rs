//! Lapisan View (*MVC View*) untuk proyeksi data luaran, GeoJSON, gambar RGBA, serta panel komparatif.
//!
//! Seluruh fungsi pada lapisan ini murni: tidak menyentuh disk maupun sistem operasi secara langsung.

pub mod geojson_view;
pub mod panel_view;
pub mod raster_view;
pub mod yaml_view;

pub use geojson_view::{
    clip_ring_to_rect, condition_style, plots_geojson, zonation_geojson, zonation_geojson_with_aoi,
    ConditionStyle,
};
pub use panel_view::{render_multipanel_image, PanelRenderSpec};
pub use raster_view::{condition_class_rgba, project_condition_rgba, project_tinted_mask_rgba};
pub use yaml_view::{
    build_execution_result_value, failure_result, format_progress_line, format_summary_csv,
    healthcheck_payload, ExperimentSummaryRow, ResultBuildSpec,
};
