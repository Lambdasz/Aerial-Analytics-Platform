use std::collections::HashMap;

use serde_json::{json, Value};

use super::fixtures::make_bundle;
use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::executor::request_validation::{
    extract_request_contract, validate_aoi, validate_mime_type, validate_parameters,
};
use crate::plugin_manager::registry::PluginRegistry;

fn defs() -> Value {
    json!([
        {"name": "threshold", "label": "T", "type": "number", "default": 0.1, "min": 0.0, "max": 1.0},
        {"name": "grid_size", "label": "G", "type": "number", "default": 4, "min": 1, "max": 32},
        {"name": "method", "label": "M", "type": "select", "default": "ExG", "options": ["ExG", "ExR", "VARI"]},
        {"name": "refine", "label": "R", "type": "boolean", "default": true},
        {"name": "image_bounds", "label": "B", "type": "string", "default": ""}
    ])
}

fn params(pairs: &[(&str, Value)]) -> HashMap<String, Value> {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

#[test]
fn accepts_valid_values_unchanged() {
    let given = params(&[
        ("threshold", json!(0.25)),
        ("grid_size", json!(8)),
        ("method", json!("VARI")),
        ("refine", json!(false)),
    ]);
    assert_eq!(validate_parameters(&defs(), &given).unwrap(), given);
}

#[test]
fn normalises_form_strings_to_declared_types() {
    let given = params(&[
        ("threshold", json!(" 0.5 ")),
        ("grid_size", json!("8")),
        ("refine", json!("TRUE")),
    ]);
    let out = validate_parameters(&defs(), &given).unwrap();
    assert_eq!(out["threshold"], json!(0.5));
    assert_eq!(out["grid_size"], json!(8));
    assert_eq!(out["refine"], json!(true));
}

#[test]
fn boundaries_are_inclusive() {
    let given = params(&[("threshold", json!(1.0)), ("grid_size", json!(1))]);
    assert!(validate_parameters(&defs(), &given).is_ok());
}

#[test]
fn rejects_wrong_type_out_of_range_and_unknown_option_together() {
    let given = params(&[
        ("threshold", json!("abc")),
        ("grid_size", json!(1032)),
        ("method", json!("__bogus__")),
        ("refine", json!(3)),
    ]);
    match validate_parameters(&defs(), &given) {
        Err(PluginError::InvalidParameters(message)) => {
            assert!(
                message.contains("'threshold' must be a number"),
                "{message}"
            );
            assert!(
                message.contains("'grid_size' must be at most 32"),
                "{message}"
            );
            assert!(
                message.contains("'method' must be one of [ExG, ExR, VARI]"),
                "{message}"
            );
            assert!(
                message.contains("'refine' must be true or false"),
                "{message}"
            );
        }
        other => panic!("expected InvalidParameters, got {other:?}"),
    }
}

#[test]
fn rejects_non_finite_and_below_min() {
    let nan = params(&[("threshold", json!("NaN"))]);
    assert!(validate_parameters(&defs(), &nan).is_err());
    let low = params(&[("threshold", json!(-0.5))]);
    assert!(validate_parameters(&defs(), &low).is_err());
}

#[test]
fn passes_through_undeclared_keys_and_string_params() {
    let bounds = json!([-81.75, 41.30, -81.74, 41.31]);
    let given = params(&[
        ("image_bounds", bounds.clone()),
        ("plots_context", json!({"a": 1})),
    ]);
    let out = validate_parameters(&defs(), &given).unwrap();
    assert_eq!(out["image_bounds"], bounds);
    assert_eq!(out["plots_context"], json!({"a": 1}));
}

#[test]
fn drops_null_so_the_plugin_default_applies() {
    let given = params(&[("threshold", Value::Null)]);
    assert!(validate_parameters(&defs(), &given).unwrap().is_empty());
}

#[test]
fn drops_auto_for_numbers_but_not_for_selects() {
    let given = params(&[("threshold", json!("auto")), ("grid_size", json!(" AUTO "))]);
    assert!(validate_parameters(&defs(), &given).unwrap().is_empty());
    let select = params(&[("method", json!("auto"))]);
    assert!(validate_parameters(&defs(), &select).is_err());
}

#[test]
fn accepts_wrapped_definitions_and_missing_definitions() {
    let wrapped = json!({"parameters": defs()});
    let bad = params(&[("threshold", json!(9))]);
    assert!(validate_parameters(&wrapped, &bad).is_err());
    // A plugin with no declared parameters accepts anything.
    assert!(validate_parameters(&json!({}), &bad).is_ok());
}

#[test]
fn mime_type_must_be_declared() {
    let supported = vec!["image/jpeg".to_string(), "image/png".to_string()];
    assert!(validate_mime_type(&supported, "image/png").is_ok());
    assert!(validate_mime_type(&supported, "IMAGE/JPEG").is_ok());
    let err = validate_mime_type(&supported, "application/pdf").unwrap_err();
    assert_eq!(err.code(), "UNSUPPORTED_MIME_TYPE");
    assert!(validate_mime_type(&[], "application/pdf").is_ok());
}

#[test]
fn contract_comes_from_the_registered_bundle() {
    let mut registry = PluginRegistry::new();
    let mut bundle = make_bundle("p1", true, None);
    bundle.parameters_raw = defs();
    registry.register(bundle);
    let contract = extract_request_contract("p1", &registry).unwrap();
    assert_eq!(contract.parameter_defs, defs());
    assert_eq!(
        contract.supported_mime_types,
        vec!["image/jpeg".to_string()]
    );
    assert!(extract_request_contract("missing", &registry).is_err());
}

#[test]
fn aoi_must_be_a_readable_wgs84_polygon() {
    let ring = json!([
        [116.85, -1.25],
        [116.86, -1.25],
        [116.86, -1.24],
        [116.85, -1.25]
    ]);
    let polygon = json!({ "type": "geojson_polygon",
        "geometry": { "type": "Polygon", "coordinates": [ring] } });
    let multi = json!({ "type": "geojson_polygon",
        "geometry": { "type": "MultiPolygon", "coordinates": [[ring]] } });
    let bbox = json!({ "type": "geojson_bbox",
        "geometry": { "type": "Polygon", "coordinates": [116.85, -1.25, 116.86, -1.24] } });
    assert!(validate_aoi(None).is_ok());
    assert!(validate_aoi(Some(&Value::Null)).is_ok());
    assert!(validate_aoi(Some(&polygon)).is_ok());
    assert!(validate_aoi(Some(&multi)).is_ok());
    assert!(validate_aoi(Some(&bbox)).is_ok());

    let two_points = json!({ "type": "geojson_polygon",
        "geometry": { "type": "Polygon", "coordinates": [[[0, 0], [1, 1]]] } });
    let projected = json!({ "type": "geojson_polygon",
        "geometry": { "type": "Polygon", "coordinates": [[[500000, 9800000], [500100, 9800000], [500100, 9800100]]] } });
    let point = json!({ "type": "geojson_polygon",
        "geometry": { "type": "Point", "coordinates": [0, 0] } });
    for bad in [two_points, projected, point] {
        let err = validate_aoi(Some(&bad)).unwrap_err();
        assert!(matches!(err, PluginError::InvalidAoi(_)), "{bad}");
        assert_eq!(err.code(), "INVALID_AOI");
    }
}
