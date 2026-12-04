//! Berkas ini berisi definisi struct entitas catatan anotasi inspeksi lapangan pada peta.
//!
//! Komponen dan tipe data yang didefinisikan dalam berkas ini:
//! - `AnnotationFeature`: Struct fitur anotasi GeoJSON (ID, schema version, teks temuan, geometri spasial).

use crate::modules::module_03::types::geometry_type::SpatialGeometry;
use serde::{Deserialize, Serialize};

/// Returns the default schema version (1) for serialized annotations.
fn default_schema_version() -> u32 {
    1
}

/// Representasi anotasi inspeksi pada peta.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AnnotationFeature {
    #[serde(alias = "annotation_id")]
    pub id: String,
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub text: String,
    pub geometry: SpatialGeometry,
    pub created_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_id: Option<String>,
    /// Luas geodesik hasil perhitungan otoritatif backend (m²), terisi untuk geometri Polygon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculated_area_sq_m: Option<f64>,
    /// Panjang atau keliling geodesik hasil perhitungan backend (m), terisi untuk LineString/Polygon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calculated_length_m: Option<f64>,
}

impl AnnotationFeature {
    /// Kompatibilitas field annotation_id untuk kode lama.
    pub fn annotation_id(&self) -> &str {
        &self.id
    }
}
