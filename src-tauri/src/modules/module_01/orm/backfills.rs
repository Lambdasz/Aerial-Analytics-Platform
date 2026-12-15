//! Diesel ORM queries for startup GSD and camera-heading backfills.

use diesel::prelude::*;

use super::models::ImageGsdChangeset;
use super::schema::image;
use super::SessionStore;
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::gsd_backfill::GsdUpdate;

impl SessionStore {
    /// Lists `(id, file_path)` of rows that have not been through GSD estimation yet.
    pub(crate) fn pending_gsd_rows(&self) -> Result<Vec<(String, String)>, SessionError> {
        self.with_db(|db| {
            image::table
                .filter(image::gsd_source.is_null())
                .select((image::id, image::file_path))
                .load(db)
                .map_err(SessionError::from)
        })
    }

    /// Writes one GSD backfill update when `gsd_source` is still `NULL`.
    pub(crate) fn apply_gsd_update(
        &self,
        image_id: &str,
        update: &GsdUpdate,
    ) -> Result<(), SessionError> {
        self.with_db(|db| {
            diesel::update(
                image::table
                    .filter(image::id.eq(image_id))
                    .filter(image::gsd_source.is_null()),
            )
            .set(ImageGsdChangeset {
                focal_length_mm: update.focal_length_mm,
                focal_length_35mm: update.focal_length_35mm.map(i64::from),
                relative_altitude_m: update.relative_altitude_m,
                gsd_m: update.gsd_m,
                gsd_source: update.gsd_source,
            })
            .execute(db)?;
            Ok(())
        })
    }

    /// Marks every unchecked row that already has a heading, then lists
    /// `(id, file_path)` of rows still needing heading extraction.
    pub(crate) fn pending_heading_rows(&self) -> Result<Vec<(String, String)>, SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                diesel::update(
                    image::table
                        .filter(image::heading_checked.is_null())
                        .filter(image::heading_deg.is_not_null()),
                )
                .set(image::heading_checked.eq(Some(1_i64)))
                .execute(db)?;
                image::table
                    .filter(image::heading_checked.is_null())
                    .filter(image::heading_deg.is_null())
                    .select((image::id, image::file_path))
                    .load(db)
                    .map_err(SessionError::from)
            })
        })
    }

    /// Writes one row's heading (preserving any existing value) and marks it checked.
    pub(crate) fn apply_heading_update(
        &self,
        image_id: &str,
        heading_deg: Option<f64>,
    ) -> Result<(), SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let existing: Option<Option<f64>> = image::table
                    .filter(image::id.eq(image_id))
                    .filter(image::heading_checked.is_null())
                    .select(image::heading_deg)
                    .first(db)
                    .optional()?;
                if let Some(current_heading) = existing {
                    let next_heading = current_heading.or(heading_deg);
                    diesel::update(
                        image::table
                            .filter(image::id.eq(image_id))
                            .filter(image::heading_checked.is_null()),
                    )
                    .set((
                        image::heading_deg.eq(next_heading),
                        image::heading_checked.eq(Some(1_i64)),
                    ))
                    .execute(db)?;
                }
                Ok(())
            })
        })
    }
}
