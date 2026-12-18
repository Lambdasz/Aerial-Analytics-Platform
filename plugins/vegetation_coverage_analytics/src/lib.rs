//! Module 5 - Vegetation Coverage Analytics Plugin
//!
//! Pure analytical core (indices, coverage, classification, zonation, plot
//! comparison, GeoJSON assembly) plus the impure edges (image/mask loading and
//! artifact writing) partitioned into distinct functional modules.
//!
//! Key Contracts:
//! - Default standalone mode (`mask_source = "auto"`): derives mask from
//!   RGB imagery via Module 4 (`rgb_vegetation`: ExG, ExR, VARI).
//! - File mode (`mask_source = "file"`): consumes vegetation mask PNG produced
//!   by Module 4 (Vegetation Detection) via `mask_path`.
//! - Automated test suite covering indices, GSD/bounds resolution, coverage math,
//!   AOI clipping, zonation, plot comparison, and async YAML/GeoJSON pipeline I/O.
//!
//! Structure:
//! - `types`: Domain structs, enums, errors, and constants.
//! - `indices`: Vegetation index and thresholding wrappers delegating to Module 4 (`rgb_vegetation`).
//! - `coverage`: Coverage percentage, low/medium/high classification, and area calculations.
//! - `geo`: Parameter parsing, GSD selection, and shared bounds resolution via `aap-geo`.
//! - `zonation`: NxN grid partitioning, AOI polygon clipping, and GeoJSON layer generation.
//! - `plots`: Per-plot masking, indicators, and ranking.
//! - `pipeline`: Async I/O edges, payload parsing, and output writing.

#![warn(missing_docs)]

pub mod contract_check;
pub mod coverage;
pub mod geo;
pub mod indices;
pub mod pipeline;
pub mod plots;
pub mod types;
pub mod zonation;

pub use coverage::*;
pub use geo::*;
pub use indices::*;
pub use pipeline::*;
pub use plots::*;
pub use types::*;
pub use zonation::*;
