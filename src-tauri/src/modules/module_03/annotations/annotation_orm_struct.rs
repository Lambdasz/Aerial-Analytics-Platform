//! Struct baris Diesel ORM dan konversi domain untuk tabel `annotation`.

use diesel::prelude::*;

use super::annotation_entity_struct::AnnotationFeature;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::orm_schema::annotation;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

/// Representasi baris tabel `annotation` di SQLite untuk Diesel ORM.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = annotation)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct AnnotationRow {
    pub id: String,
    pub project_id: Option<String>,
    pub session_id: Option<String>,
    pub image_id: Option<String>,
    pub schema_version: i32,
    pub text: String,
    pub geometry: String,
    pub calculated_area_sq_m: Option<f64>,
    pub calculated_length_m: Option<f64>,
    pub created_at: String,
    pub updated_at: String,
}

impl AnnotationRow {
    /// Mengonversi baris ORM `annotation` menjadi domain struct `AnnotationFeature`.
    pub fn into_feature(self) -> AnnotationFeature {
        let geometry: SpatialGeometry = ipc_handler::deserialize_json(&self.geometry)
            .unwrap_or_else(|_| SpatialGeometry::Point {
                coordinates: vec![0.0, 0.0],
            });

        AnnotationFeature {
            id: self.id,
            schema_version: self.schema_version.max(0) as u32,
            text: self.text,
            geometry,
            created_at: self.created_at,
            image_id: self.image_id,
            calculated_area_sq_m: self.calculated_area_sq_m,
            calculated_length_m: self.calculated_length_m,
        }
    }
}
