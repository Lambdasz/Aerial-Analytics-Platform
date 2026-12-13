//! Berkas ini berisi definisi struct dan tipe data untuk status layer peta.
//!
//! Komponen dan tipe data yang didefinisikan dalam berkas ini:
//! - `LayerState`: Struct representasi status satu layer peta (visibilitas, transparansi opacity, z-index, kategori, serta scope proyek/sesi opsional).

use serde::{Deserialize, Serialize};

/// State/status sebuah layer pada peta Leaflet.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LayerState {
    pub layer_id: String,
    pub layer_name: String,
    pub category: String,
    pub is_visible: bool,
    pub opacity: f64,
    pub z_index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}
