//! Unit tests murni (zero I/O) untuk `layer_state_logic`.

use std::collections::HashSet;

use crate::modules::module_03::layers::layer_state_logic::{
    clamp_opacity, filter_and_sort_layers_for_project_with_archived, is_orphan_session_layer,
    sanitize_layer_state,
};
use crate::modules::module_03::layers::layer_state_struct::LayerState;

fn sample_layer(
    id: &str,
    category: &str,
    source_type: Option<&str>,
    project_id: Option<&str>,
    session_id: Option<&str>,
    z_index: usize,
) -> LayerState {
    LayerState {
        layer_id: id.to_string(),
        layer_name: id.to_string(),
        category: category.to_string(),
        is_visible: true,
        opacity: 0.8,
        z_index,
        source_type: source_type.map(ToOwned::to_owned),
        source_id: session_id.map(ToOwned::to_owned),
        project_id: project_id.map(ToOwned::to_owned),
        session_id: session_id.map(ToOwned::to_owned),
    }
}

#[test]
fn test_clamp_opacity_bounds_and_non_finite() {
    assert_eq!(clamp_opacity(-0.5), 0.0);
    assert_eq!(clamp_opacity(1.8), 1.0);
    assert_eq!(clamp_opacity(0.65), 0.65);
    assert_eq!(clamp_opacity(f64::NAN), 1.0);
    assert_eq!(clamp_opacity(f64::INFINITY), 1.0);
    assert_eq!(clamp_opacity(f64::NEG_INFINITY), 1.0);
}

#[test]
fn test_sanitize_layer_state_rejects_blank_id_and_normalizes_fields() {
    let bad = sample_layer("   ", "aoi", Some("aoi"), None, None, 300);
    assert!(sanitize_layer_state(bad).is_err());

    let messy = LayerState {
        layer_id: "  aoi_polygons  ".to_string(),
        layer_name: "   ".to_string(),
        category: "  aoi ".to_string(),
        is_visible: false,
        opacity: 2.5,
        z_index: 440,
        source_type: Some(" aoi ".to_string()),
        source_id: Some("  aoi_polygons ".to_string()),
        project_id: Some("   ".to_string()),
        session_id: None,
    };

    let clean = sanitize_layer_state(messy).expect("valid sanitized layer");
    assert_eq!(clean.layer_id, "aoi_polygons");
    assert_eq!(clean.layer_name, "aoi_polygons");
    assert_eq!(clean.category, "aoi");
    assert!(!clean.is_visible);
    assert_eq!(clean.opacity, 1.0);
    assert_eq!(clean.project_id, None);
}

#[test]
fn test_is_orphan_session_layer_only_flags_deleted_sessions() {
    let live: HashSet<String> = ["ses_1".to_string()].into_iter().collect();

    let live_session_layer = sample_layer(
        "flight_session:ses_1",
        "image_overlay",
        Some("session_images"),
        Some("proj_a"),
        Some("ses_1"),
        300,
    );
    let dead_session_layer = sample_layer(
        "flight_session:ses_deleted",
        "image_overlay",
        Some("session_images"),
        Some("proj_a"),
        Some("ses_deleted"),
        301,
    );
    let aoi_layer = sample_layer("aoi_polygons", "aoi", Some("aoi"), None, None, 350);

    assert!(!is_orphan_session_layer(&live_session_layer, &live));
    assert!(is_orphan_session_layer(&dead_session_layer, &live));
    assert!(!is_orphan_session_layer(&aoi_layer, &live));
}

#[test]
fn test_filter_and_sort_layers_orders_by_z_index_desc_and_scopes_project() {
    let live: HashSet<String> = ["ses_a".to_string(), "ses_b".to_string()]
        .into_iter()
        .collect();

    let layers = vec![
        sample_layer(
            "ortho_a",
            "raster",
            Some("raster"),
            Some("proj_a"),
            None,
            240,
        ),
        sample_layer(
            "ortho_b",
            "raster",
            Some("raster"),
            Some("proj_b"),
            None,
            400,
        ),
        sample_layer(
            "flight_session:ses_a",
            "image_overlay",
            Some("session_images"),
            Some("proj_a"),
            Some("ses_a"),
            440,
        ),
        sample_layer(
            "flight_session:ses_b",
            "image_overlay",
            Some("session_images"),
            Some("proj_b"),
            Some("ses_b"),
            439,
        ),
        sample_layer(
            "flight_session:ses_gone",
            "image_overlay",
            Some("session_images"),
            Some("proj_a"),
            Some("ses_gone"),
            438,
        ),
        sample_layer("aoi_polygons", "aoi", Some("aoi"), None, None, 350),
    ];

    let result = filter_and_sort_layers_for_project_with_archived(
        layers,
        Some("proj_a"),
        &live,
        &HashSet::new(),
    );
    let ids: Vec<&str> = result.iter().map(|l| l.layer_id.as_str()).collect();
    assert_eq!(ids, vec!["flight_session:ses_a", "aoi_polygons", "ortho_a"]);
}

