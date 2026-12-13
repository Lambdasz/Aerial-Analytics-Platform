//! Diesel ORM row struct and domain conversion for the `aoi` table.

use diesel::prelude::*;

use super::aoi_entity_struct::{AoiFeature, AoiGeometry, AoiProperties, Polygon};
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::orm_schema::aoi;

/// Diesel ORM representation of a row in the SQLite `aoi` table.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = aoi)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub(super) struct AoiRow {
    pub(super) id: String,
    pub(super) project_id: Option<String>,
    pub(super) session_id: Option<String>,
    pub(super) name: String,
    pub(super) aoi_type: Option<String>,
    pub(super) calculated_area_sq_m: f64,
    pub(super) perimeter_m: f64,
    pub(super) geometry: String,
    pub(super) created_at: String,
    pub(super) updated_at: String,
}

impl AoiRow {
    /// Converts an `aoi` ORM row into the `AoiFeature` domain struct.
    pub(super) fn into_feature(self) -> AoiFeature {
        let coordinates: Polygon =
            ipc_handler::deserialize_json(&self.geometry).unwrap_or_else(|_| vec![]);

        AoiFeature {
            r#type: "Feature".to_string(),
            properties: AoiProperties {
                aoi_id: self.id,
                project_id: self.project_id,
                session_id: self.session_id,
                name: self.name,
                aoi_type: self.aoi_type,
                calculated_area_sq_m: self.calculated_area_sq_m,
                perimeter_m: self.perimeter_m,
                created_at: self.created_at,
            },
            geometry: AoiGeometry {
                r#type: "Polygon".to_string(),
                coordinates,
            },
        }
    }
}
