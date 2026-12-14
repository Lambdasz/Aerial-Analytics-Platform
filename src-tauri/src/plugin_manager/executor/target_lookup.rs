//! # Domain 3 (Imperative Shell): Target Lookup & Metadata Autofill
//!
//! Synchronous Diesel ORM metadata backfill through Module 1's [`SessionStore`].

use crate::models::Image;
use crate::modules::module_01::orm::SessionStore;

/// Projects plugin payload metadata from an imported [`Image`] record.
///
/// Returns `None` when the record carries no usable values so plugins keep
/// their own fallbacks.
///
/// # Purity
/// Pure deterministic projection over `&Image`; zero I/O.
pub(super) fn build_image_metadata(image: &Image) -> Option<serde_json::Value> {
    // `altitude` is above sea level; only a real height above take-off is
    // sent as `relative_altitude`, which plugins treat as height above ground.
    // `gsd_source` travels only together with Module 1's `gsd_m`.
    let entries = [
        image
            .width
            .zip(image.height)
            .map(|(width, height)| ("resolution", serde_json::json!([width, height]))),
        image
            .location_lat
            .zip(image.location_lon)
            .map(|(lat, lon)| ("gps", serde_json::json!({ "lat": lat, "lon": lon }))),
        image
            .gps_altitude_m
            .map(|altitude| ("altitude", serde_json::json!(altitude))),
        image
            .relative_altitude_m
            .map(|relative| ("relative_altitude", serde_json::json!(relative))),
        image
            .focal_length_35mm
            .map(|focal| ("focal_length_35mm", serde_json::json!(focal))),
        image
            .focal_length_mm
            .map(|focal| ("focal_length_mm", serde_json::json!(focal))),
        image.gsd_m.map(|gsd_m| ("gsd_m", serde_json::json!(gsd_m))),
        image
            .gsd_m
            .and(image.gsd_source.as_ref())
            .map(|source| ("gsd_source", serde_json::json!(source))),
        // Module 1's north-up footprint; plugins map pixels onto it instead of
        // rebuilding it from GPS and GSD.
        image
            .footprint_bounds
            .map(|bounds| ("bounds", serde_json::json!(bounds))),
        image
            .captured_at
            .map(|captured_at| ("timestamp", serde_json::json!(captured_at.to_string()))),
    ];
    let metadata: serde_json::Map<String, serde_json::Value> = entries
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.to_string(), value))
        .collect();

    if metadata.is_empty() {
        None
    } else {
        Some(serde_json::Value::Object(metadata))
    }
}

/// Looks up the imported image row via [`SessionStore`] and builds plugin payload metadata.
///
/// Returns `None` when the path is not a tracked library image or when the row
/// carries no usable values, so plugins keep their own fallbacks.
///
/// # Purity
/// Impure: performs a synchronous Diesel query through [`SessionStore`].
pub(super) fn autofill_image_metadata(
    store: &SessionStore,
    image_path: &str,
) -> Option<serde_json::Value> {
    let image = store.find_image_by_path(image_path).ok().flatten()?;
    build_image_metadata(&image)
}
