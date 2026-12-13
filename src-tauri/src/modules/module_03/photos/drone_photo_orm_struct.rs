//! Struct baris Diesel ORM dan konversi domain baca-saja untuk tabel `image` dan `session` Modul 01.

use std::path::Path;

use diesel::prelude::*;

use super::drone_photo_struct::PhotoMetadata;
use super::photo_query_logic::{RawImageCountRecord, RawSessionRecord};
use crate::modules::module_03::orm_schema::{image, session};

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

/// Proyeksi kolom baca-saja dari tabel `session` Modul 01 untuk ringkasan Session Selector.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = session)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Module1SessionRow {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub status: String,
    pub date_start: Option<String>,
    pub date_end: Option<String>,
    pub created_at: String,
}

impl Module1SessionRow {
    /// Mengonversi baris sesi Diesel menjadi `RawSessionRecord` untuk agregasi murni.
    pub fn into_raw(self) -> RawSessionRecord {
        RawSessionRecord {
            id: self.id,
            project_id: self.project_id,
            name: self.name,
            status: self.status,
            date_start: self.date_start,
            date_end: self.date_end,
            created_at: self.created_at,
        }
    }
}

/// Proyeksi ringan kolom tabel `image` Modul 01 untuk menghitung jumlah foto per sesi.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = image)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Module1ImageCountRow {
    pub session_id: String,
    pub location_lat: Option<f64>,
    pub location_lon: Option<f64>,
    pub analysis_ready: Option<i32>,
}

impl Module1ImageCountRow {
    /// Mengonversi proyeksi ringan Diesel menjadi `RawImageCountRecord` untuk agregasi murni.
    pub fn into_raw(self) -> RawImageCountRecord {
        RawImageCountRecord {
            session_id: self.session_id,
            has_gps: self.location_lat.is_some() && self.location_lon.is_some(),
            analysis_ready: self.analysis_ready.is_none_or(|flag| flag == 1),
        }
    }
}
