//! Diesel ORM row structs and pure transformation functions
//! for the SQLite `ortho_image` and `import_job` tables.
//!
//! All functions in this file are pure (zero disk or database I/O),
//! making them easy to test deterministically following functional programming principles.

use diesel::prelude::*;

use super::super::imaging::pipeline_validation_logic::validate_wgs84_bounds;
use super::super::ortho_metadata_struct::{
    ImageCategory, JobRecord, StoredImageMetadata, TechnicalMetadata, UpdateOrthoImagePayload,
};
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::orm_schema::{import_job, ortho_image};

/// Row representation of the SQLite `ortho_image` table for Diesel ORM.
#[derive(Debug, Clone, Queryable, Selectable, Insertable, PartialEq)]
#[diesel(table_name = ortho_image)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct OrthoImageRow {
    /// Image id.
    pub id: String,
    /// Owning project id.
    pub project_id: Option<String>,
    /// Owning flight session id.
    pub session_id: Option<String>,
    /// Version of the stored record layout.
    pub schema_version: i32,
    /// File name.
    pub filename: String,
    /// Category of the image.
    pub category: String,
    /// File extension.
    pub extension: String,
    /// Path of the file.
    pub file_path: String,
    /// Path of the generated thumbnail.
    pub thumbnail_url: Option<String>,
    /// Size in bytes.
    pub size_bytes: i64,
    /// Size of the display copy in bytes.
    pub display_size_bytes: Option<i64>,
    /// Width in pixels.
    pub width: Option<i64>,
    /// Height in pixels.
    pub height: Option<i64>,
    /// Width of the display copy in pixels.
    pub display_width: Option<i64>,
    /// Height of the display copy in pixels.
    pub display_height: Option<i64>,
    /// Southern bound in degrees latitude.
    pub bounds_south: Option<f64>,
    /// Western bound in degrees longitude.
    pub bounds_west: Option<f64>,
    /// Northern bound in degrees latitude.
    pub bounds_north: Option<f64>,
    /// Eastern bound in degrees longitude.
    pub bounds_east: Option<f64>,
    /// Width divided by height.
    pub aspect_ratio: Option<f64>,
    /// Import warnings, as JSON.
    pub warnings: Option<String>,
    /// Technical metadata read from the file (JSON).
    pub technical_metadata: Option<String>,
    /// Import time (RFC 3339 text).
    pub imported_at: String,
    /// Last update time (RFC 3339 text).
    pub updated_at: Option<String>,
}

/// Row representation of the SQLite `import_job` table for Diesel ORM.
#[derive(Debug, Clone, Queryable, Selectable, Insertable, PartialEq)]
#[diesel(table_name = import_job)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct ImportJobRow {
    /// Primary key of the import job.
    pub job_id: String,
    /// Job status.
    pub status: String,
    /// Current stage of the import.
    pub stage: String,
    /// Progress from 0 to 100.
    pub progress_percent: f64,
    /// Readable progress message.
    pub message: String,
    /// Error message, if the job failed.
    pub error: Option<String>,
    /// Id of the imported image once the job has finished.
    pub result_image_id: Option<String>,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
    /// Last update time (RFC 3339 text).
    pub updated_at: String,
}

/// Pure function: maps `ImageCategory` to its canonical SQLite text representation.
fn category_to_str(category: &ImageCategory) -> &'static str {
    match category {
        ImageCategory::Ortho => "ortho",
        ImageCategory::Raster => "raster",
        ImageCategory::Tiff => "tiff",
    }
}

/// Pure function: maps SQLite category text to `ImageCategory`.
fn category_from_str(value: &str) -> ImageCategory {
    match value {
        "raster" => ImageCategory::Raster,
        "tiff" => ImageCategory::Tiff,
        _ => ImageCategory::Ortho,
    }
}

/// Pure function: assembles an optional `[width, height]` dimension pair from SQLite columns.
fn unpack_dimensions(w: Option<i64>, h: Option<i64>) -> Option<[u32; 2]> {
    match (w, h) {
        (Some(width), Some(height)) if width >= 0 && height >= 0 => {
            Some([width as u32, height as u32])
        }
        _ => None,
    }
}

/// Pure function: assembles a WGS84 bounding box `[[south, west], [north, east]]` from 4 scalar columns.
fn unpack_bounds(
    south: Option<f64>,
    west: Option<f64>,
    north: Option<f64>,
    east: Option<f64>,
) -> Option<[[f64; 2]; 2]> {
    match (south, west, north, east) {
        (Some(s), Some(w), Some(n), Some(e)) => Some([[s, w], [n, e]]),
        _ => None,
    }
}

