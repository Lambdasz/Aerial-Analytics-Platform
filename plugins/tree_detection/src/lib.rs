//! Module 7 - Tree Detection & Counting Plugin.
//!
//! Everything runs in Rust: the DeepForest RetinaNet through ONNX Runtime
//! ([`onnx`], `onnx` cargo feature), with DeepForest's tiling around it
//! reproduced in [`deepforest`]. No Python is needed.
//!
//! ```text
//! payload.yaml --payload--> RunRequest --detection(+onnx)--> DetectionOutput
//!              --analysis--> PluginOutput --output--> result.yaml + artifacts
//! ```
//!
//! Features of the Module 7 specification:
//!
//! | # | Feature | Function |
//! |---|---------|----------|
//! | 1 | Tree Detection | [`detection::detect_trees`] |
//! | 2 | Tree Counting | [`analysis::count_trees`] |
//! | 3 | Confidence Filtering | [`analysis::filter_by_confidence`] |
//! | 4 | Tree Location Mapping | [`location::locate`], [`location::tree_points_geojson`] |
//! | 5 | Area-Based Tree Counting | [`geometry::count_trees_in_area`] |
//! | 6 | Tree Density Analysis | [`analysis::calculate_tree_density`] |
//! | 7 | Detection Review | [`review::apply_review`] |
//! | 8 | Plugin-Compatible Output | [`output::build_plugin_output`], [`output::execution_result`] |
//!
//! Connectors for Modules 9 and 10 live in [`integration`]. The model is
//! downloaded once by the app, not shipped: see [`assets`].
//!
//! Every module except [`onnx`] and [`shell`] is pure: values in, values
//! out, no I/O, no clock. Detection takes the model as a function argument,
//! so tests run without the model or ONNX Runtime.

pub mod analysis;
pub mod assets;
pub mod canopy;
pub mod deepforest;
pub mod detection;
pub mod draw;
pub mod error;
pub mod geometry;
pub mod imaging;
pub mod integration;
pub mod location;
pub mod model;
pub mod onnx;
pub mod output;
pub mod overlay;
pub mod payload;
pub mod review;
pub mod shell;
pub mod views;
