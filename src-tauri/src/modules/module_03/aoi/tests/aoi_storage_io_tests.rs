//! Unit tests Diesel ORM untuk layanan persistensi Area of Interest (`aoi_storage_io`).

use crate::modules::module_03::aoi::aoi_entity_struct::{AoiFeature, AoiGeometry, AoiProperties};
use crate::modules::module_03::aoi::aoi_storage_io::{delete_saved_aoi, get_saved_aois, save_aoi};
use crate::modules::module_03::tests::open_in_memory_orm_db;

#[test]
fn test_aoi_sqlite_crud() {
    let mut conn = open_in_memory_orm_db();

    let aoi = AoiFeature {
        r#type: "Feature".to_string(),
        properties: AoiProperties {
            aoi_id: "aoi_test_1".to_string(),
            project_id: None,
            session_id: None,
            name: "Kebun Sawit A".to_string(),
            aoi_type: Some("Kelapa Sawit".to_string()),
            calculated_area_sq_m: 1000.0,
            perimeter_m: 120.0,
            created_at: "2026-11-15T12:00:00Z".to_string(),
        },
        geometry: AoiGeometry {
            r#type: "Polygon".to_string(),
            coordinates: vec![vec![
                [116.85, -1.22],
                [116.86, -1.22],
                [116.86, -1.23],
                [116.85, -1.22],
            ]],
        },
    };

    save_aoi(&mut conn, &aoi).expect("save aoi");

    let aois = get_saved_aois(&mut conn).expect("get aois");
    assert_eq!(aois.len(), 1);
    assert_eq!(aois[0].properties.name, "Kebun Sawit A");
    assert_eq!(aois[0].geometry.coordinates.len(), 1);

    let deleted = delete_saved_aoi(&mut conn, "aoi_test_1").expect("delete aoi");
    assert!(deleted);

    let aois_after = get_saved_aois(&mut conn).expect("get aois after delete");
    assert!(aois_after.is_empty());
}
