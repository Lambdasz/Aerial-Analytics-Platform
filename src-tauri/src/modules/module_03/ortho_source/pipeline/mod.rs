//! Orthomosaic and GeoTIFF image import pipeline submodule for Module 03.
//!
//! Composed of separate components with clear boundaries of responsibility:
//! - [`pipeline_validation_logic`]: Fast-fail initial checks (file size, magic bytes, dimensions, CRS bounds, disk preflight).
//! - [`image_decoder_io`]: I/O operations for opening and decoding JPEG/PNG files from disk.
//! - [`image_resampling_logic`]: Pure JPEG header parsing and parallel box-filter resampling (Rayon).
//! - [`adaptive_encoder_io`]: Adaptive display compression (JPEG quality/dimension ladder & banded chunked PNG) with I/O cancellation.
//! - [`orchestrator_option_a`]: Orchestration of JPG/PNG image import stages with external/manual georeferencing.
//! - [`orchestrator_option_b`]: Orchestration of GeoTIFF image import stages with streaming IFD/tile decompression.

pub mod adaptive_encoder_io;
pub mod adaptive_encoder_struct;
pub mod image_decoder_io;
pub mod image_resampling_logic;
pub mod orchestrator_option_a;
pub mod orchestrator_option_b;
pub mod pipeline_validation_logic;

pub use orchestrator_option_a::execute_import_option_a;
pub use orchestrator_option_b::execute_import_option_b;
