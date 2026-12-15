//! Diesel ORM unit tests for orthomosaic persistence service and ACID transactions (`ortho_storage_io`).

use std::fs;

use diesel::prelude::*;

use crate::modules::module_03::layers::store as layer_store;
use crate::modules::module_03::orm_schema::project;
use crate::modules::module_03::ortho_source::ortho_metadata_struct::{
    BoundsMetadata, ImageCategory, JobRecord, StoredImageMetadata, TechnicalMetadata,
    UpdateOrthoImagePayload,
};
use crate::modules::module_03::ortho_source::runtime::job_lifecycle_io::load_job_record_with_conn;
use crate::modules::module_03::ortho_source::storage::ortho_storage_io::{
    commit_imported_ortho_with_conn, delete_ortho_db_records_with_conn, get_ortho_image_with_conn,
    list_ortho_images_with_conn, update_ortho_image_with_conn,
};
use crate::modules::module_03::tests::open_in_memory_orm_db;

fn seed_project(conn: &mut diesel::sqlite::SqliteConnection, id: &str) {
    diesel::insert_into(project::table)
        .values((
            project::id.eq(id),
            project::name.eq(id),
            project::created_at.eq("2026-12-06T00:00:00Z"),
            project::updated_at.eq("2026-12-06T00:00:00Z"),
        ))
        .execute(conn)
        .expect("seed project");
}

fn sample_ortho(id: &str, filename: &str, project_id: Option<&str>) -> StoredImageMetadata {
    StoredImageMetadata {
        schema_version: 1,
        id: id.to_string(),
        project_id: project_id.map(ToOwned::to_owned),
        filename: filename.to_string(),
        category: ImageCategory::Ortho,
        extension: "png".to_string(),
        file_path: format!("/map_storage/images/{id}/display.png"),
        size_bytes: 4096,
        dimensions: Some([2000, 1500]),
        thumbnail_url: Some(format!("/map_storage/images/{id}/display.png")),
        bounds: Some([[-1.25, 116.80], [-1.20, 116.85]]),
        aspect_ratio: Some(2000.0 / 1500.0),
        display_size_bytes: Some(2048),
        display_dimensions: Some([1000, 750]),
        warnings: Some(vec!["Contoh peringatan".to_string()]),
        imported_at: Some("2026-12-06T08:00:00Z".to_string()),
        updated_at: None,
        is_corrupted: Some(false),
    }
}

#[test]
fn test_ortho_sqlite_crud_and_acid_commit_and_layer_sync() {
    let mut conn = open_in_memory_orm_db();
    seed_project(&mut conn, "proj_a");
    seed_project(&mut conn, "proj_b");
    let temp = tempfile::tempdir().expect("tempdir");
    let images_dir = temp.path();

    let id = "ortho_1799000000001";
    let asset_dir = images_dir.join(id);
    fs::create_dir_all(&asset_dir).expect("create asset dir");
    fs::write(asset_dir.join("display.png"), b"fake-png-bytes").expect("write display");

    let meta = sample_ortho(id, "Blok Sawit Utara", Some("proj_a"));
    let tech = TechnicalMetadata {
        schema_version: 1,
        image_id: id.to_string(),
        import_mode: "B".to_string(),
        source_format: "geotiff".to_string(),
        source_filename: "Blok Sawit Utara".to_string(),
        source_dimensions: [2000, 1500],
        display_dimensions: [1000, 750],
        source_file_size_bytes: 4096,
        display_file_size_bytes: 2048,
        display_format: "png".to_string(),
        bounds: BoundsMetadata {
            south: -1.25,
            west: 116.80,
            north: -1.20,
            east: 116.85,
            source: "geotiff".to_string(),
        },
        source_crs: "EPSG:4326".to_string(),
        exif_summary: None,
        tiff_technical_details: None,
        imported_at: "2026-12-06T08:00:00Z".to_string(),
        warnings: vec![],
    };
    let final_job = JobRecord {
        job_id: "job_ortho_1".to_string(),
        status: "completed".to_string(),
        stage: "selesai".to_string(),
        progress_percent: 100.0,
        message: "Berhasil".to_string(),
        created_at: "2026-12-06T07:59:00Z".to_string(),
        updated_at: "2026-12-06T08:00:00Z".to_string(),
        error: None,
        result_image_id: Some(id.to_string()),
    };

    commit_imported_ortho_with_conn(
        &mut conn,
        &meta,
        Some(&tech),
        "Blok Sawit Utara",
        Some(&final_job),
    )
    .expect("acid commit");

    let listed = list_ortho_images_with_conn(&mut conn, images_dir, Some("proj_a")).expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].filename, "Blok Sawit Utara");
    assert_eq!(listed[0].project_id.as_deref(), Some("proj_a"));
    assert_eq!(listed[0].is_corrupted, Some(false));

    // New project (proj_b) and None must not load orthomosaics belonging to proj_a
    let listed_other =
        list_ortho_images_with_conn(&mut conn, images_dir, Some("proj_b")).expect("list proj_b");
    assert!(listed_other.is_empty());
    let listed_none = list_ortho_images_with_conn(&mut conn, images_dir, None).expect("list none");
    assert!(listed_none.is_empty());

    let loaded_job = load_job_record_with_conn(&mut conn, "job_ortho_1")
        .expect("load job")
        .expect("job exists");
    assert_eq!(loaded_job.result_image_id.as_deref(), Some(id));

    let updated = update_ortho_image_with_conn(
        &mut conn,
        images_dir,
        UpdateOrthoImagePayload {
            id: id.to_string(),
            filename: Some("Blok Sawit Revisi".to_string()),
            west: Some(116.81),
            south: None,
            east: None,
            north: None,
        },
    )
    .expect("update");
    assert_eq!(updated.filename, "Blok Sawit Revisi");
    assert_eq!(updated.bounds, Some([[-1.25, 116.81], [-1.20, 116.85]]));

    let layers = layer_store::get_saved_layers_for_project(&mut conn, Some("proj_a"))
        .expect("layers proj_a");
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].layer_name, "Blok Sawit Revisi");
    assert_eq!(layers[0].project_id.as_deref(), Some("proj_a"));
    assert!(
        layer_store::get_saved_layers_for_project(&mut conn, Some("proj_b"))
            .expect("layers proj_b")
            .is_empty()
    );

    // Delete binary files on disk -> is_corrupted must become true
    fs::remove_dir_all(&asset_dir).expect("remove binary dir");
    let after_missing = get_ortho_image_with_conn(&mut conn, images_dir, id).expect("get");
    assert_eq!(after_missing.is_corrupted, Some(true));

    let (ortho_deleted, layer_deleted) =
        delete_ortho_db_records_with_conn(&mut conn, id).expect("delete db records");
    assert!(ortho_deleted);
    assert!(layer_deleted);
    assert!(get_ortho_image_with_conn(&mut conn, images_dir, id).is_err());

    // ON DELETE SET NULL: import_job history stays intact and result_image_id becomes None
    let job_after_delete = load_job_record_with_conn(&mut conn, "job_ortho_1")
        .expect("load job after ortho delete")
        .expect("job row preserved");
    assert_eq!(job_after_delete.result_image_id, None);
}
