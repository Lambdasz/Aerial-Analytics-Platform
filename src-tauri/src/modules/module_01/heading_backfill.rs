//! Startup backfill of the camera heading for rows imported before the
//! heading fell back to the XMP yaw tags (see [`super::camera_heading`]).
//!
//! A row is pending while `heading_checked IS NULL` and it has no heading.
//! Each pending row's library copy is re-read once, then `heading_checked`
//! is set, so the row is never read again. Rows that already carry a heading
//! are marked without reading anything. A row whose copy is missing stays
//! pending and is retried on the next start.

use std::path::Path;

use super::camera_heading::camera_heading_deg;
use super::metadata_extractor::extract_metadata;
use super::orm::SessionStore;

/// Fills in the heading for every pending row via [`SessionStore`] (Diesel ORM)
/// and returns how many rows got one. The database lock is held only for the
/// listing and for each single update, never while a file is read.
///
/// # Purity
///
/// Impure — reads image files and writes to the database.
pub fn backfill_heading(store: &SessionStore) -> usize {
    let pending = match store.pending_heading_rows() {
        Ok(rows) => rows,
        Err(err) => {
            eprintln!("warning: skipped the heading backfill: {err}");
            return 0;
        }
    };
    pending
        .into_iter()
        .filter(|(_, path)| Path::new(path).is_file())
        .filter_map(|(id, path)| {
            let heading = extract_metadata(Path::new(&path))
                .ok()
                .and_then(|metadata| camera_heading_deg(&metadata));
            store
                .apply_heading_update(&id, heading)
                .map_err(|err| eprintln!("warning: heading backfill failed for one image: {err}"))
                .ok()?;
            heading
        })
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ImageMetadata;
    use crate::modules::module_01::flight_session::image_from_metadata;
    use rusqlite::Connection;
    use uuid::Uuid;

    struct TestDb {
        _dir: tempfile::TempDir,
        conn: Connection,
        store: SessionStore,
    }

    fn test_db() -> TestDb {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("heading_backfill.db");
        let store = SessionStore::new(path.clone());
        store.run_migrations().expect("migrations");
        let conn = Connection::open(&path).expect("sqlite db");
        TestDb {
            _dir: dir,
            conn,
            store,
        }
    }

    fn heading_row(conn: &Connection, id: Uuid) -> (Option<f64>, Option<i64>) {
        conn.query_row(
            "SELECT heading_deg, heading_checked FROM image WHERE id = ?1",
            [id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap()
    }

    #[test]
    fn import_uses_the_yaw_fallback_and_marks_the_row_checked() {
        let env = test_db();
        let project = env.store.create_project("p".into(), None).unwrap();
        let session = env.store.create_session(project.id, None).unwrap();
        let metadata = ImageMetadata {
            gimbal_yaw_degree: Some(-45.0),
            ..ImageMetadata::default()
        };
        let image = image_from_metadata(Uuid::new_v4(), session.id, "/lib/a.jpg".into(), &metadata);
        assert_eq!(image.heading_deg, Some(315.0));
        env.store.insert_image(&image).unwrap();
        assert_eq!(heading_row(&env.conn, image.id), (Some(315.0), Some(1)));
        assert!(env.store.pending_heading_rows().unwrap().is_empty());
    }

    #[test]
    fn legacy_rows_are_marked_or_listed_and_updated_once() {
        let env = test_db();
        let project = env.store.create_project("p".into(), None).unwrap();
        let session = env.store.create_session(project.id, None).unwrap();
        let with_heading = image_from_metadata(
            Uuid::new_v4(),
            session.id,
            "/lib/a.jpg".into(),
            &ImageMetadata {
                heading_deg: Some(12.0),
                ..ImageMetadata::default()
            },
        );
        let without = image_from_metadata(
            Uuid::new_v4(),
            session.id,
            "/lib/b.jpg".into(),
            &ImageMetadata::default(),
        );
        env.store.insert_image(&with_heading).unwrap();
        env.store.insert_image(&without).unwrap();
        env.conn
            .execute("UPDATE image SET heading_checked = NULL", [])
            .unwrap();

        let pending = env.store.pending_heading_rows().unwrap();
        assert_eq!(
            pending,
            vec![(without.id.to_string(), "/lib/b.jpg".to_string())]
        );
        assert_eq!(
            heading_row(&env.conn, with_heading.id),
            (Some(12.0), Some(1))
        );

        env.store
            .apply_heading_update(&without.id.to_string(), Some(90.0))
            .unwrap();
        assert_eq!(heading_row(&env.conn, without.id), (Some(90.0), Some(1)));
        env.store
            .apply_heading_update(&without.id.to_string(), Some(180.0))
            .unwrap();
        assert_eq!(heading_row(&env.conn, without.id), (Some(90.0), Some(1)));
        assert!(env.store.pending_heading_rows().unwrap().is_empty());
    }
}
