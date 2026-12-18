//! GeoTIFF header, georeferencing, radiometry, streaming, and Option B pipeline data structures.

use std::time::{Duration, Instant};

use super::super::ortho_metadata_struct::TiffTechnicalDetails;

/// Summary of a GeoTIFF file header after initial validation.
#[derive(Debug, Clone)]
pub struct GeoTiffHeaderSummary {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Bits per sample.
    pub bit_depth: u32,
    /// Name of the compression scheme.
    pub compression_name: String,
    /// Whether the image has an alpha band.
    pub has_alpha: bool,
    /// Value that marks missing data, if set.
    pub nodata_value: Option<f64>,
    /// Whether 0 is drawn as white.
    pub is_min_is_white: bool,
}

/// Georeferencing information extracted from GeoTIFF tags.
#[derive(Debug, Clone)]
pub struct GeoTiffGeoreference {
    /// EPSG code of the coordinate system.
    pub crs_code: u32,
    /// Name of the coordinate system.
    pub crs_string: String,
    /// Corners of the image: `[[south, west], [north, east]]`.
    pub bounds: [[f64; 2]; 2],
}

/// Time budget and stopping mode for 16-bit histogram chunk sampling.
pub(super) struct HistogramScanBudget {
    pub(super) start_time: Instant,
    pub(super) max_duration: Duration,
    pub(super) stop_on_first_sample: bool,
}

/// Exhaustive output pixel format fed into `StreamingResampler` (RGB8/16 or RGBA8/16).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StreamOutputFormat {
    Rgb,
    Rgba,
}

impl StreamOutputFormat {
    #[inline]
    pub(super) const fn channels(self) -> usize {
        match self {
            Self::Rgb => 3,
            Self::Rgba => 4,
        }
    }
}

/// Pixel conversion configuration shared across tiled and striped GeoTIFF streaming.
#[derive(Clone, Copy)]
pub(super) struct StreamPixelConfig {
    pub(super) src_channels: usize,
    pub(super) dst_format: StreamOutputFormat,
    pub(super) nodata_val: Option<f64>,
    pub(super) is_min_is_white: bool,
    pub(super) is_16bit: bool,
    pub(super) u16_stretch: (f64, f64),
}

/// Per-tile geometry parameters when blitting a decoded tile into a tile-row strip buffer.
#[derive(Clone, Copy)]
pub(super) struct TileBlitParams {
    pub(super) data_w: u32,
    pub(super) valid_w: usize,
    pub(super) valid_h: usize,
    pub(super) tile_x: usize,
    pub(super) width_usize: usize,
    pub(super) cfg: StreamPixelConfig,
}

/// Geometry of one full horizontal tile-row being assembled.
#[derive(Clone, Copy)]
pub(super) struct TileRowGeometry {
    pub(super) tr: u32,
    pub(super) tw: u32,
    pub(super) th: u32,
    pub(super) tiles_across: u32,
    pub(super) width: u32,
    pub(super) actual_h: u32,
}

/// Parameters for streaming one decoded TIFF strip slice into `StreamingResampler`.
#[derive(Clone, Copy)]
pub(super) struct StripSliceSpec {
    pub(super) src_row_len: usize,
    pub(super) valid_w: usize,
    pub(super) remaining_h: usize,
    pub(super) width_usize: usize,
    pub(super) current_y: u32,
    pub(super) cfg: StreamPixelConfig,
}

/// Validated Stage 1 context carried through Option B GeoTIFF import.
pub(super) struct ValidatedGeoTiffContext {
    pub(super) source_size_bytes: u64,
    pub(super) header_summary: GeoTiffHeaderSummary,
    pub(super) bounds: [[f64; 2]; 2],
    pub(super) bounds_source: String,
    pub(super) detected_crs_name: String,
    pub(super) tiff_details: TiffTechnicalDetails,
}

/// Output of Stage 3 GeoTIFF streaming decode and resampling.
pub(super) struct ResampledGeoTiffOutput {
    pub(super) dynamic_image: image::DynamicImage,
    pub(super) has_alpha_or_nodata: bool,
    pub(super) warnings: Vec<String>,
}

/// Result of optional 16-bit contrast stretch analysis.
pub(super) struct StretchAnalysis {
    pub(super) range: Option<(f64, f64)>,
    pub(super) warning: Option<String>,
}
