//! Read-only Diesel ORM row structs and domain conversions for Module 01's `image` and `session` tables.

use std::path::Path;

use diesel::prelude::*;

use super::drone_photo_struct::PhotoMetadata;
use super::photo_query_logic::{RawImageCountRecord, RawSessionRecord};
use crate::modules::module_03::orm_schema::{image, session};

/// Read-only column projection of Module 01's `image` table for the map's drone photo source.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = image)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Module1ImageRow {
    /// Image id.
    pub id: String,
    /// Owning flight session id.
    pub session_id: String,
    /// Path of the file.
    pub file_path: String,
    /// Latitude in decimal degrees (WGS84).
    pub location_lat: Option<f64>,
    /// Longitude in decimal degrees (WGS84).
    pub location_lon: Option<f64>,
    /// GPS altitude above sea level, in metres.
    pub gps_altitude_m: Option<f64>,
    /// Height above the take-off point, in metres.
    pub relative_altitude_m: Option<f64>,
    /// Ground sample distance in metres per pixel.
    pub gsd_m: Option<f64>,
    /// How the ground sample distance was obtained.
    pub gsd_source: Option<String>,
    /// Camera heading in degrees clockwise from north.
    pub heading_deg: Option<f64>,
    /// File size in bytes.
    pub file_size: Option<i64>,
    /// Width in pixels.
    pub width: Option<i64>,
    /// Height in pixels.
    pub height: Option<i64>,
    /// Capture time read from EXIF.
    pub captured_at: Option<String>,
}

impl Module1ImageRow {
    /// Converts a Module 01 `image` row with GPS coordinates into `PhotoMetadata`.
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
                gsd_source: self.gsd_source,
                footprint_bounds: None,
                created_at: self.captured_at.unwrap_or_default(),
            }
            .with_footprint(),
        )
    }
}

/// Read-only column projection of Module 01's `session` table for Session Selector summaries.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = session)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Module1SessionRow {
    /// Session id.
    pub id: String,
    /// Owning project id.
    pub project_id: String,
    /// Session name.
    pub name: String,
    /// Session status.
    pub status: String,
    /// Capture date of the earliest photograph in the session.
    pub date_start: Option<String>,
    /// Capture date of the latest photograph in the session.
    pub date_end: Option<String>,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
}

impl Module1SessionRow {
    /// Converts a Diesel session row into `RawSessionRecord` for pure aggregation.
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

/// Lightweight column projection of Module 01's `image` table for counting photos per session.
#[derive(Debug, Clone, Queryable, Selectable)]
#[diesel(table_name = image)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct Module1ImageCountRow {
    /// Owning flight session id.
    pub session_id: String,
    /// Latitude in decimal degrees (WGS84).
    pub location_lat: Option<f64>,
    /// Longitude in decimal degrees (WGS84).
    pub location_lon: Option<f64>,
    /// 1 when a plugin may analyse the image (a JPEG, or a DNG with a JPEG sibling).
    pub analysis_ready: Option<i32>,
}

impl Module1ImageCountRow {
    /// Converts a lightweight Diesel projection into `RawImageCountRecord` for pure aggregation.
    pub fn into_raw(self) -> RawImageCountRecord {
        RawImageCountRecord {
            session_id: self.session_id,
            has_gps: self.location_lat.is_some() && self.location_lon.is_some(),
            analysis_ready: self.analysis_ready.is_none_or(|flag| flag == 1),
        }
    }
}
