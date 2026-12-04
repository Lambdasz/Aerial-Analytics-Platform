//! Struct baris Diesel ORM dan konversi domain untuk tabel `aoi`.

use diesel::prelude::*;

use super::types::{AoiFeature, AoiGeometry, AoiProperties, Polygon};
use crate::modules::module_03::ipc_handler;
use crate::modules::module_03::orm_schema::aoi;

/// Representasi baris tabel `aoi` di SQLite untuk Diesel ORM.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = aoi)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct AoiRow {
    pub id: String,
    pub project_id: Option<String>,
    pub session_id: Option<String>,
    pub name: String,
    pub aoi_type: Option<String>,
    pub calculated_area_sq_m: f64,
    pub perimeter_m: f64,
    pub geometry: String,
    pub created_at: String,
    pub updated_at: String,
}

impl AoiRow {
    /// Mengonversi baris ORM `aoi` menjadi domain struct `AoiFeature`.
    pub fn into_feature(self) -> AoiFeature {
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
