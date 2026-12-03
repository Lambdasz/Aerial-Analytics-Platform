use std::path::PathBuf;

use super::super::discovery_io::{
    get_installed_plugins_internal, query_compatible_plugins_internal,
};
use super::super::index::PluginRegistry;
use super::fixtures::{default_target_descriptor, mock_bundle, test_app_state};
use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::models::{InputsSpec, TargetDescriptorDto};

#[test]
fn test_plugin_registry_register_and_get_summaries() {
    let mut registry = PluginRegistry::new();
    registry.register(mock_bundle("rgb-exg"));

    let summaries = registry.get_summaries();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].id, "rgb-exg");
    assert_eq!(summaries[0].runtime_type, "python");
}

#[test]
fn test_plugin_registry_get_details_found_and_not_found() {
    let mut registry = PluginRegistry::new();
    registry.register(mock_bundle("rgb-exg"));

    let details = registry.get_details("rgb-exg");
    assert!(details.is_some());
    assert_eq!(details.unwrap().manifest.metadata.id, "rgb-exg");

    let missing = registry.get_details("non-existent");
    assert!(missing.is_none());
}

#[test]
fn test_plugin_registry_query_compatible() {
    let mut registry = PluginRegistry::new();
    let mut bundle = mock_bundle("rgb-exg");
    bundle.inputs_spec.supported_mime_types = vec!["image/jpeg".to_string()];
    registry.register(bundle);

    let mut target = default_target_descriptor();
    target.mime_type = "image/jpeg".to_string();
    let matches = registry.query_compatible(&target);
    assert_eq!(matches.len(), 1);

    target.mime_type = "image/png".to_string();
    let no_matches = registry.query_compatible(&target);
    assert_eq!(no_matches.len(), 0);
}

#[test]
fn test_inputs_spec_serialization_omits_none_aoi_format() {
    let spec = InputsSpec {
        granularity: "single_image".to_string(),
        supported_mime_types: vec!["image/jpeg".to_string()],
        requires_metadata: vec!["resolution".to_string()],
        optional_metadata: vec![],
        supports_aoi: false,
        aoi_format: None,
    };

    let val = serde_json::to_value(&spec).expect("serialize InputsSpec");
    assert!(
        val.get("aoi_format").is_none(),
        "None aoi_format must not be serialized as null (must be omitted according to inputs.schema.json)"
    );
}

#[test]
fn test_plugin_details_preserves_raw_inputs_without_schema_violation() {
    let mut registry = PluginRegistry::new();
    let mut bundle = mock_bundle("test-plugin");
    bundle.inputs_raw = serde_json::json!({
        "granularity": "single_image",
        "supported_mime_types": ["image/jpeg"]
    });
    registry.register(bundle);

    let details = registry.get_details("test-plugin").expect("get_details");
    assert_eq!(
        details.inputs.get("granularity").and_then(|v| v.as_str()),
        Some("single_image")
    );
    assert!(
        details.inputs.get("aoi_format").is_none(),
        "inputs in details must not contain null aoi_format"
    );
}

#[test]
fn test_plugin_registry_set_status_updates_enabled() {
    let mut registry = PluginRegistry::new();
    registry.register(mock_bundle("rgb-exg"));

    assert!(registry.get_details("rgb-exg").unwrap().enabled);
    assert!(registry.get_summaries()[0].enabled);

    let res = registry.set_status("rgb-exg", false);
    assert!(res.is_ok());

    assert!(!registry.get_details("rgb-exg").unwrap().enabled);
    assert!(!registry.get_summaries()[0].enabled);
}

#[test]
fn test_plugin_registry_set_status_returns_not_found_for_missing_plugin() {
    let mut registry = PluginRegistry::new();
    let res = registry.set_status("unknown-id", false);
    assert!(matches!(res, Err(PluginError::NotFound(_))));
}

#[test]
fn test_query_compatible_excludes_disabled_plugins() {
    let mut registry = PluginRegistry::new();
    let mut bundle = mock_bundle("rgb-exg");
    bundle.inputs_spec.supported_mime_types = vec!["image/jpeg".to_string()];
    registry.register(bundle);

    let mut target = default_target_descriptor();
    target.mime_type = "image/jpeg".to_string();

    assert_eq!(registry.query_compatible(&target).len(), 1);

    registry.set_status("rgb-exg", false).unwrap();
    assert_eq!(
        registry.query_compatible(&target).len(),
        0,
        "Disabled plugins must be excluded from compatibility query results"
    );

    registry.set_status("rgb-exg", true).unwrap();
    assert_eq!(registry.query_compatible(&target).len(), 1);
}

#[tokio::test]
async fn test_app_state_has_plugins_and_concurrent_access() {
    let state = test_app_state(PluginRegistry::new(), None, PathBuf::from("/tmp"));

    {
        let mut reg = state.plugins.write().await;
        reg.register(mock_bundle("rgb-exg"));
    }

    let snapshot = {
        let reg = state.plugins.read().await;
        assert_eq!(reg.plugins.len(), 1);
        reg.clone()
    };
    assert_eq!(snapshot.get_summaries().len(), 1);
}

#[tokio::test]
async fn test_get_installed_plugins_internal_returns_summaries() {
    let mut registry = PluginRegistry::new();
    registry.register(mock_bundle("rgb-exg"));
    registry.register(mock_bundle("tree-count"));

    let app_state = test_app_state(registry, None, PathBuf::from("/tmp"));

    let mut summaries = get_installed_plugins_internal(&app_state).await.unwrap();
    summaries.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].id, "rgb-exg");
    assert_eq!(summaries[1].id, "tree-count");
}

#[tokio::test]
async fn test_query_compatible_plugins_internal_filters_targets() {
    let mut registry = PluginRegistry::new();
    let mut jpeg_only = mock_bundle("jpeg-only");
    jpeg_only.inputs_spec.supported_mime_types = vec!["image/jpeg".to_string()];
    registry.register(jpeg_only);

    let mut tiff_only = mock_bundle("tiff-only");
    tiff_only.inputs_spec.supported_mime_types = vec!["image/tiff".to_string()];
    registry.register(tiff_only);

    let app_state = test_app_state(registry, None, PathBuf::from("/tmp"));

    let target = TargetDescriptorDto {
        granularity: "single_image".to_string(),
        mime_type: "image/jpeg".to_string(),
        has_gps: true,
        has_altitude: true,
        has_aoi: false,
        has_resolution: true,
    };

    let matches = query_compatible_plugins_internal(target, &app_state)
        .await
        .unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].id, "jpeg-only");
}
