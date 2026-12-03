use super::super::index::is_compatible;
use super::fixtures::{default_inputs_spec, default_target_descriptor};
use crate::plugin_manager::models::InputsSpec;

#[test]
fn test_is_compatible_mime_case_insensitive() {
    let spec = default_inputs_spec();
    let mut target = default_target_descriptor();
    target.mime_type = "IMAGE/JPEG".to_string();

    assert!(
        is_compatible(&spec, &target),
        "MIME matching must be case-insensitive"
    );
}

#[test]
fn test_is_compatible_mime_mismatch() {
    let spec = default_inputs_spec();
    let mut target = default_target_descriptor();
    target.mime_type = "image/png".to_string();

    assert!(!is_compatible(&spec, &target));
}

#[test]
fn test_is_compatible_granularity_case_insensitive() {
    let spec = default_inputs_spec();
    let mut target = default_target_descriptor();
    target.granularity = "SINGLE_IMAGE".to_string();

    assert!(is_compatible(&spec, &target));
}

#[test]
fn test_is_compatible_granularity_mismatch() {
    let spec = default_inputs_spec();
    let mut target = default_target_descriptor();
    target.granularity = "batch".to_string();

    assert!(!is_compatible(&spec, &target));
}

#[test]
fn test_is_compatible_aoi_support() {
    let mut spec = default_inputs_spec();
    spec.supports_aoi = false;

    let mut target = default_target_descriptor();
    target.has_aoi = true;

    assert!(
        !is_compatible(&spec, &target),
        "Target with AOI must be rejected if plugin does not support AOI"
    );

    target.has_aoi = false;
    assert!(is_compatible(&spec, &target));
}

#[test]
fn test_is_compatible_gps_metadata_enforced() {
    let mut spec = default_inputs_spec();
    spec.requires_metadata = vec!["gps".to_string()];

    let mut target = default_target_descriptor();
    target.has_gps = false;
    assert!(
        !is_compatible(&spec, &target),
        "Plugin requiring GPS must reject target without GPS"
    );

    target.has_gps = true;
    assert!(is_compatible(&spec, &target));
}

#[test]
fn test_is_compatible_altitude_metadata_enforced() {
    let mut spec = default_inputs_spec();
    spec.requires_metadata = vec!["altitude".to_string()];

    let mut target = default_target_descriptor();
    target.has_altitude = false;
    assert!(
        !is_compatible(&spec, &target),
        "Plugin requiring altitude must reject target without altitude"
    );

    target.has_altitude = true;
    assert!(is_compatible(&spec, &target));
}

#[test]
fn test_is_compatible_combined_metadata_requirements() {
    let mut spec = default_inputs_spec();
    spec.requires_metadata = vec!["GPS".to_string(), "ALTITUDE".to_string()];

    let mut target = default_target_descriptor();
    target.has_gps = true;
    target.has_altitude = false;
    assert!(!is_compatible(&spec, &target));

    target.has_altitude = true;
    assert!(is_compatible(&spec, &target));
}

#[test]
fn test_is_compatible_unsupported_metadata_rejected() {
    let mut spec = default_inputs_spec();
    spec.requires_metadata = vec!["hyperspectral".to_string()];

    let target = default_target_descriptor();
    assert!(
        !is_compatible(&spec, &target),
        "Unknown or unsupported metadata requirements must be rejected"
    );
}

#[test]
fn test_is_compatible_resolution_metadata_enforced() {
    let mut spec = default_inputs_spec();
    spec.requires_metadata = vec!["resolution".to_string()];

    let mut target = default_target_descriptor();
    target.has_resolution = false;
    assert!(
        !is_compatible(&spec, &target),
        "Plugin requiring resolution must reject target without resolution"
    );

    target.has_resolution = true;
    assert!(
        is_compatible(&spec, &target),
        "Plugin requiring resolution must accept target with resolution"
    );
}

#[test]
fn test_is_compatible_real_plugins_compatible() {
    // Real plugins in plugins/ directory require ["resolution"] or ["resolution", "gps"]
    let veg_spec = InputsSpec {
        granularity: "single_image".to_string(),
        supported_mime_types: vec![
            "image/jpeg".to_string(),
            "image/png".to_string(),
            "image/tiff".to_string(),
        ],
        requires_metadata: vec!["resolution".to_string()],
        optional_metadata: vec![
            "gps".to_string(),
            "altitude".to_string(),
            "timestamp".to_string(),
        ],
        supports_aoi: true,
        aoi_format: Some("geojson_polygon".to_string()),
    };

    let mut target = default_target_descriptor();
    target.has_resolution = true;
    target.has_gps = true;
    target.has_altitude = true;
    target.mime_type = "image/jpeg".to_string();

    assert!(
        is_compatible(&veg_spec, &target),
        "Standard drone image target must be compatible with vegetation detection plugin"
    );

    let landcover_spec = InputsSpec {
        granularity: "single_image".to_string(),
        supported_mime_types: vec![
            "image/jpeg".to_string(),
            "image/png".to_string(),
            "image/tiff".to_string(),
        ],
        requires_metadata: vec!["resolution".to_string(), "gps".to_string()],
        optional_metadata: vec!["altitude".to_string(), "timestamp".to_string()],
        supports_aoi: true,
        aoi_format: Some("geojson_polygon".to_string()),
    };

    assert!(
        is_compatible(&landcover_spec, &target),
        "Target with resolution and GPS must be compatible with landcover classification plugin"
    );
}
