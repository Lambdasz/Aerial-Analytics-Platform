//! Lapisan Domain (*Functional Core*) berisi algoritma ilmiah murni Modul 6 (M6.0–M6.7).
//!
//! Seluruh submodul di dalam `domain` bebas dari efek samping I/O disk, pembacaan jam,
//! pencetakan konsol, maupun variabel yang dapat dimodifikasi (*immutable*).

pub mod adapter;
pub mod browning;
pub mod condition;
pub mod georef;
pub mod greenness;
pub mod pipeline;
pub mod spectral;
pub mod yellowing;
pub mod zonation;

pub use adapter::{
    apply_aoi_selector, denormalize_rgb, detect_canopy_chromatic, detect_canopy_module4,
    is_active_canopy_pixel, normalize_rgb, summarize_module4_metrics, validate_mask_dimensions,
    Module4MaskSpec,
};
pub use browning::{detect_browning, make_browning_predicate};
pub use condition::{
    classify_condition_grid, classify_vegetation_condition, dominant_condition,
    make_condition_classifier, stats_from_accumulator, summarize_condition_stats,
};
pub use georef::{
    bounds_from_aoi, bounds_from_geometry, bounds_from_gps_metadata, point_in_polygon,
    polygon_pixel_mask, resolve_bounds, resolve_gsd,
};
pub use greenness::{calculate_green_intensity, calculate_mean_canopy_vari, calculate_vari_grid};
pub use pipeline::analyze_vegetation_scene;
pub use spectral::analyze_color_characteristics;
pub use yellowing::{detect_yellowing, make_yellowing_predicate};
pub use zonation::{
    cell_dominant, compare_plots, evaluate_plot, generate_zonation, generate_zonation_with_aoi,
    rank_plots_descending,
};
