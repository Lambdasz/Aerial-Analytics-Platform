//! Unit tests for ORM mapping and update rules in `ortho_orm_struct`.

use crate::modules::module_03::ortho_source::ortho_metadata_struct::{
    ImageCategory, JobRecord, StoredImageMetadata, UpdateOrthoImagePayload,
};
use crate::modules::module_03::ortho_source::storage::ortho_orm_struct::{
    apply_ortho_image_update, ImportJobRow, OrthoImageRow,
};

fn sample_meta() -> StoredImageMetadata {
    StoredImageMetadata {
        schema_version: 1,
        id: "ortho_1000".to_string(),
        project_id: None,
        filename: "Kebun Sawit.tif".to_string(),
        category: ImageCategory::Ortho,
        extension: "png".to_string(),
        file_path: "/map_storage/images/ortho_1000/display.png".to_string(),
        size_bytes: 2048,
        dimensions: Some([4000, 3000]),
        thumbnail_url: Some("/map_storage/images/ortho_1000/display.png".to_string()),
        bounds: Some([[-1.25, 116.80], [-1.20, 116.85]]),
        aspect_ratio: Some(4000.0 / 3000.0),
        display_size_bytes: Some(1024),
        display_dimensions: Some([2000, 1500]),
        warnings: Some(vec!["Peringatan uji".to_string()]),
        imported_at: Some("2026-12-06T00:00:00Z".to_string()),
        updated_at: None,
        is_corrupted: Some(false),
    }
}

#[test]
fn test_ortho_image_row_roundtrip_is_lossless() {
    let meta = sample_meta();
    let row = OrthoImageRow::from_metadata(&meta, None, None, None, "2026-12-06T00:00:00Z")
        .expect("from_metadata");
    let restored = row.into_metadata(false, None);
    assert_eq!(restored, meta);
}

#[test]
fn test_apply_ortho_image_update_preserves_immutable_fields() {
    let current = sample_meta();
    let payload = UpdateOrthoImagePayload {
        id: current.id.clone(),
        filename: Some("  Kebun Baru  ".to_string()),
        west: Some(116.81),
        south: None,
        east: None,
        north: None,
    };

    let updated =
        apply_ortho_image_update(&current, &payload, "2026-12-06T12:00:00Z").expect("valid update");

    assert_eq!(updated.id, current.id);
    assert_eq!(updated.imported_at, current.imported_at);
    assert_eq!(updated.schema_version, current.schema_version);
    assert_eq!(updated.filename, "Kebun Baru");
    assert_eq!(updated.bounds, Some([[-1.25, 116.81], [-1.20, 116.85]]));
    assert_eq!(updated.updated_at.as_deref(), Some("2026-12-06T12:00:00Z"));
}

#[test]
fn test_apply_ortho_image_update_rejects_empty_filename() {
    let current = sample_meta();
    let payload = UpdateOrthoImagePayload {
        id: current.id.clone(),
        filename: Some("   ".to_string()),
        west: None,
        south: None,
        east: None,
        north: None,
    };
    assert!(apply_ortho_image_update(&current, &payload, "2026-12-06T12:00:00Z").is_err());
}

#[test]
fn test_import_job_row_roundtrip() {
    let record = JobRecord {
        job_id: "job_42".to_string(),
        status: "completed".to_string(),
        stage: "selesai".to_string(),
        progress_percent: 100.0,
        message: "Selesai".to_string(),
        created_at: "2026-12-06T00:00:00Z".to_string(),
        updated_at: "2026-12-06T00:01:00Z".to_string(),
        error: None,
        result_image_id: Some("ortho_1000".to_string()),
    };

    let restored = ImportJobRow::from_record(&record).into_record();
    assert_eq!(restored, record);
}
