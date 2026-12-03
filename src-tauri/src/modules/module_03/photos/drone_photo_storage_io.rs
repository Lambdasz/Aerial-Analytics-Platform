//! Layanan persistensi SQLite untuk entitas foto drone yang tersambung ke sumber foto Modul 1 (`image`) dan tabel `photo`.

use std::collections::HashSet;
use std::path::Path;

use rusqlite::{params, Connection};

use super::drone_photo_struct::PhotoMetadata;
use crate::modules::module_03::error::MapControllerError;

/// Menyimpan metadata foto drone ke tabel SQLite `photo`.
pub fn save_photo(
    conn: &Connection,
    photo: PhotoMetadata,
) -> Result<PhotoMetadata, MapControllerError> {
    conn.execute(
        "INSERT INTO photo (
            id, session_id, image_id, schema_version,
            file_name, latitude, longitude, altitude_agl,
            heading_deg, thumbnail_path, created_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
        ON CONFLICT(id) DO UPDATE SET
            session_id = COALESCE(excluded.session_id, photo.session_id),
            image_id = COALESCE(excluded.image_id, photo.image_id),
            file_name = excluded.file_name,
            latitude = excluded.latitude,
            longitude = excluded.longitude,
            altitude_agl = excluded.altitude_agl,
            heading_deg = excluded.heading_deg,
            thumbnail_path = excluded.thumbnail_path",
        params![
            photo.id,
            photo.session_id,
            photo.image_id,
            photo.schema_version,
            photo.file_name,
            photo.latitude,
            photo.longitude,
            photo.altitude_agl,
            photo.heading_deg,
            photo.thumbnail_path,
            photo.created_at,
        ],
    )
    .map_err(|e| MapControllerError::StorageError(e.to_string()))?;

    Ok(photo)
}

/// Mengambil seluruh metadata foto geotagged dari sumber Modul 1 (`image`)
/// serta entri tambahan dari tabel `photo` (terurut waktu terbaru).
pub fn get_photos(conn: &Connection) -> Result<Vec<PhotoMetadata>, MapControllerError> {
    let mut result = Vec::new();
    let mut seen_ids = HashSet::new();

    // 1. Baca langsung dari sumber foto utama Modul 1 (`image` table)
    if let Ok(mut img_stmt) = conn.prepare(
        "SELECT id, session_id, file_path, location_lat, location_lon,
                COALESCE(gps_altitude_m, 0.0), COALESCE(heading_deg, 0.0),
                COALESCE(captured_at, '')
         FROM image
         WHERE location_lat IS NOT NULL
           AND location_lon IS NOT NULL
           AND COALESCE(analysis_ready, 1) = 1
         ORDER BY captured_at DESC, id DESC",
    ) {
        if let Ok(rows) = img_stmt.query_map([], |row| {
            let id: String = row.get(0)?;
            let session_id: String = row.get(1)?;
            let file_path: String = row.get(2)?;
            let latitude: f64 = row.get(3)?;
            let longitude: f64 = row.get(4)?;
            let altitude_agl: f64 = row.get(5)?;
            let heading_deg: f64 = row.get(6)?;
            let created_at: String = row.get(7)?;

            let file_name = Path::new(&file_path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&file_path)
                .to_string();

            Ok(PhotoMetadata {
                id: id.clone(),
                session_id: Some(session_id),
                image_id: Some(id),
                schema_version: 1,
                file_name,
                latitude,
                longitude,
                altitude_agl,
                heading_deg,
                thumbnail_path: file_path,
                created_at,
            })
        }) {
            for photo in rows.flatten() {
                seen_ids.insert(photo.id.clone());
                result.push(photo);
            }
        }
    }

    // 2. Gabungkan entri mandiri di tabel `photo` Modul 3 yang belum ada di `seen_ids`
    let mut stmt = conn
        .prepare(
            "SELECT id, session_id, image_id, schema_version, file_name,
                    latitude, longitude, altitude_agl, heading_deg, thumbnail_path, created_at
             FROM photo ORDER BY created_at DESC",
        )
        .map_err(|e| MapControllerError::StorageError(e.to_string()))?;

    let rows = stmt
        .query_map([], |row| {
            Ok(PhotoMetadata {
                id: row.get(0)?,
                session_id: row.get(1)?,
                image_id: row.get(2)?,
                schema_version: row.get(3)?,
                file_name: row.get(4)?,
                latitude: row.get(5)?,
                longitude: row.get(6)?,
                altitude_agl: row.get(7)?,
                heading_deg: row.get(8)?,
                thumbnail_path: row.get(9)?,
                created_at: row.get(10)?,
            })
        })
        .map_err(|e| MapControllerError::StorageError(e.to_string()))?;

    for photo in rows.flatten() {
        let already_from_m1 = photo
            .image_id
            .as_ref()
            .is_some_and(|img_id| seen_ids.contains(img_id));
        if !already_from_m1 && seen_ids.insert(photo.id.clone()) {
            result.push(photo);
        }
    }

    result.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(result)
}

