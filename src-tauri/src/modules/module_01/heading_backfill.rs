//! Startup backfill of the camera heading for rows imported before the
//! heading fell back to the XMP yaw tags (see [`super::camera_heading`]).
//!
//! A row is pending while `heading_checked IS NULL` and it has no heading.
//! Each pending row's library copy is re-read once, then `heading_checked`
//! is set, so the row is never read again. Rows that already carry a heading
//! are marked without reading anything. A row whose copy is missing stays
//! pending and is retried on the next start.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection};

use super::camera_heading::camera_heading_deg;
use super::metadata_extractor::extract_metadata;

/// Marks every row that already has a heading, then lists `(id, file_path)`
/// of the rows still to be read.
///
/// # Purity
///
/// Impure — reads from and writes to the database.
pub(crate) fn pending_rows(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    conn.execute(
        "UPDATE image SET heading_checked = 1 \
         WHERE heading_checked IS NULL AND heading_deg IS NOT NULL",
        [],
    )?;
    let mut stmt = conn.prepare(
        "SELECT id, file_path FROM image WHERE heading_checked IS NULL AND heading_deg IS NULL",
    )?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect();
    rows
}

/// Writes one row's heading (possibly still `None`) and marks it checked.
///
/// # Purity
///
/// Impure — writes to the database.
pub(crate) fn apply_heading(
    conn: &Connection,
    image_id: &str,
    heading_deg: Option<f64>,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE image SET heading_deg = COALESCE(heading_deg, ?2), heading_checked = 1 \
         WHERE id = ?1 AND heading_checked IS NULL",
        params![image_id, heading_deg],
    )?;
    Ok(())
}

/// Fills in the heading for every pending row and returns how many rows got
/// one. The database lock is held only for the listing and for each single
/// update, never while a file is read.
///
/// # Purity
///
/// Impure — reads image files and writes to the database.
pub fn backfill_heading(db: &Mutex<Connection>) -> usize {
    let pending = match db.lock().map(|conn| pending_rows(&conn)) {
        Ok(Ok(rows)) => rows,
        Ok(Err(err)) => {
            eprintln!("warning: skipped the heading backfill: {err}");
            return 0;
        }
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
            let conn = db.lock().ok()?;
            apply_heading(&conn, &id, heading)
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
    use crate::modules::module_01::flight_session::{
        image_from_metadata, init_schema, insert_image,
    };
    use crate::modules::module_01::test_support::{seed_project, seed_session};
    use uuid::Uuid;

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
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        let project = seed_project(&conn, "p".into(), None).unwrap();
        let session = seed_session(&conn, project.id, None).unwrap();
        let metadata = ImageMetadata {
            gimbal_yaw_degree: Some(-45.0),
            ..ImageMetadata::default()
        };
        let image = image_from_metadata(Uuid::new_v4(), session.id, "/lib/a.jpg".into(), &metadata);
        assert_eq!(image.heading_deg, Some(315.0));
        insert_image(&conn, &image).unwrap();
        assert_eq!(heading_row(&conn, image.id), (Some(315.0), Some(1)));
        assert!(pending_rows(&conn).unwrap().is_empty());
    }

    #[test]
    fn legacy_rows_are_marked_or_listed_and_updated_once() {
        let conn = Connection::open_in_memory().unwrap();
        init_schema(&conn).unwrap();
        let project = seed_project(&conn, "p".into(), None).unwrap();
        let session = seed_session(&conn, project.id, None).unwrap();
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
        insert_image(&conn, &with_heading).unwrap();
        insert_image(&conn, &without).unwrap();
        conn.execute("UPDATE image SET heading_checked = NULL", [])
            .unwrap();

        let pending = pending_rows(&conn).unwrap();
        assert_eq!(
            pending,
            vec![(without.id.to_string(), "/lib/b.jpg".to_string())]
        );
        assert_eq!(heading_row(&conn, with_heading.id), (Some(12.0), Some(1)));

        apply_heading(&conn, &without.id.to_string(), Some(90.0)).unwrap();
        assert_eq!(heading_row(&conn, without.id), (Some(90.0), Some(1)));
        apply_heading(&conn, &without.id.to_string(), Some(180.0)).unwrap();
        assert_eq!(heading_row(&conn, without.id), (Some(90.0), Some(1)));
        assert!(pending_rows(&conn).unwrap().is_empty());
    }
}
