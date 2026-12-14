//! The order every plugin uses to pick the bounds of the image it analyses.
//!
//! 1. An explicit `image_bounds` parameter (Modules 3 and 9 send the photo
//!    footprint or an ortho clip's box).
//! 2. The payload AOI.
//! 3. The core's `target.metadata.bounds`, unless a `gsd_m` parameter
//!    overrides the GSD those bounds were built from.
//! 4. The footprint from `metadata.gps` and the plugin's resolved GSD, for
//!    payloads without `bounds` (command-line runs, older hosts).

use serde_json::Value;

use crate::bounds::Bounds;
use crate::footprint::{photo_bounds, FootprintInput};
use crate::geojson::{aoi_bounds, metadata_bounds, metadata_gps, parse_bounds_value};

/// Where a plugin's image bounds can come from.
#[derive(Debug, Clone, Copy)]
pub struct BoundsSources<'a> {
    /// The whole execution payload (for `aoi`).
    pub payload: &'a Value,
    /// The run's `parameters` (for `image_bounds`).
    pub parameters: &'a Value,
    /// `target.metadata` (for `bounds` and `gps`).
    pub metadata: &'a Value,
    /// The GSD the plugin resolved, in metres per pixel.
    pub gsd_m: Option<f64>,
    /// Whether that GSD came from an explicit parameter rather than
    /// `metadata.gsd_m`, which makes `metadata.bounds` stale.
    pub gsd_overridden: bool,
    /// Image width in pixels.
    pub width_px: usize,
    /// Image height in pixels.
    pub height_px: usize,
}

/// Steps 3 and 4 only: the photo's own footprint from the metadata. Pure.
pub fn footprint_from_metadata(sources: &BoundsSources) -> Option<Bounds> {
    if !sources.gsd_overridden {
        if let Some(bounds) = metadata_bounds(sources.metadata) {
            return Some(bounds);
        }
    }
    let (lon, lat) = metadata_gps(sources.metadata)?;
    photo_bounds(&FootprintInput {
        lat: Some(lat),
        lon: Some(lon),
        width_px: u32::try_from(sources.width_px).ok(),
        height_px: u32::try_from(sources.height_px).ok(),
        gsd_m: sources.gsd_m,
        altitude_m: None,
    })
}

/// The image bounds in the shared order (see the module docs). Pure.
///
/// ```
/// use serde_json::json;
/// use aap_geo::{resolve_photo_bounds, BoundsSources};
///
/// let payload = json!({});
/// let metadata = json!({ "gps": { "lat": -7.0, "lon": 110.0 }, "bounds": [1, 2, 3, 4] });
/// let sources = BoundsSources {
///     payload: &payload,
///     parameters: &json!({}),
///     metadata: &metadata,
///     gsd_m: Some(0.02),
///     gsd_overridden: false,
///     width_px: 4000,
///     height_px: 3000,
/// };
/// assert_eq!(resolve_photo_bounds(&sources), Some([1.0, 2.0, 3.0, 4.0]));
/// ```
pub fn resolve_photo_bounds(sources: &BoundsSources) -> Option<Bounds> {
    sources
        .parameters
        .get("image_bounds")
        .and_then(parse_bounds_value)
        .or_else(|| aoi_bounds(sources.payload))
        .or_else(|| footprint_from_metadata(sources))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sources<'a>(
        payload: &'a Value,
        parameters: &'a Value,
        metadata: &'a Value,
        overridden: bool,
    ) -> BoundsSources<'a> {
        BoundsSources {
            payload,
            parameters,
            metadata,
            gsd_m: Some(0.02),
            gsd_overridden: overridden,
            width_px: 4000,
            height_px: 3000,
        }
    }

    #[test]
    fn the_order_is_parameter_aoi_metadata_then_gps() {
        let aoi = json!({ "aoi": { "geometry": { "type": "Polygon",
            "coordinates": [[[5.0, 5.0], [6.0, 5.0], [6.0, 6.0]]] } } });
        let params = json!({ "image_bounds": "[10, 20, 11, 21]" });
        let meta = json!({ "gps": { "lat": -7.0, "lon": 110.0 }, "bounds": [1, 2, 3, 4] });
        let none = json!({});
        assert_eq!(
            resolve_photo_bounds(&sources(&aoi, &params, &meta, false)),
            Some([10.0, 20.0, 11.0, 21.0])
        );
        assert_eq!(
            resolve_photo_bounds(&sources(&aoi, &none, &meta, false)),
            Some([5.0, 5.0, 6.0, 6.0])
        );
        assert_eq!(
            resolve_photo_bounds(&sources(&none, &none, &meta, false)),
            Some([1.0, 2.0, 3.0, 4.0])
        );
        let from_gps = resolve_photo_bounds(&sources(&none, &none, &meta, true)).unwrap();
        assert!(from_gps[0] < 110.0 && from_gps[2] > 110.0);
    }

    #[test]
    fn nothing_known_gives_none() {
        let none = json!({});
        assert_eq!(
            resolve_photo_bounds(&sources(&none, &none, &none, false)),
            None
        );
    }
}
