//! Ground sample distance (GSD): metres of ground covered by one pixel.
//!
//! Module 1 computes it once per image at import, from the camera tags it
//! already reads, and stores it on the `image` row (`gsd_m`, `gsd_source`).
//! Plugins receive it as `target.metadata.gsd_m` and only estimate their own
//! when it is absent, so every module measures area with the same scale.
//!
//! # Purity
//!
//! Pure: no I/O.

/// Width of a full-frame (35 mm) sensor, in millimetres.
const FULL_FRAME_WIDTH_MM: f64 = 36.0;
/// Horizontal field of view assumed when the image has no focal length.
/// Matches the Map Explorer footprint and the RGB plugins.
pub const ASSUMED_HFOV_DEG: f64 = 60.0;
/// Above this, an altitude cannot be height above ground for a drone.
const MAX_AGL_ALTITUDE_M: f64 = 400.0;
/// GSD values outside this range (m/px) are treated as bad metadata.
const GSD_M_LIMITS: (f64, f64) = (0.001, 1.0);

/// The camera tags GSD is computed from.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GsdInput {
    /// Image width in pixels.
    pub width_px: Option<u32>,
    /// Height above the take-off point (XMP DJI `RelativeAltitude`).
    pub relative_altitude_m: Option<f64>,
    /// EXIF `GPSAltitude`: height above sea level, used only when no
    /// relative altitude exists.
    pub gps_altitude_m: Option<f64>,
    /// EXIF `FocalLengthIn35mmFilm`.
    pub focal_length_35mm: Option<u16>,
}

/// How a GSD value was obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GsdSource {
    /// Relative altitude and 35 mm-equivalent focal length.
    Focal35mm,
    /// Relative altitude and the assumed field of view.
    HfovAssumed,
    /// GPS altitude above sea level stood in for height above ground; only
    /// right when the ground is near sea level.
    GpsAltitudeMsl,
}

impl GsdSource {
    /// The value stored in `image.gsd_source` and sent to plugins.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Focal35mm => "focal_35mm",
            Self::HfovAssumed => "hfov_assumed",
            Self::GpsAltitudeMsl => "gps_altitude_msl",
        }
    }
}

/// `image.gsd_source` once an estimate was tried and failed, so the startup
/// backfill does not retry the row.
pub const GSD_UNAVAILABLE: &str = "unavailable";

impl GsdInput {
    /// Picks the tags GSD needs from extracted image metadata.
    pub fn from_metadata(metadata: &crate::models::ImageMetadata) -> Self {
        Self {
            width_px: metadata.width,
            relative_altitude_m: metadata.relative_altitude_m,
            gps_altitude_m: metadata.gps_altitude_m,
            focal_length_35mm: metadata.focal_length_35mm,
        }
    }
}

/// A GSD estimate in metres per pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GsdEstimate {
    /// Ground sample distance in metres per pixel.
    pub gsd_m: f64,
    /// How the estimate was obtained.
    pub source: GsdSource,
}

// Referensi: Almasi et al. (2024), Drones 8(8), 386 (hal. 5-6, Pers. 1: GSD = (Sw * H) / (F * imW));
// Santos et al. (2023), Int. J. Appl. Earth Obs. Geoinf. 125 (hal. 4, Pers. 1: fallback GSD via HFOV);
// Atik & Arkali (2025), Drones 9(1), 15.
/// Estimates the GSD of a nadir photo.
///
/// `gsd = altitude × 36 mm / (focal_35mm × width_px)` when the focal length
/// is known, else `2 × altitude × tan(HFOV / 2) / width_px` with
/// [`ASSUMED_HFOV_DEG`]. `None` when width or altitude is missing, or when
/// the result is outside a plausible drone range.
pub fn estimate_gsd(input: &GsdInput) -> Option<GsdEstimate> {
    let width = f64::from(input.width_px.filter(|w| *w > 0)?);
    let positive = |v: Option<f64>| v.filter(|v| v.is_finite() && *v > 0.0);
    let (altitude, from_msl) = match positive(input.relative_altitude_m) {
        Some(alt) => (alt, false),
        None => (positive(input.gps_altitude_m)?, true),
    };
    if altitude > MAX_AGL_ALTITUDE_M {
        return None;
    }

    let focal = input.focal_length_35mm.filter(|f| *f > 0).map(f64::from);
    let (gsd_m, method) = match focal {
        Some(focal) => (
            altitude * FULL_FRAME_WIDTH_MM / (focal * width),
            GsdSource::Focal35mm,
        ),
        None => (
            2.0 * altitude * (ASSUMED_HFOV_DEG / 2.0).to_radians().tan() / width,
            GsdSource::HfovAssumed,
        ),
    };
    let source = if from_msl {
        GsdSource::GpsAltitudeMsl
    } else {
        method
    };
    let (low, high) = GSD_M_LIMITS;
    (low..=high)
        .contains(&gsd_m)
        .then_some(GsdEstimate { gsd_m, source })
}

#[cfg(test)]
mod tests;