/// Menghapus foto berdasarkan ID dari tabel SQLite `photo`.
pub fn delete_photo(conn: &Connection, id: &str) -> Result<bool, MapControllerError> {
    let changes = conn
        .execute("DELETE FROM photo WHERE id = ?1", params![id])
        .map_err(|e| MapControllerError::StorageError(e.to_string()))?;
    Ok(changes > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::module_03::schema::migrate_map_schema;

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().expect("in-memory db");
        crate::modules::module_01::init_schema(&conn).expect("init module 01 schema");
        migrate_map_schema(&conn).expect("schema migration");
        conn
    }

    #[test]
    fn test_photo_sqlite_crud() {
        let conn = memory_db();

        let photo = PhotoMetadata {
            id: "photo_001".to_string(),
            session_id: None,
            image_id: None,
            schema_version: 1,
            file_name: "DJI_0042.JPG".to_string(),
            latitude: -1.245,
            longitude: 116.845,
            altitude_agl: 85.5,
            heading_deg: 180.0,
            thumbnail_path: "/tmp/thumb_0042.jpg".to_string(),
            created_at: "2026-11-15T12:00:00Z".to_string(),
        };

        let saved = save_photo(&conn, photo.clone()).expect("save");
        assert_eq!(saved.id, "photo_001");

        let list = get_photos(&conn).expect("get_photos");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].file_name, "DJI_0042.JPG");

        let deleted = delete_photo(&conn, "photo_001").expect("delete");
        assert!(deleted);
        assert!(get_photos(&conn).expect("get_photos").is_empty());
    }

    #[test]
    fn test_get_photos_reads_module_01_image_source() {
        let conn = memory_db();

        conn.execute(
            "INSERT INTO project (id, name, created_at, updated_at) VALUES ('proj_1', 'Project A', '2026-11-29T00:00:00Z', '2026-11-29T00:00:00Z')",
            [],
        )
        .expect("insert project");
        conn.execute(
            "INSERT INTO session (id, project_id, name, created_at, updated_at) VALUES ('sess_1', 'proj_1', 'Flight 1', '2026-11-29T00:00:00Z', '2026-11-29T00:00:00Z')",
            [],
        )
        .expect("insert session");
        conn.execute(
            "INSERT INTO image (
                id, session_id, file_path, location_lat, location_lon,
                captured_at, gps_altitude_m, heading_deg, analysis_ready
             ) VALUES (
                'img_m1_01', 'sess_1', '/lib/projects/proj_1/sessions/sess_1/images/DJI_0100.JPG',
                -1.250, 116.850, '2026-11-29T08:00:00Z', 95.0, 45.0, 1
             )",
            [],
        )
        .expect("insert module 1 image");

        let list = get_photos(&conn).expect("get_photos");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "img_m1_01");
        assert_eq!(list[0].image_id.as_deref(), Some("img_m1_01"));
        assert_eq!(list[0].session_id.as_deref(), Some("sess_1"));
        assert_eq!(list[0].file_name, "DJI_0100.JPG");
        assert!((list[0].latitude - (-1.250)).abs() < 1e-6);
        assert!((list[0].altitude_agl - 95.0).abs() < 1e-6);
        assert!((list[0].heading_deg - 45.0).abs() < 1e-6);
    }
}
