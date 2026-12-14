//! Lapisan Utilitas murni bersama (*Zero Duplication*) pada Modul 6.
//!
//! Memusatkan fungsi pembantu matematika, konversi ruang warna RGB <-> HSL + indeks piksel,
//! serta parser parameter YAML/JSON yang dibagikan lintas lapisan Domain, View, dan Controller.

pub mod color;
pub mod grid;
pub mod math;
pub mod params;

pub use color::{
    hsl_to_rgb, pixel_brightness, pixel_chromatic_exg, pixel_rbvi, pixel_vari, rgb_to_hsl,
};
pub use grid::cartesian;
pub use math::{
    canopy_hit_percentage, round6, round_decimals, safe_pct_round6, safe_percentage,
    sortable_f64_key,
};
pub use params::{
    aoi_ring, number_param, parse_bounds_override, parse_canopy_source, parse_pipeline_config,
    parse_plot_requests, resolve_grid_size,
};
