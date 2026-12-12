//! Struct baris Diesel ORM dan konversi domain untuk tabel `photo` serta tabel baca-saja `image`.

use std::path::Path;

use diesel::prelude::*;

use super::drone_photo_struct::PhotoMetadata;
use crate::modules::module_03::orm_schema::{image, photo};

/// Representasi baris tabel `photo` milik Modul 03 di SQLite.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = photo)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct PhotoRow {
    pub id: String,
    pub session_id: Option<String>,
    pub image_id: Option<String>,
    pub schema_version: i32,
    pub file_name: String,
    pub latitude: f64,
    pub longitude: f64,
    pub altitude_agl: f64,
    pub heading_deg: f64,
    pub thumbnail_path: String,
    pub created_at: String,
}

impl PhotoRow {
    /// Mengonversi baris mandiri `photo` menjadi `PhotoMetadata`.
    pub fn into_metadata(self) -> PhotoMetadata {
        let file_path = (!self.thumbnail_path.is_empty()).then(|| self.thumbnail_path.clone());
        PhotoMetadata {
            id: self.id,
            session_id: self.session_id,
            image_id: self.image_id,
            schema_version: self.schema_version.max(0) as u32,
            file_name: self.file_name,
            latitude: self.latitude,
            longitude: self.longitude,
            altitude_agl: self.altitude_agl,
            heading_deg: self.heading_deg,
            thumbnail_path: self.thumbnail_path,
            file_path,
            file_size: None,
            width: None,
            height: None,
            gsd_m: None,
            footprint_bounds: None,
            created_at: self.created_at,
        }
        .with_footprint()
    }
}

/// Proyeksi kolom baca-saja dari tabel `image` Modul 01 untuk sumber foto drone peta.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = image)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Module1ImageRow {
    pub id: String,
    pub session_id: String,
    pub file_path: String,
    pub location_lat: Option<f64>,
    pub location_lon: Option<f64>,
    pub gps_altitude_m: Option<f64>,
    pub relative_altitude_m: Option<f64>,
    pub gsd_m: Option<f64>,
    pub heading_deg: Option<f64>,
    pub file_size: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub captured_at: Option<String>,
}

impl Module1ImageRow {
    /// Mengonversi baris `image` Modul 01 yang memiliki koordinat GPS menjadi `PhotoMetadata`.
    pub fn into_metadata(self) -> Option<PhotoMetadata> {
        let latitude = self.location_lat?;
        let longitude = self.location_lon?;
        let file_name = Path::new(&self.file_path)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&self.file_path)
            .to_string();

        Some(
            PhotoMetadata {
                id: self.id.clone(),
                session_id: Some(self.session_id),
                image_id: Some(self.id),
                schema_version: 1,
                file_name,
                latitude,
                longitude,
                // Height above take-off when the drone recorded it; GPS altitude
                // (above sea level) is only a fallback.
                altitude_agl: self
                    .relative_altitude_m
                    .or(self.gps_altitude_m)
                    .unwrap_or(0.0),
                heading_deg: self.heading_deg.unwrap_or(0.0),
                thumbnail_path: self.file_path.clone(),
                file_path: Some(self.file_path),
                file_size: self.file_size.and_then(|v| u64::try_from(v).ok()),
                width: self.width.and_then(|v| u32::try_from(v).ok()),
                height: self.height.and_then(|v| u32::try_from(v).ok()),
                gsd_m: self.gsd_m,
                footprint_bounds: None,
                created_at: self.captured_at.unwrap_or_default(),
            }
            .with_footprint(),
        )
    }
}
