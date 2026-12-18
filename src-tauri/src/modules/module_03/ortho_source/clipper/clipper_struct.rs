//! Data structures and error types for the raster clipping engine (`clipper`).

use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tiff::decoder::Decoder;

/// Errors occurring during orthomosaic raster clipping operations.
#[derive(Debug, thiserror::Error)]
pub enum ClipperError {
    /// The plot lies outside the orthomosaic.
    #[error("Plot coordinates are outside the orthomosaic image extent")]
    OutOfBounds,
    /// The polygon is not valid.
    #[error("Invalid polygon geometry: {0}")]
    InvalidGeometry(String),
    /// No orthomosaic with this id is stored.
    #[error("Orthomosaic image '{0}' was not found in storage")]
    OrthoNotFound(String),
    /// The stored orthomosaic has no bounds.
    #[error("Orthomosaic image metadata is corrupted or missing bounds")]
    MissingBounds,
    /// The image could not be read or processed.
    #[error("Failed to read or process image: {0}")]
    ImageError(String),
    /// A file operation failed.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Bounding box in the raster pixel coordinate system `[0..width, 0..height]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelBBox {
    /// First column of the box.
    pub min_col: u32,
    /// First row of the box.
    pub min_row: u32,
    /// Last column of the box.
    pub max_col: u32,
    /// Last row of the box.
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
    /// Zero-based index of the slice.
    pub slice_index: usize,
    /// Number of slices.
    pub total_slices: usize,
    /// Column of the slice's left edge.
    pub col_offset: u32,
    /// Row of the slice's top edge.
    pub row_offset: u32,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

/// Result of clipping a single orthomosaic sub-image for AOI-based plugin execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AoiOrthoClipResult {
    /// Path of the clipped image.
    pub clipped_image_path: String,
    /// MIME type of the file.
    pub mime_type: String,
    /// WGS84 `[min_lon, min_lat, max_lon, max_lat]` of the clipped image.
    pub bounds: [f64; 4],
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Ground sample distance in metres per pixel.
    pub gsd_m: f64,
    /// Latitude of the clip's centre.
    pub center_lat: f64,
    /// Longitude of the clip's centre.
    pub center_lon: f64,
    /// Whether the clip was scaled down to fit the size limit.
    pub was_downscaled: bool,
}

/// Resolved candidate binary source file paired with its WGS84 bounds and pixel dimensions.
pub(in crate::modules::module_03::ortho_source) struct ResolvedOrthoSource {
    pub(in crate::modules::module_03::ortho_source) path: PathBuf,
    pub(in crate::modules::module_03::ortho_source) bounds: [[f64; 2]; 2],
    pub(in crate::modules::module_03::ortho_source) width: u32,
    pub(in crate::modules::module_03::ortho_source) height: u32,
}

/// Exhaustive supported 8-bit TIFF pixel layout mapping for direct chunk blitting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PixelBlitLayout {
    Gray8ToRgb,
    GrayA8ToRgba,
    Rgb8,
    Rgba8,
}

impl PixelBlitLayout {
    #[inline]
    pub(super) const fn src_channels(self) -> usize {
        match self {
            Self::Gray8ToRgb => 1,
            Self::GrayA8ToRgba => 2,
            Self::Rgb8 => 3,
            Self::Rgba8 => 4,
        }
    }

    #[inline]
    pub(super) const fn dst_channels(self) -> usize {
        match self {
            Self::Gray8ToRgb | Self::Rgb8 => 3,
            Self::GrayA8ToRgba | Self::Rgba8 => 4,
        }
    }
}

/// Opened and validated TIFF decoder context for chunk-level cropping.
pub(super) struct ValidatedTiffCrop {
    pub(super) decoder: Decoder<BufReader<File>>,
    pub(super) img_w: u32,
    pub(super) img_h: u32,
    pub(super) layout: PixelBlitLayout,
}

/// Parameters describing one decoded TIFF chunk region to blit into a crop buffer.
pub(super) struct ChunkBlitSpec<'a> {
    pub(super) src: &'a [u8],
    pub(super) src_stride_px: usize,
    pub(super) layout: PixelBlitLayout,
    pub(super) chunk_origin: (u32, u32),
    pub(super) chunk_valid_dims: (u32, u32),
}
