#[cfg(test)]
mod exif_bridge_tests {
    use super::super::ExecutionTarget;
    use crate::models::{ImageFormat, ImageMetadata};
    use std::path::Path;

    #[test]
    fn jpeg_exif_maps_to_image_jpeg_target() {
        let exif = ImageMetadata {
            format: Some(ImageFormat::Jpeg),
            width: Some(4000),
            height: Some(3000),
            gps_latitude: Some(-7.25),
            gps_longitude: Some(112.75),
            gps_altitude_m: Some(120.5),
            ..Default::default()
        };
        let path = Path::new("/data/images/drone_01.jpg");

        let target = ExecutionTarget::try_from((path, &exif)).unwrap();

        assert_eq!(target.granularity, "single_image");
        assert_eq!(target.image_path, "/data/images/drone_01.jpg");
        assert_eq!(target.mime_type, "image/jpeg");
        let meta = target.metadata.expect("metadata should be present");
        assert_eq!(meta["resolution"], serde_json::json!([4000, 3000]));
        assert_eq!(meta["gps"]["lat"], -7.25);
        assert_eq!(meta["gps"]["lon"], 112.75);
        assert_eq!(meta["altitude"], 120.5);
        // The footprint is built from the same GSD the payload carries.
        let gsd = meta["gsd_m"].as_f64().expect("gsd_m from the GPS altitude");
        let bounds: [f64; 4] = serde_json::from_value(meta["bounds"].clone()).unwrap();
        let (width_m, _) = aap_geo::ground_size_m(bounds);
        assert!((width_m - 4000.0 * gsd).abs() < 1e-6);
    }

    #[test]
    fn dng_exif_maps_to_image_tiff_target() {
        let exif = ImageMetadata {
            format: Some(ImageFormat::Dng),
            ..Default::default()
        };
        let path = Path::new("/data/images/drone_02.dng");

        let target = ExecutionTarget::try_from((path, &exif)).unwrap();

        assert_eq!(target.mime_type, "image/tiff");
    }

    #[test]
    fn missing_format_is_rejected_explicitly() {
        let exif = ImageMetadata {
            format: None,
            ..Default::default()
        };
        let path = Path::new("/data/images/unknown.bin");

        let result = ExecutionTarget::try_from((path, &exif));

        assert!(result.is_err());
    }
}

#[cfg(test)]
mod state_store_tests {
    use super::super::{is_valid_plugin_id, PluginSource, PluginStateRecord, PluginStateStore};
    use std::collections::HashMap;

    #[test]
    fn is_valid_plugin_id_valid_and_invalid() {
        assert!(is_valid_plugin_id("rgb-veg_01"));
        assert!(!is_valid_plugin_id(""));
        assert!(!is_valid_plugin_id("InvalidUpper"));
        assert!(!is_valid_plugin_id("../escape"));
    }

    #[test]
    fn with_updated_record_inserts_updates_and_preserves_original() {
        let initial = PluginStateStore {
            schema_version: 1,
            updated_at: "2026-11-01T00:00:00Z".to_string(),
            plugins: HashMap::new(),
        };

        let inserted = initial.with_updated_record(
            "demo-plugin",
            "2026-11-02T00:00:00Z",
            || {
                PluginStateRecord::new_default(
                    "1.0.0",
                    PluginSource::User,
                    true,
                    "2026-11-02T00:00:00Z",
                )
            },
            |_| {},
        );
        assert!(initial.plugins.is_empty());
        assert_eq!(inserted.updated_at, "2026-11-02T00:00:00Z");
        assert_eq!(inserted.plugins["demo-plugin"].version, "1.0.0");

        let updated = inserted.with_updated_record(
            "demo-plugin",
            "2026-11-03T00:00:00Z",
            || {
                PluginStateRecord::new_default(
                    "2.0.0",
                    PluginSource::Builtin,
                    false,
                    "2026-11-03T00:00:00Z",
                )
            },
            |rec| rec.enabled = false,
        );
        assert!(inserted.plugins["demo-plugin"].enabled);
        assert!(!updated.plugins["demo-plugin"].enabled);
        assert_eq!(
            updated.plugins["demo-plugin"].installed_at,
            "2026-11-02T00:00:00Z"
        );
    }
}