impl OrthoImageRow {
    /// Pure function: converts `StoredImageMetadata` (and optional `TechnicalMetadata`)
    /// into an `OrthoImageRow` ready to be stored in SQLite.
    pub fn from_metadata(
        meta: &StoredImageMetadata,
        technical_meta: Option<&TechnicalMetadata>,
        project_id: Option<String>,
        session_id: Option<String>,
        fallback_timestamp: &str,
    ) -> Result<Self, MapControllerError> {
        let warnings_json = meta
            .warnings
            .as_ref()
            .map(serde_json::to_string)
            .transpose()?;

        let technical_json = technical_meta.map(serde_json::to_string).transpose()?;

        let (bounds_south, bounds_west, bounds_north, bounds_east) = meta
            .bounds
            .map(|[[s, w], [n, e]]| (Some(s), Some(w), Some(n), Some(e)))
            .unwrap_or((None, None, None, None));

        let (width, height) = meta
            .dimensions
            .map(|[w, h]| (Some(w as i64), Some(h as i64)))
            .unwrap_or((None, None));

        let (display_width, display_height) = meta
            .display_dimensions
            .map(|[w, h]| (Some(w as i64), Some(h as i64)))
            .unwrap_or((None, None));

        Ok(Self {
            id: meta.id.clone(),
            project_id,
            session_id,
            schema_version: meta.schema_version as i32,
            filename: meta.filename.clone(),
            category: category_to_str(&meta.category).to_string(),
            extension: meta.extension.clone(),
            file_path: meta.file_path.clone(),
            thumbnail_url: meta.thumbnail_url.clone(),
            size_bytes: meta.size_bytes.min(i64::MAX as u64) as i64,
            display_size_bytes: meta
                .display_size_bytes
                .map(|sz| sz.min(i64::MAX as u64) as i64),
            width,
            height,
            display_width,
            display_height,
            bounds_south,
            bounds_west,
            bounds_north,
            bounds_east,
            aspect_ratio: meta.aspect_ratio,
            warnings: warnings_json,
            technical_metadata: technical_json,
            imported_at: meta
                .imported_at
                .clone()
                .unwrap_or_else(|| fallback_timestamp.to_string()),
            updated_at: meta.updated_at.clone(),
        })
    }

    /// Pure function: converts a SQLite `OrthoImageRow` into a `StoredImageMetadata` DTO.
    pub fn into_metadata(
        self,
        is_corrupted: bool,
        fallback_display_size: Option<u64>,
    ) -> StoredImageMetadata {
        let warnings = self
            .warnings
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Vec<String>>(raw).ok());

        let display_size_bytes = self
            .display_size_bytes
            .and_then(|v| u64::try_from(v).ok())
            .or(fallback_display_size);

        StoredImageMetadata {
            schema_version: self.schema_version.max(1) as u32,
            id: self.id,
            project_id: self.project_id,
            filename: self.filename,
            category: category_from_str(&self.category),
            extension: self.extension,
            file_path: self.file_path,
            size_bytes: u64::try_from(self.size_bytes).unwrap_or(0),
            dimensions: unpack_dimensions(self.width, self.height),
            thumbnail_url: self.thumbnail_url,
            bounds: unpack_bounds(
                self.bounds_south,
                self.bounds_west,
                self.bounds_north,
                self.bounds_east,
            ),
            aspect_ratio: self.aspect_ratio,
            display_size_bytes,
            display_dimensions: unpack_dimensions(self.display_width, self.display_height),
            warnings,
            imported_at: Some(self.imported_at),
            updated_at: self.updated_at,
            is_corrupted: Some(is_corrupted),
        }
    }
}

impl ImportJobRow {
    /// Pure function: converts a `JobRecord` into an `ImportJobRow` ready for persistence.
    pub fn from_record(record: &JobRecord) -> Self {
        Self {
            job_id: record.job_id.clone(),
            status: record.status.clone(),
            stage: record.stage.clone(),
            progress_percent: record.progress_percent,
            message: record.message.clone(),
            error: record.error.clone(),
            result_image_id: record.result_image_id.clone(),
            created_at: record.created_at.clone(),
            updated_at: record.updated_at.clone(),
        }
    }

    /// Pure function: converts a SQLite `ImportJobRow` into a `JobRecord` DTO.
    pub fn into_record(self) -> JobRecord {
        JobRecord {
            job_id: self.job_id,
            status: self.status,
            stage: self.stage,
            progress_percent: self.progress_percent,
            message: self.message,
            created_at: self.created_at,
            updated_at: self.updated_at,
            error: self.error,
            result_image_id: self.result_image_id,
        }
    }
}

/// Pure function: immutably applies name and/or WGS84 coordinate updates
/// to a clone of `StoredImageMetadata` without modifying immutable fields (`id`, `imported_at`, `schema_version`).
pub fn apply_ortho_image_update(
    current: &StoredImageMetadata,
    payload: &UpdateOrthoImagePayload,
    now_rfc3339: &str,
) -> Result<StoredImageMetadata, MapControllerError> {
    let next_filename = match payload.filename.as_deref() {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(MapControllerError::InvalidGeometry(
                    "Image name must not be empty".to_string(),
                ));
            }
            trimmed.to_string()
        }
        None => current.filename.clone(),
    };

    let has_bounds_update = payload.west.is_some()
        || payload.south.is_some()
        || payload.east.is_some()
        || payload.north.is_some();

    let next_bounds = if has_bounds_update {
        let base = current.bounds.unwrap_or([[0.0, 0.0], [0.0, 0.0]]);
        let west = payload.west.unwrap_or(base[0][1]);
        let south = payload.south.unwrap_or(base[0][0]);
        let east = payload.east.unwrap_or(base[1][1]);
        let north = payload.north.unwrap_or(base[1][0]);

        let validated = validate_wgs84_bounds(west, south, east, north)?;
        Some(validated)
    } else {
        current.bounds
    };

    Ok(StoredImageMetadata {
        filename: next_filename,
        bounds: next_bounds,
        updated_at: Some(now_rfc3339.to_string()),
        is_corrupted: Some(false),
        ..current.clone()
    })
}
