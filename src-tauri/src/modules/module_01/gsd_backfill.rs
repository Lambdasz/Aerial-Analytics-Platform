//! Startup backfill of camera tags and GSD for rows imported before the
//! `image` table stored them.
//!
//! A row is pending while `gsd_source IS NULL`. Each pending row's library
//! copy is re-read once; afterwards `gsd_source` holds the estimate's source
//! or [`GSD_UNAVAILABLE`], so the row is never read again. A row whose copy is
//! missing stays pending and is retried on the next start.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection};

use super::gsd::{estimate_gsd, GsdInput, GSD_UNAVAILABLE};
use super::metadata_extractor::extract_metadata;
use crate::models::ImageMetadata;

/// Values written back to one `image` row.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GsdUpdate {
    pub focal_length_mm: Option<f64>,
    pub focal_length_35mm: Option<u16>,
    pub relative_altitude_m: Option<f64>,
    pub gsd_m: Option<f64>,
    pub gsd_source: &'static str,
}

/// Builds the update for one image from its extracted metadata.
///
/// # Purity
///
/// Pure.
pub(crate) fn gsd_update(metadata: &ImageMetadata) -> GsdUpdate {
    let estimate = estimate_gsd(&GsdInput::from_metadata(metadata));
    GsdUpdate {
        focal_length_mm: metadata.focal_length_mm.map(f64::from),
        focal_length_35mm: metadata.focal_length_35mm,
        relative_altitude_m: metadata.relative_altitude_m,
        gsd_m: estimate.map(|e| e.gsd_m),
        gsd_source: estimate.map_or(GSD_UNAVAILABLE, |e| e.source.as_str()),
    }
}

/// Lists `(id, file_path)` of rows that have not been through GSD
/// estimation yet.
///
/// # Purity
///
/// Impure — reads from the database.
pub(crate) fn pending_rows(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare("SELECT id, file_path FROM image WHERE gsd_source IS NULL")?;
    let rows = stmt
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect();
    rows
}

/// Writes one update.
///
/// # Purity
///
/// Impure — writes to the database.
pub(crate) fn apply_update(
    conn: &Connection,
    image_id: &str,
    update: &GsdUpdate,
) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE image SET focal_length_mm = ?2, focal_length_35mm = ?3, \
            relative_altitude_m = ?4, gsd_m = ?5, gsd_source = ?6 \
         WHERE id = ?1 AND gsd_source IS NULL",
        params![
            image_id,
            update.focal_length_mm,
            update.focal_length_35mm.map(i64::from),
            update.relative_altitude_m,
            update.gsd_m,
            update.gsd_source,
        ],
    )?;
    Ok(())
}

/// Fills in GSD for every pending row and returns how many rows were
/// updated. The database lock is held only for the listing and for each
/// single update, never while a file is read.
///
/// # Purity
///
/// Impure — reads image files and writes to the database.
pub fn backfill_gsd(db: &Mutex<Connection>) -> usize {
    let pending = match db.lock() {
        Ok(conn) => pending_rows(&conn),
        Err(err) => {
            eprintln!("warning: skipped the GSD backfill: {err}");
            return 0;
        }
    };
    let pending = match pending {
        Ok(rows) => rows,
        Err(err) => {
            eprintln!("warning: skipped the GSD backfill: {err}");
            return 0;
        }
    };
    pending
        .into_iter()
        .filter(|(_, path)| Path::new(path).is_file())
        .filter_map(|(id, path)| {
            let update = extract_metadata(Path::new(&path)).map_or_else(
                |_| GsdUpdate {
                    focal_length_mm: None,
                    focal_length_35mm: None,
                    relative_altitude_m: None,
                    gsd_m: None,
                    gsd_source: GSD_UNAVAILABLE,
                },
                |metadata| gsd_update(&metadata),
            );
            let conn = db.lock().ok()?;
            apply_update(&conn, &id, &update)
                .map_err(|err| eprintln!("warning: GSD backfill failed for one image: {err}"))
                .ok()
        })
        .count()
}

#[cfg(test)]
mod tests;
