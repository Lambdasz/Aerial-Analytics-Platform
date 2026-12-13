//! Unit tests for annotation construction and metric calculation logic (`annotation_builder_logic`).

use crate::modules::module_03::annotations::annotation_builder_logic::create_annotation;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

#[test]
fn test_create_annotation_point() {
    let anno = create_annotation(
        "a1".into(),
        "Titik sampel".into(),
        SpatialGeometry::Point {
            coordinates: vec![116.833, -1.270],
        },
        "2026-11-29T00:00:00Z".into(),
        Some("proj_1".into()),
        Some("ses_1".into()),
    )
    .expect("valid point");
    assert_eq!(anno.project_id.as_deref(), Some("proj_1"));
    assert_eq!(anno.session_id.as_deref(), Some("ses_1"));
    assert_eq!(anno.calculated_area_sq_m, None);
    assert_eq!(anno.calculated_length_m, None);
}

#[test]
fn test_create_annotation_linestring_calculates_length() {
    let anno = create_annotation(
        "a2".into(),
        "Jalur inspeksi".into(),
        SpatialGeometry::LineString {
            coordinates: vec![vec![116.833, -1.270], vec![116.835, -1.270]],
        },
        "2026-11-29T00:00:00Z".into(),
        None,
        None,
    )
    .expect("valid linestring");
    assert_eq!(anno.calculated_area_sq_m, None);
    let len = anno.calculated_length_m.expect("length computed");
    assert!((len - 222.71).abs() < 2.0);
}

#[test]
fn test_create_annotation_polygon_calculates_area_and_perimeter() {
    let anno = create_annotation(
        "a3".into(),
        "Area temuan".into(),
        SpatialGeometry::Polygon {
            coordinates: vec![vec![
                vec![116.833, -1.270],
                vec![116.834, -1.270],
                vec![116.834, -1.271],
                vec![116.833, -1.271],
                vec![116.833, -1.270],
            ]],
        },
        "2026-11-29T00:00:00Z".into(),
        Some("  proj_x ".into()),
        Some("   ".into()),
    )
    .expect("valid polygon");
    assert_eq!(anno.project_id.as_deref(), Some("proj_x"));
    assert_eq!(anno.session_id, None);
    assert!(anno.calculated_area_sq_m.expect("area") > 0.0);
    assert!(anno.calculated_length_m.expect("perimeter") > 0.0);
}
