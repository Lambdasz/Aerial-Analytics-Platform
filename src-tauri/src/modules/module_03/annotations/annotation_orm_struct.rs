//! Diesel ORM row struct and domain conversion for the `annotation` table.

use diesel::prelude::*;

use super::annotation_entity_struct::AnnotationFeature;
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::orm_schema::annotation;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

/// Diesel ORM representation of a row in the SQLite `annotation` table.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = annotation)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(super) struct AnnotationRow {
    pub(super) id: String,
    pub(super) project_id: Option<String>,
    pub(super) session_id: Option<String>,
    pub(super) schema_version: i32,
    pub(super) text: String,
    pub(super) geometry: String,
    pub(super) calculated_area_sq_m: Option<f64>,
    pub(super) calculated_length_m: Option<f64>,
    pub(super) created_at: String,
    pub(super) updated_at: String,
}

impl AnnotationRow {
    /// Converts an `annotation` ORM row into the `AnnotationFeature` domain struct.
    pub(super) fn into_feature(self) -> AnnotationFeature {
        let geometry: SpatialGeometry = ipc_handler::deserialize_json(&self.geometry)
            .unwrap_or_else(|_| SpatialGeometry::Point {
                coordinates: vec![0.0, 0.0],
            });

        AnnotationFeature {
            id: self.id,
            project_id: self.project_id,
            session_id: self.session_id,
            schema_version: self.schema_version.max(0) as u32,
            text: self.text,
            geometry,
            created_at: self.created_at,
            calculated_area_sq_m: self.calculated_area_sq_m,
            calculated_length_m: self.calculated_length_m,
        }
    }
}