#[test]
fn test_is_orphan_detects_deleted_aoi_and_annotation_session_layers() {
    let live: HashSet<String> = ["ses_1".to_string()].into_iter().collect();

    let live_aoi = sample_layer(
        "aoi_session:ses_1",
        "aoi",
        Some("aoi"),
        Some("proj_a"),
        Some("ses_1"),
        420,
    );
    let orphan_aoi = sample_layer(
        "aoi_session:ses_gone",
        "aoi",
        Some("aoi"),
        Some("proj_a"),
        Some("ses_gone"),
        421,
    );
    let live_ann = sample_layer(
        "annotation_session:ses_1",
        "annotation",
        Some("annotation"),
        Some("proj_a"),
        Some("ses_1"),
        430,
    );
    let orphan_ann = sample_layer(
        "annotation_session:ses_gone",
        "annotation",
        Some("annotation"),
        Some("proj_a"),
        Some("ses_gone"),
        431,
    );
    let proj_level_ann = sample_layer(
        "spatial_annotations",
        "annotation",
        Some("annotation"),
        Some("proj_a"),
        None,
        432,
    );

    assert!(!is_orphan_session_layer(&live_aoi, &live));
    assert!(is_orphan_session_layer(&orphan_aoi, &live));
    assert!(!is_orphan_session_layer(&live_ann, &live));
    assert!(is_orphan_session_layer(&orphan_ann, &live));
    assert!(!is_orphan_session_layer(&proj_level_ann, &live));
}

#[test]
fn test_filter_and_sort_isolates_aoi_and_annotation_session_layers_by_project() {
    let live: HashSet<String> = ["ses_a".to_string(), "ses_b".to_string()]
        .into_iter()
        .collect();

    let layers = vec![
        sample_layer(
            "aoi_session:ses_a",
            "aoi",
            Some("aoi"),
            Some("proj_a"),
            Some("ses_a"),
            430,
        ),
        sample_layer(
            "aoi_session:ses_b",
            "aoi",
            Some("aoi"),
            Some("proj_b"),
            Some("ses_b"),
            435,
        ),
        sample_layer(
            "annotation_session:ses_a",
            "annotation",
            Some("annotation"),
            Some("proj_a"),
            Some("ses_a"),
            440,
        ),
        sample_layer(
            "annotation_session:ses_b",
            "annotation",
            Some("annotation"),
            Some("proj_b"),
            Some("ses_b"),
            439,
        ),
    ];

    let result = filter_and_sort_layers_for_project_with_archived(
        layers,
        Some("proj_a"),
        &live,
        &HashSet::new(),
    );
    let ids: Vec<&str> = result.iter().map(|l| l.layer_id.as_str()).collect();
    assert_eq!(ids, vec!["annotation_session:ses_a", "aoi_session:ses_a"]);
}

#[test]
fn test_spatial_result_layers_strictly_isolated_by_project_and_hide_archived() {
    let live: HashSet<String> = ["ses_active", "ses_arch", "ses_b"]
        .into_iter()
        .map(ToOwned::to_owned)
        .collect();
    let archived: HashSet<String> = ["ses_arch"].into_iter().map(ToOwned::to_owned).collect();

    let layers = vec![
        sample_layer(
            "sp_proj_a_active",
            "vector",
            Some("spatial_result"),
            Some("proj_a"),
            Some("ses_active"),
            440,
        ),
        sample_layer(
            "sp_proj_a_archived",
            "vector",
            Some("spatial_result"),
            Some("proj_a"),
            Some("ses_arch"),
            439,
        ),
        sample_layer(
            "sp_proj_a_ortho",
            "raster",
            Some("spatial_result"),
            Some("proj_a"),
            None,
            438,
        ),
        sample_layer(
            "sp_proj_b",
            "vector",
            Some("spatial_result"),
            Some("proj_b"),
            Some("ses_b"),
            437,
        ),
        sample_layer(
            "sp_legacy_null",
            "vector",
            Some("spatial_result"),
            None,
            None,
            436,
        ),
    ];

    let result =
        filter_and_sort_layers_for_project_with_archived(layers, Some("proj_a"), &live, &archived);
    let ids: Vec<&str> = result.iter().map(|l| l.layer_id.as_str()).collect();
    assert_eq!(ids, vec!["sp_proj_a_active", "sp_proj_a_ortho"]);
}
