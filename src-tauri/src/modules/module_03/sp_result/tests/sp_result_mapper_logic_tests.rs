//! Unit tests murni (zero I/O) untuk `sp_result_mapper_logic`.

use crate::modules::module_03::sp_result::sp_result_mapper_logic::{
    apply_spatial_result_update, extract_summary_extra_meta, row_to_summary, SummaryExtraMeta,
};
use crate::modules::module_03::sp_result::sp_result_orm_struct::SpResultRow;
use crate::modules::module_03::sp_result::types::{
    FieldDef, LayerDisplayMode, LayerPayload, SpatialProperties, SpatialResult,
    UpdateSpatialResultPayload,
};
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

fn sample_sp_result_row(display_preference: &LayerDisplayMode, extra: &str) -> SpResultRow {
    SpResultRow {
        layer_id: "layer_01".to_string(),
        project_id: None,
        session_id: None,
        layer_name: "Vegetasi ExG".to_string(),
        display_preference: serde_json::to_string(display_preference).expect("serialize pref"),
        feature_count: 3,
        concurrency_token: Some("tok_1".to_string()),
        extra: extra.to_string(),
        created_at: "2026-12-13T10:00:00Z".to_string(),
        updated_at: "2026-12-13T10:05:00Z".to_string(),
    }
}

#[test]
fn test_extract_summary_extra_meta_parses_metrics_aoi_and_ignores_nulls() {
    let raw = serde_json::json!({
        "aoi_name": "  Blok Utara  ",
        "plugin_execution_id": "exec_1",
        "metrics": {
            "green_coverage": 1200.5,
            "avg_confidence": null,
            "method_used": "ExG",
            "is_valid": true,
            "nested_object": { "ignored": 1 },
            "array_value": [1, 2, 3]
        }
    })
    .to_string();

    let meta = extract_summary_extra_meta(&raw);
    assert_eq!(
        meta,
        SummaryExtraMeta {
            aoi_name: Some("Blok Utara".to_string()),
            plugin_execution_id: Some("exec_1".to_string()),
            metrics_count: 3,
        }
    );
}

