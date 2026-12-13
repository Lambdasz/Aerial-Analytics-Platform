//! Data structures and error types for the raster clipping engine (`clipper`).
//!
//! Components defined in this file:
//! - `ClipperError`: Error enum for orthomosaic raster clipping operations.
//! - `PixelBBox`: Bounding box in raster pixel coordinates `[0..width, 0..height]`.
//! - `SliceWindow`: Sub-image crop window for sequential tiled processing.

use serde::{Deserialize, Serialize};

/// Errors occurring during orthomosaic raster clipping operations.
#[derive(Debug, thiserror::Error)]
pub enum ClipperError {
    #[error("Plot coordinates are outside the orthomosaic image extent")]
    OutOfBounds,
    #[error("Invalid polygon geometry: {0}")]
    InvalidGeometry(String),
    #[error("Orthomosaic image '{0}' was not found in storage")]
    OrthoNotFound(String),
    #[error("Orthomosaic image metadata is corrupted or missing bounds")]
    MissingBounds,
    #[error("Failed to read or process image: {0}")]
    ImageError(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Bounding box in the raster pixel coordinate system `[0..width, 0..height]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelBBox {
    pub min_col: u32,
    pub min_row: u32,
    pub max_col: u32,
    pub max_row: u32,
}

impl PixelBBox {
    /// Area width in pixels.
    pub fn width(&self) -> u32 {
        self.max_col.saturating_sub(self.min_col)
    }

    /// Area height in pixels.
    pub fn height(&self) -> u32 {
        self.max_row.saturating_sub(self.min_row)
    }
}

/// Sub-image crop window (slice) for sequential processing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceWindow {
    pub slice_index: usize,
    pub total_slices: usize,
    pub col_offset: u32,
    pub row_offset: u32,
    pub width: u32,
    pub height: u32,
}

/// Result of clipping a single orthomosaic sub-image for AOI-based plugin execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AoiOrthoClipResult {
    pub clipped_image_path: String,
    pub mime_type: String,
    /// WGS84 `[min_lon, min_lat, max_lon, max_lat]` of the clipped image.
    pub bounds: [f64; 4],
    pub width: u32,
    pub height: u32,
    pub gsd_m: f64,
    pub center_lat: f64,
    pub center_lon: f64,
    pub was_downscaled: bool,
}
