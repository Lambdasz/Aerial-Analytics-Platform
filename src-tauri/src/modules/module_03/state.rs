//! State runtime Modul 03 untuk akses direktori penyimpanan biner raster dan cache in-memory metadata citra.
//!
//! Seluruh entitas Modul 03 (AOI, Anotasi, Layer, Foto, Spatial Result, Ortho Image, dan Import Job)
//! kini dikelola sepenuhnya pada database SQLite (`aerial.db` via Diesel ORM), sehingga tidak ada lagi
//! penyimpanan persisten berbasis berkas JSON di disk.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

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

/// State runtime Modul 03 untuk path direktori raster dan cache in-memory metadata citra ortomosaik.
#[derive(Clone)]
pub struct Module03State {
    /// Direktori root runtime Modul 03 (`<app-data-dir>/map_storage`).
    pub storage_dir: PathBuf,
    /// Cache metadata citra ortomosaik yang diindeks berdasarkan ID citra.
    pub images: Arc<RwLock<HashMap<String, StoredImageMetadata>>>,
}

impl Default for Module03State {
    /// Menginisialisasi `Module03State` default menggunakan path root penyimpanan kanonikal.
    fn default() -> Self {
        Self::new(get_storage_root())
    }
}

impl Module03State {
    /// Membuat instance `Module03State` baru dan memuat daftar metadata citra ortomosaik.
    pub fn new(storage_dir: PathBuf) -> Self {
        let state = Self {
            storage_dir,
            images: Arc::new(RwLock::new(HashMap::new())),
        };
        state.refresh_from_disk();
        state
    }

    /// Memuat ulang cache metadata citra ortomosaik dari direktori `images/`.
    pub fn refresh_from_disk(&self) {
        if let Ok(imgs) = crate::modules::module_03::ortho_source::store::get_saved_images() {
            let mut map = self.images.write().unwrap();
            map.clear();
            for img in imgs {
                map.insert(img.id.clone(), img);
            }
        }
    }

    /// Mengambil seluruh daftar citra tersimpan dari cache in-memory.
    pub fn get_saved_images(&self) -> Vec<StoredImageMetadata> {
        let map = self.images.read().unwrap();
        let mut list: Vec<StoredImageMetadata> = map.values().cloned().collect();
        list.sort_by(|a, b| b.id.cmp(&a.id));
        list
    }

    /// Menghapus citra berdasarkan kategori dan nama berkas, lalu menyegarkan cache.
    pub fn delete_saved_image(
        &self,
        category: &str,
        filename: &str,
    ) -> Result<bool, MapControllerError> {
        let deleted =
            crate::modules::module_03::ortho_source::store::delete_saved_image(category, filename)?;
        self.refresh_from_disk();
        Ok(deleted)
    }

    /// Mengambil daftar seluruh citra ortomosaik setelah menyegarkan cache.
    pub fn list_ortho_images(&self) -> Result<Vec<StoredImageMetadata>, MapControllerError> {
        self.refresh_from_disk();
        crate::modules::module_03::ortho_source::store::list_ortho_images()
    }

    /// Mengambil metadata satu citra ortomosaik berdasarkan ID.
    pub fn get_ortho_image(&self, id: &str) -> Result<StoredImageMetadata, MapControllerError> {
        crate::modules::module_03::ortho_source::store::get_ortho_image(id)
    }

    /// Memperbarui metadata citra ortomosaik (nama atau bounds) dan menyegarkan cache.
    pub fn update_ortho_image(
        &self,
        payload: UpdateOrthoImagePayload,
    ) -> Result<StoredImageMetadata, MapControllerError> {
        let meta = crate::modules::module_03::ortho_source::store::update_ortho_image(payload)?;
        self.refresh_from_disk();
        Ok(meta)
    }

    /// Menghitung ringkasan dependensi sebelum penghapusan citra ortomosaik.
    pub fn get_ortho_cascade_summary(
        &self,
        id: &str,
    ) -> Result<DeleteOrthoSummary, MapControllerError> {
        crate::modules::module_03::ortho_source::store::get_ortho_cascade_summary(id)
    }

    /// Menghapus citra ortomosaik beserta aset turunannya, lalu menyegarkan cache.
    pub fn delete_ortho_image(&self, id: &str) -> Result<DeleteOrthoSummary, MapControllerError> {
        let summary =
            crate::modules::module_03::ortho_source::store::delete_ortho_image_single(id)?;
        self.refresh_from_disk();
        Ok(summary)
    }
}
