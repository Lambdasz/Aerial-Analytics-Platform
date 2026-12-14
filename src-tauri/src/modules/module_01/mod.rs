//! Flight sessions, image import, metadata extraction, and background sharpness scoring.
//!
//! [`image_importer`] plans imports from supplied metadata. [`import_io`]
//! copies files and records the results through [`flight_session`].

use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

pub mod blur_detection;
pub mod blur_queue;
pub mod blur_task;
pub mod camera_heading;
mod db_rows;
pub mod dng_preview;
pub mod drone_checks;
pub mod drone_contribution;
pub mod drone_profile_io;
pub mod drone_profile_store;
pub mod drone_prompt;
pub mod drone_recipe;
pub mod error;
pub mod exposure_detection;
pub mod flight_session;
pub mod footprint;
pub mod gsd;
pub mod gsd_backfill;
pub mod heading_backfill;
pub mod image_importer;
pub mod import_io;
pub mod jpeg_integrity;
pub mod metadata_extractor;
pub(crate) mod orm;
#[cfg(test)]
pub(crate) mod test_support;
pub mod thumbnail;

pub use error::{MetadataError, SessionError};
pub use flight_session::{
    assign_image_to_session, delete_image_row, delete_project, delete_session, get_image,
    get_images_by_session, get_project, get_session, image_from_metadata, init_schema,
    insert_image, known_hashes_for_project, migrate_image_schema, move_image_row,
    recalculate_session_date_range, reclassify_session_blur,
};
pub use orm::SessionStore;

fn lock_db(db: &Mutex<Connection>) -> Result<MutexGuard<'_, Connection>, SessionError> {
    db.lock()
        .map_err(|err| SessionError::LockPoisoned(err.to_string()))
}
