//! Unit tests Diesel ORM untuk layanan persistensi catatan anotasi (`annotation_storage_io`).

use crate::modules::module_03::annotations::annotation_entity_struct::AnnotationFeature;
use crate::modules::module_03::annotations::annotation_storage_io::{
    delete_saved_annotation, get_annotation_by_id, get_saved_annotations, save_annotation,
    update_annotation,
};
use crate::modules::module_03::tests::open_in_memory_orm_db;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

#[test]
fn test_annotation_sqlite_crud() {
    let mut conn = open_in_memory_orm_db();

    let anno = AnnotationFeature {
        id: "anno_001".to_string(),
        schema_version: 1,
        text: "Pohon tumbang menutup jalan".to_string(),
        geometry: SpatialGeometry::Point {
            coordinates: vec![116.85, -1.22],
        },
        created_at: "2026-11-15T10:00:00Z".to_string(),
        image_id: None,
        calculated_area_sq_m: None,
        calculated_length_m: None,
    };

    save_annotation(&mut conn, &anno).expect("save");

    let found = get_annotation_by_id(&mut conn, "anno_001").expect("find");
    assert_eq!(found.text, "Pohon tumbang menutup jalan");
    assert_eq!(found.image_id, None);

    let updated = AnnotationFeature {
        text: "Pohon sudah dibersihkan".to_string(),
        ..found
    };
    update_annotation(&mut conn, &updated).expect("update");
    let found_updated = get_annotation_by_id(&mut conn, "anno_001").expect("find updated");
    assert_eq!(found_updated.text, "Pohon sudah dibersihkan");

    let list = get_saved_annotations(&mut conn).expect("list");
    assert_eq!(list.len(), 1);

    let deleted = delete_saved_annotation(&mut conn, "anno_001").expect("delete");
    assert!(deleted);
    assert!(get_annotation_by_id(&mut conn, "anno_001").is_err());
}
