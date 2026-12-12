//! Pure Ground Sampling Distance (GSD) resolution (Functional Core — zero I/O).

use crate::types::{ScaleConfidence, ScaleInfo, ScaleSource};

const METERS_PER_DEG_LAT: f64 = 111_320.0;
/// Same assumed field of view as Module 1 and the other RGB plugins.
const DEFAULT_DRONE_HFOV_DEG: f64 = 60.0;

#[derive(Debug, Clone, Default)]
pub struct ScaleMetadata {
    pub width: usize,
    pub height: usize,
    pub wgs84_bounds: Option<[f64; 4]>,
    pub altitude_m: Option<f64>,
    pub sensor_width_mm: Option<f64>,
    pub focal_length_mm: Option<f64>,
    /// `metadata.gsd_m`: the app's per-image GSD (Module 1, or the AOI clip).
    pub app_gsd_m: Option<f64>,
}

/// Pure priority cascade for GSD resolution:
/// 1. Explicit `gsd_m_per_px` parameter
/// 2. WGS84 georeference bounds + image resolution
/// 3. Camera optics (`altitude_m`, `sensor_width_mm`, `focal_length_mm`)
/// 4. Altitude + default drone horizontal FOV
/// 5. None
pub fn resolve_gsd(explicit_gsd: f64, meta: &ScaleMetadata) -> ScaleInfo {
    if explicit_gsd > 0.0 && explicit_gsd.is_finite() {
        return ScaleInfo {
            gsd_m_per_px: Some(explicit_gsd),
            source: ScaleSource::ExplicitParameter,
            confidence: ScaleConfidence::Measured,
        };
    }

    if let Some(gsd) = meta.app_gsd_m.filter(|g| g.is_finite() && *g > 0.0) {
        return ScaleInfo {
            gsd_m_per_px: Some(gsd),
            source: ScaleSource::AppMetadata,
            confidence: ScaleConfidence::Estimated,
        };
    }

    if let Some([min_lon, min_lat, max_lon, max_lat]) = meta.wgs84_bounds {
        if meta.width > 0 && meta.height > 0 && max_lon > min_lon && max_lat > min_lat {
            let mid_lat_rad = ((min_lat + max_lat) * 0.5).to_radians();
            let width_m = (max_lon - min_lon) * METERS_PER_DEG_LAT * mid_lat_rad.cos().abs().max(0.01);
            let height_m = (max_lat - min_lat) * METERS_PER_DEG_LAT;
            let gsd_x = width_m / meta.width as f64;
            let gsd_y = height_m / meta.height as f64;
            let gsd = ((gsd_x + gsd_y) * 0.5 * 1_000_000.0).round() / 1_000_000.0;
            if gsd > 0.0 && gsd.is_finite() {
                return ScaleInfo {
                    gsd_m_per_px: Some(gsd),
                    source: ScaleSource::RasterCrs,
                    confidence: ScaleConfidence::Estimated,
                };
            }
        }
    }

    if let (Some(alt), Some(sw), Some(fl)) = (meta.altitude_m, meta.sensor_width_mm, meta.focal_length_mm) {
        if alt > 0.0 && sw > 0.0 && fl > 0.0 && meta.width > 0 {
            let gsd = (alt * sw) / (fl * meta.width as f64);
            return ScaleInfo {
                gsd_m_per_px: Some((gsd * 1_000_000.0).round() / 1_000_000.0),
                source: ScaleSource::OpticsMetadata,
                confidence: ScaleConfidence::Estimated,
            };
        }
    }

    if let Some(alt) = meta.altitude_m {
        if alt > 0.0 && meta.width > 0 {
            let half_fov_rad = (DEFAULT_DRONE_HFOV_DEG * 0.5).to_radians();
            let swath_m = 2.0 * alt * half_fov_rad.tan();
            let gsd = swath_m / meta.width as f64;
            return ScaleInfo {
                gsd_m_per_px: Some((gsd * 1_000_000.0).round() / 1_000_000.0),
                source: ScaleSource::AltitudeHfov,
                confidence: ScaleConfidence::Estimated,
            };
        }
    }

    ScaleInfo {
        gsd_m_per_px: None,
        source: ScaleSource::None,
        confidence: ScaleConfidence::None,
    }
}