#[test]
fn test_extract_summary_extra_meta_handles_empty_or_malformed_json() {
    assert_eq!(
        extract_summary_extra_meta("{}"),
        SummaryExtraMeta::default()
    );
    assert_eq!(extract_summary_extra_meta(""), SummaryExtraMeta::default());
    assert_eq!(
        extract_summary_extra_meta("{broken json"),
        SummaryExtraMeta::default()
    );
    assert_eq!(
        extract_summary_extra_meta(r#"{"aoi_name":"   ","metrics":null}"#),
        SummaryExtraMeta::default()
    );
}

#[test]
fn test_row_to_summary_reflects_custom_fields_and_edited_features() {
    let base_pref = LayerDisplayMode::Polygon {
        color: "#22c55e".to_string(),
        opacity: 0.5,
        image_url: None,
        fields: Some(vec![FieldDef {
            key: "area_sqm".to_string(),
            label: "Area".to_string(),
            unit: Some("m²".to_string()),
            visible: true,
            custom: false,
            kind: Some("number".to_string()),
        }]),
    };

    let clean = row_to_summary(sample_sp_result_row(&base_pref, "{}"), false);
    assert!(!clean.has_manual_edits);

    let edited_feat = row_to_summary(sample_sp_result_row(&base_pref, "{}"), true);
    assert!(edited_feat.has_manual_edits);

    let custom_pref = LayerDisplayMode::Polygon {
        color: "#22c55e".to_string(),
        opacity: 0.5,
        image_url: None,
        fields: Some(vec![FieldDef {
            key: "catatan_lapangan".to_string(),
            label: "Catatan Lapangan".to_string(),
            unit: None,
            visible: true,
            custom: true,
            kind: Some("text".to_string()),
        }]),
    };
    let custom_summary = row_to_summary(sample_sp_result_row(&custom_pref, "{}"), false);
    assert!(custom_summary.has_manual_edits);
}

#[test]
fn test_apply_spatial_result_update_deletes_and_replaces_vector_photo() {
    let vector_payload = LayerPayload {
        layer_id: "vec_1".to_string(),
        project_id: None,
        session_id: None,
        layer_name: "Deteksi Pohon".to_string(),
        display_preference: LayerDisplayMode::Polygon {
            color: "#16a34a".to_string(),
            opacity: 0.6,
            image_url: Some("images/result_image/old.png".to_string()),
            fields: None,
        },
        spatial_results: vec![],
        updated_at: None,
        concurrency_token: None,
        extra: serde_json::Map::new(),
    };

    let deleted = apply_spatial_result_update(
        vector_payload.clone(),
        UpdateSpatialResultPayload {
            id: "vec_1".to_string(),
            image_action: Some("delete".to_string()),
            ..Default::default()
        },
        "2026-12-13T11:00:00Z".to_string(),
    );
    match deleted.display_preference {
        LayerDisplayMode::Polygon { image_url, .. } => assert_eq!(image_url, None),
        _ => panic!("expected Polygon display_preference"),
    }

    let replaced = apply_spatial_result_update(
        vector_payload,
        UpdateSpatialResultPayload {
            id: "vec_1".to_string(),
            image_action: Some("replace".to_string()),
            image_path: Some("images/result_image/new.jpg".to_string()),
            ..Default::default()
        },
        "2026-12-13T11:01:00Z".to_string(),
    );
    match replaced.display_preference {
        LayerDisplayMode::Polygon { image_url, .. } => {
            assert_eq!(image_url.as_deref(), Some("images/result_image/new.jpg"));
        }
        _ => panic!("expected Polygon display_preference"),
    }

    // Layer ImageOverlay tidak boleh kehilangan path raster utamanya saat image_action == "delete"
    let overlay_payload = LayerPayload {
        layer_id: "ov_1".to_string(),
        project_id: None,
        session_id: None,
        layer_name: "Mask Vegetasi".to_string(),
        display_preference: LayerDisplayMode::ImageOverlay {
            image_url: "images/result_image/mask.png".to_string(),
            opacity: 0.8,
            bounds: [[-1.23, 116.84], [-1.22, 116.85]],
            rotation_deg: None,
            fields: None,
        },
        spatial_results: vec![],
        updated_at: None,
        concurrency_token: None,
        extra: serde_json::Map::new(),
    };
    let overlay_after = apply_spatial_result_update(
        overlay_payload,
        UpdateSpatialResultPayload {
            id: "ov_1".to_string(),
            image_action: Some("delete".to_string()),
            ..Default::default()
        },
        "2026-12-13T11:02:00Z".to_string(),
    );
    match overlay_after.display_preference {
        LayerDisplayMode::ImageOverlay { image_url, .. } => {
            assert_eq!(image_url, "images/result_image/mask.png");
        }
        _ => panic!("expected ImageOverlay display_preference"),
    }
}

#[test]
fn test_layer_payload_serde_flattens_extra_metrics_and_aoi_to_top_level_json() {
    let mut extra = serde_json::Map::new();
    extra.insert("aoi_name".to_string(), serde_json::json!("AOI Blok Timur"));
    extra.insert(
        "plugin_execution_id".to_string(),
        serde_json::json!("exec_m4_99"),
    );
    extra.insert(
        "metrics".to_string(),
        serde_json::json!({
            "green_coverage": 42.75,
            "method_used": "ExG"
        }),
    );

    let payload = LayerPayload {
        layer_id: "ov_m4_99".to_string(),
        project_id: Some("proj_east".to_string()),
        session_id: Some("ses_morning".to_string()),
        layer_name: "Vegetation Mask".to_string(),
        display_preference: LayerDisplayMode::ImageOverlay {
            image_url: "images/result_image/mask.png".to_string(),
            opacity: 0.75,
            bounds: [[-1.23, 116.84], [-1.22, 116.85]],
            rotation_deg: None,
            fields: None,
        },
        spatial_results: vec![SpatialResult {
            source: "exec_m4_99".to_string(),
            geometry: SpatialGeometry::Point {
                coordinates: vec![116.845, -1.225],
            },
            properties: SpatialProperties::Generic(serde_json::Map::new()),
            image_url: None,
            edited_fields: None,
            extra: serde_json::Map::new(),
        }],
        updated_at: Some("2026-12-13T10:30:00Z".to_string()),
        concurrency_token: None,
        extra,
    };

    let json = serde_json::to_value(&payload).expect("serialize LayerPayload");
    assert_eq!(json["project_id"], serde_json::json!("proj_east"));
    assert_eq!(json["session_id"], serde_json::json!("ses_morning"));
    assert_eq!(json["aoi_name"], serde_json::json!("AOI Blok Timur"));
    assert_eq!(json["plugin_execution_id"], serde_json::json!("exec_m4_99"));
    assert_eq!(json["metrics"]["green_coverage"], serde_json::json!(42.75));
    assert_eq!(json["metrics"]["method_used"], serde_json::json!("ExG"));
}

#[test]
fn test_payload_header_and_summary_preserve_project_and_session_scope() {
    use crate::modules::module_03::sp_result::sp_result_mapper_logic::{
        payload_to_header_row, rows_to_layer_payload,
    };

    let payload = LayerPayload {
        layer_id: "sp_scoped_1".to_string(),
        project_id: Some("proj_alpha".to_string()),
        session_id: Some("ses_01".to_string()),
        layer_name: "Scoped Layer".to_string(),
        display_preference: LayerDisplayMode::Polygon {
            color: "#1a7f37".to_string(),
            opacity: 0.5,
            image_url: None,
            fields: None,
        },
        spatial_results: vec![],
        updated_at: Some("2026-12-13T10:00:00Z".to_string()),
        concurrency_token: None,
        extra: serde_json::Map::new(),
    };

    let header = payload_to_header_row(
        &payload,
        payload.project_id.clone(),
        payload.session_id.clone(),
        "2026-12-13T10:00:00Z",
    )
    .expect("header");
    assert_eq!(header.project_id.as_deref(), Some("proj_alpha"));
    assert_eq!(header.session_id.as_deref(), Some("ses_01"));

    let summary = row_to_summary(header.clone(), false);
    assert_eq!(summary.project_id.as_deref(), Some("proj_alpha"));
    assert_eq!(summary.session_id.as_deref(), Some("ses_01"));

    let roundtrip = rows_to_layer_payload(header, vec![]).expect("roundtrip");
    assert_eq!(roundtrip.project_id.as_deref(), Some("proj_alpha"));
    assert_eq!(roundtrip.session_id.as_deref(), Some("ses_01"));
}
