//! Option A raster import (JPG/PNG) internal pipeline and PNG validation data structures.

/// Exhaustive supported PNG color formats after `normalize_to_color8()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SupportedPngColor {
    Rgb,
    Rgba,
    Grayscale,
    GrayscaleAlpha,
}

impl SupportedPngColor {
    #[inline]
    pub(super) const fn has_alpha(self) -> bool {
        matches!(self, Self::Rgba | Self::GrayscaleAlpha)
    }
}

/// Validated PNG header metadata carried into interlaced or streaming decode.
pub(super) struct ValidatedPngInfo {
    pub(super) orig_w: u32,
    pub(super) orig_h: u32,
    pub(super) color: SupportedPngColor,
    pub(super) is_interlaced: bool,
}

/// Validated Option A source file properties (size, normalized format, dimensions).
pub(super) struct ValidatedRasterSource {
    pub(super) source_size_bytes: u64,
    pub(super) ext: String,
    pub(super) orig_width: u32,
    pub(super) orig_height: u32,
}

/// Resolved external or manual georeference envelope for Option A raster import.
pub(super) struct ResolvedRasterGeoref {
    pub(super) bounds: [[f64; 2]; 2],
    pub(super) bounds_source: String,
    pub(super) crs_code: u32,
    pub(super) warning: Option<String>,
}
