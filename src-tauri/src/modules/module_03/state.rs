//! State runtime Modul 03 untuk akses direktori penyimpanan biner raster dan facade operasi ortomosaik.
//!
//! Seluruh entitas Modul 03 (AOI, Anotasi, Layer, Foto, Spatial Result, Ortho Image, dan Import Job)
//! dikelola sepenuhnya pada database SQLite (`aerial.db`) via managed state Diesel ORM [`MapStore`].

use std::path::PathBuf;
use std::sync::OnceLock;

use crate::modules::module_03::db_io::MapStore;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ortho_source::types::{
    DeleteOrthoSummary, StoredImageMetadata, UpdateOrthoImagePayload,
};
use crate::modules::module_03::storage_utils::get_storage_root;

static GLOBAL_STATE: OnceLock<Module03State> = OnceLock::new();

/// Mengembalikan referensi global `Module03State` yang diinisialisasi sekali saat runtime.
pub fn get_global_state() -> &'static Module03State {
    GLOBAL_STATE.get_or_init(Module03State::default)
}

/// State runtime Modul 03 untuk path direktori raster dan facade operasi citra ortomosaik.
#[derive(Clone)]
pub struct Module03State {
    /// Direktori root runtime Modul 03 (`<app-data-dir>/map_storage`).
    pub storage_dir: PathBuf,
}

impl Default for Module03State {
    /// Menginisialisasi `Module03State` default menggunakan path root penyimpanan kanonikal.
    fn default() -> Self {
        Self::new(get_storage_root())
    }
}

impl Module03State {
    /// Membuat instance `Module03State` baru dengan direktori root penyimpanan `storage_dir`.
    fn new(storage_dir: PathBuf) -> Self {
        Self { storage_dir }
    }

    /// Mengambil daftar citra orthomosaic dari SQLite untuk proyek aktif.
    pub fn list_ortho_images(
        &self,
        store: &MapStore,
        project_id: Option<&str>,
    ) -> Result<Vec<StoredImageMetadata>, MapControllerError> {
        crate::modules::module_03::ortho_source::store::list_ortho_images(store, project_id)
    }

    /// Mengambil metadata satu citra orthomosaic berdasarkan ID.
    pub fn get_ortho_image(
        &self,
        store: &MapStore,
        id: &str,
    ) -> Result<StoredImageMetadata, MapControllerError> {
        crate::modules::module_03::ortho_source::store::get_ortho_image(store, id)
    }

    /// Memperbarui metadata citra orthomosaic (nama atau bounds).
    pub fn update_ortho_image(
        &self,
        store: &MapStore,
        payload: UpdateOrthoImagePayload,
    ) -> Result<StoredImageMetadata, MapControllerError> {
        crate::modules::module_03::ortho_source::store::update_ortho_image(store, payload)
    }

    /// Menghitung ringkasan dependensi sebelum penghapusan citra ortomosaik.
    pub fn get_ortho_cascade_summary(
        &self,
        store: &MapStore,
        id: &str,
    ) -> Result<DeleteOrthoSummary, MapControllerError> {
        crate::modules::module_03::ortho_source::store::get_ortho_cascade_summary(store, id)
    }

    /// Menghapus citra ortomosaik beserta aset turunannya.
    pub fn delete_ortho_image(
        &self,
        store: &MapStore,
        id: &str,
    ) -> Result<DeleteOrthoSummary, MapControllerError> {
        crate::modules::module_03::ortho_source::store::delete_ortho_image_single(store, id)
    }
}
