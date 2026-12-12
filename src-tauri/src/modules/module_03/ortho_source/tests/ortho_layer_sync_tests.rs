//! Pengujian unit Diesel ORM untuk sinkronisasi cascade & rekonsiliasi layer ortho.

use std::fs;

use diesel::prelude::*;

use crate::modules::module_03::annotations::annotation_entity_struct::AnnotationFeature;
use crate::modules::module_03::annotations::annotation_storage_io as anno_store;
use crate::modules::module_03::layers::layer_state_struct::LayerState;
use crate::modules::module_03::layers::layer_storage_io as layer_store;
use crate::modules::module_03::orm_schema::{image, project, session};
use crate::modules::module_03::ortho_source::ortho_layer_sync_io::{
    get_ortho_cascade_summary_with_conn, reconcile_storage_layers_in_dir,
};
use crate::modules::module_03::ortho_source::ortho_metadata_struct::{
    ImageCategory, StoredImageMetadata,
};
use crate::modules::module_03::tests::open_in_memory_orm_db;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

#[test]
fn test_cascade_summary_reads_sqlite_layer_and_annotations() {
    let mut conn = open_in_memory_orm_db();

    diesel::insert_into(project::table)
        .values((
            project::id.eq("proj_1"),
            project::name.eq("Project A"),
            project::created_at.eq("2026-12-03T00:00:00Z"),
            project::updated_at.eq("2026-12-03T00:00:00Z"),
        ))
        .execute(&mut conn)
        .expect("insert project");
    diesel::insert_into(session::table)
        .values((
            session::id.eq("sess_1"),
            session::project_id.eq("proj_1"),
            session::name.eq("Session 1"),
            session::created_at.eq("2026-12-03T00:00:00Z"),
            session::updated_at.eq("2026-12-03T00:00:00Z"),
        ))
        .execute(&mut conn)
        .expect("insert session");
    diesel::insert_into(image::table)
        .values((
            image::id.eq("ortho_123"),
            image::session_id.eq("sess_1"),
            image::file_path.eq("/tmp/ortho_123/display.jpg"),
            image::location_lat.eq(Some(-1.22)),
            image::location_lon.eq(Some(116.85)),
            image::captured_at.eq(Some("2026-12-03T00:00:00Z")),
            image::gps_altitude_m.eq(Some(100.0)),
            image::heading_deg.eq(Some(0.0)),
            image::analysis_ready.eq(Some(1)),
        ))
        .execute(&mut conn)
        .expect("insert image");

    let layer = LayerState {
        layer_id: "ortho_123".to_string(),
        layer_name: "Kebun Test".to_string(),
        category: "raster".to_string(),
        is_visible: true,
        opacity: 1.0,
        z_index: 10,
        source_type: Some("raster".to_string()),
        source_id: Some("ortho_123".to_string()),
    };
    layer_store::save_layer(&mut conn, &layer).expect("save layer");

    let anno = AnnotationFeature {
        id: "anno_1".to_string(),
        schema_version: 1,
        text: "Uji Anotasi".to_string(),
        geometry: SpatialGeometry::Point {
            coordinates: vec![116.85, -1.22],
        },
        created_at: "2026-12-03T00:00:00Z".to_string(),
        image_id: Some("ortho_123".to_string()),
        calculated_area_sq_m: None,
        calculated_length_m: None,
    };
    anno_store::save_annotation(&mut conn, &anno).expect("save annotation");

    let summary = get_ortho_cascade_summary_with_conn(&mut conn, "ortho_123").expect("summary");
    assert!(summary.layer_deleted);
    assert_eq!(summary.annotations_deleted_count, 1);
}

#[test]
fn test_reconcile_storage_layers_auto_heals_and_removes_orphan_sqlite_layers() {
    let mut conn = open_in_memory_orm_db();
    let temp_images = std::env::temp_dir().join(format!(
        "test_reconcile_sqlite_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let _ = fs::remove_dir_all(&temp_images);
    let valid_dir = temp_images.join("ortho_100");
    fs::create_dir_all(&valid_dir).expect("create valid ortho dir");

    let meta = StoredImageMetadata {
        schema_version: 1,
        id: "ortho_100".to_string(),
        filename: "AutoHealed.tif".to_string(),
        category: ImageCategory::Ortho,
        extension: "tif".to_string(),
        file_path: "/tmp/ortho_100/display.jpg".to_string(),
        size_bytes: 1024,
        dimensions: Some([100, 100]),
        thumbnail_url: None,
        bounds: Some([[-1.1, 116.8], [-1.0, 116.9]]),
        aspect_ratio: Some(1.0),
        display_size_bytes: None,
        display_dimensions: None,
        warnings: None,
        imported_at: Some("2026-12-03T00:00:00Z".to_string()),
        updated_at: None,
        is_corrupted: Some(false),
    };
    fs::write(
        valid_dir.join("meta.json"),
        serde_json::to_string_pretty(&meta).expect("serialize meta"),
    )
    .expect("write meta.json");

    let orphan_layer = LayerState {
        layer_id: "ortho_999".to_string(),
        layer_name: "Orphan".to_string(),
        category: "raster".to_string(),
        is_visible: true,
        opacity: 1.0,
        z_index: 10,
        source_type: Some("raster".to_string()),
        source_id: Some("ortho_999".to_string()),
    };
    layer_store::save_layer(&mut conn, &orphan_layer).expect("save orphan layer");

    reconcile_storage_layers_in_dir(&mut conn, &temp_images).expect("reconcile");

    // Migrasi legacy harus memindahkan meta.json ke tabel SQLite `ortho_image` dan menghapus file JSON lama
    assert!(
        !valid_dir.join("meta.json").exists(),
        "meta.json legacy harus dihapus setelah migrasi ke SQLite"
    );

    let layers = layer_store::get_saved_layers(&mut conn).expect("get layers");
    assert_eq!(layers.len(), 1);
    assert_eq!(layers[0].layer_id, "ortho_100");
    assert_eq!(layers[0].layer_name, "AutoHealed.tif");

    // Hapus layer, lalu jalankan reconcile lagi tanpa meta.json -> harus auto-heal dari tabel `ortho_image`
    layer_store::delete_saved_layer(&mut conn, "ortho_100").expect("delete layer");
    reconcile_storage_layers_in_dir(&mut conn, &temp_images).expect("reconcile from sqlite");
    let healed_layers = layer_store::get_saved_layers(&mut conn).expect("get healed layers");
    assert_eq!(healed_layers.len(), 1);
    assert_eq!(healed_layers[0].layer_id, "ortho_100");
    assert_eq!(healed_layers[0].layer_name, "AutoHealed.tif");

    let _ = fs::remove_dir_all(&temp_images);
}
