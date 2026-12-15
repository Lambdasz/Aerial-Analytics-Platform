//! Startup backfill of camera tags and GSD for rows imported before the
//! `image` table stored them.
//!
//! A row is pending while `gsd_source IS NULL`. Each pending row's library
//! copy is re-read once; afterwards `gsd_source` holds the estimate's source
//! or [`GSD_UNAVAILABLE`], so the row is never read again. A row whose copy is
//! missing stays pending and is retried on the next start.

use std::path::Path;

use super::gsd::{estimate_gsd, GsdInput, GSD_UNAVAILABLE};
use super::metadata_extractor::extract_metadata;
use super::orm::SessionStore;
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

/// Fills in GSD for every pending row via [`SessionStore`] (Diesel ORM) and
/// returns how many rows were updated. The database lock is held only for the
/// listing and for each single update, never while a file is read.
///
/// # Purity
///
/// Impure — reads image files and writes to the database.
pub fn backfill_gsd(store: &SessionStore) -> usize {
    let pending = match store.pending_gsd_rows() {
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
            store
                .apply_gsd_update(&id, &update)
                .map_err(|err| eprintln!("warning: GSD backfill failed for one image: {err}"))
                .ok()
        })
        .count()
}

#[cfg(test)]
mod tests;
