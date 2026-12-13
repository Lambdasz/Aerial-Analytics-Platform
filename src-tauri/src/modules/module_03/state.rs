//! Module 03 runtime state for binary raster storage directory access and orthomosaic operations facade.
//!
//! All Module 03 entities (AOI, Annotation, Layer, Photo, Spatial Result, Ortho Image, and Import Job)
//! are fully managed in the SQLite database (`aerial.db`) via the Diesel ORM managed state [`MapStore`].

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ortho_source::types::{
    DeleteOrthoSummary, StoredImageMetadata, UpdateOrthoImagePayload,
};
use crate::modules::module_03::storage_utils::get_storage_root;

static GLOBAL_STATE: OnceLock<Module03State> = OnceLock::new();

/// Returns the global `Module03State` reference initialized once at runtime.
pub fn get_global_state() -> &'static Module03State {
    GLOBAL_STATE.get_or_init(Module03State::default)
}

/// Module 03 runtime state holding the raster directory path and orthomosaic image operations facade.
#[derive(Clone)]
pub struct Module03State {
    /// Module 03 runtime root directory (`<app-data-dir>/map_storage`).
    pub storage_dir: PathBuf,
}

impl Default for Module03State {
    /// Initializes the default `Module03State` using the canonical storage root path.
    fn default() -> Self {
        Self::new(get_storage_root())
    }
}

impl Module03State {
    /// Creates a new `Module03State` instance with the given `storage_dir` root directory.
    fn new(storage_dir: PathBuf) -> Self {
        Self { storage_dir }
    }

    /// Lists orthomosaic images from SQLite for the active project.
    pub fn list_ortho_images(
        &self,
        store: &MapStore,
        project_id: Option<&str>,
    ) -> Result<Vec<StoredImageMetadata>, MapControllerError> {
        crate::modules::module_03::ortho_source::store::list_ortho_images(store, project_id)
    }

    /// Fetches metadata for a single orthomosaic image by ID.
    pub fn get_ortho_image(
        &self,
        store: &MapStore,
        id: &str,
    ) -> Result<StoredImageMetadata, MapControllerError> {
        crate::modules::module_03::ortho_source::store::get_ortho_image(store, id)
    }

    /// Updates orthomosaic image metadata (name or bounds).
    pub fn update_ortho_image(
        &self,
        store: &MapStore,
        payload: UpdateOrthoImagePayload,
    ) -> Result<StoredImageMetadata, MapControllerError> {
        crate::modules::module_03::ortho_source::store::update_ortho_image(store, payload)
    }

    /// Computes a dependency summary prior to deleting an orthomosaic image.
    pub fn get_ortho_cascade_summary(
        &self,
        store: &MapStore,
        id: &str,
    ) -> Result<DeleteOrthoSummary, MapControllerError> {
        crate::modules::module_03::ortho_source::store::get_ortho_cascade_summary(store, id)
    }

    /// Deletes an orthomosaic image along with its derived assets.
    pub fn delete_ortho_image(
        &self,
        store: &MapStore,
        id: &str,
    ) -> Result<DeleteOrthoSummary, MapControllerError> {
        crate::modules::module_03::ortho_source::store::delete_ortho_image_single(store, id)
    }
}
