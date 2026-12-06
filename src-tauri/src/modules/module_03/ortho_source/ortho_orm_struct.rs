//! Struktur baris Diesel ORM dan fungsi transformasi murni (pure functions)
//! untuk tabel SQLite `ortho_image` dan `import_job`.
//!
//! Seluruh fungsi di berkas ini bersifat murni (tanpa I/O disk maupun database)
//! sehingga mudah diuji secara deterministik sesuai prinsip functional programming.

use diesel::prelude::*;

use super::ortho_metadata_struct::{
    ImageCategory, JobRecord, StoredImageMetadata, TechnicalMetadata, UpdateOrthoImagePayload,
};
use super::pipeline::pipeline_validation_logic::validate_wgs84_bounds;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::orm_schema::{import_job, ortho_image};

/// Representasi baris tabel SQLite `ortho_image` untuk Diesel ORM.
#[derive(Debug, Clone, Queryable, Selectable, Insertable, PartialEq)]
#[diesel(table_name = ortho_image)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct OrthoImageRow {
    pub id: String,
    pub project_id: Option<String>,
    pub session_id: Option<String>,
    pub schema_version: i32,
    pub filename: String,
    pub category: String,
    pub extension: String,
    pub file_path: String,
    pub thumbnail_url: Option<String>,
    pub size_bytes: i64,
    pub display_size_bytes: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub display_width: Option<i64>,
    pub display_height: Option<i64>,
    pub bounds_south: Option<f64>,
    pub bounds_west: Option<f64>,
    pub bounds_north: Option<f64>,
    pub bounds_east: Option<f64>,
    pub aspect_ratio: Option<f64>,
    pub warnings: Option<String>,
    pub technical_metadata: Option<String>,
    pub imported_at: String,
    pub updated_at: Option<String>,
}

/// Representasi baris tabel SQLite `import_job` untuk Diesel ORM.
#[derive(Debug, Clone, Queryable, Selectable, Insertable, PartialEq)]
#[diesel(table_name = import_job)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct ImportJobRow {
    pub job_id: String,
    pub status: String,
    pub stage: String,
    pub progress_percent: f64,
    pub message: String,
    pub error: Option<String>,
    pub result_image_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Fungsi murni: memetakan `ImageCategory` ke representasi teks kanonikal SQLite.
pub fn category_to_str(category: &ImageCategory) -> &'static str {
    match category {
        ImageCategory::Ortho => "ortho",
        ImageCategory::Raster => "raster",
        ImageCategory::Tiff => "tiff",
    }
}

/// Fungsi murni: memetakan teks kategori SQLite ke `ImageCategory`.
pub fn category_from_str(value: &str) -> ImageCategory {
    match value {
        "raster" => ImageCategory::Raster,
        "tiff" => ImageCategory::Tiff,
        _ => ImageCategory::Ortho,
    }
}

/// Fungsi murni: merakit pasangan dimensi opsional `[width, height]` dari kolom SQLite.
fn unpack_dimensions(w: Option<i64>, h: Option<i64>) -> Option<[u32; 2]> {
    match (w, h) {
        (Some(width), Some(height)) if width >= 0 && height >= 0 => {
            Some([width as u32, height as u32])
        }
        _ => None,
    }
}

/// Fungsi murni: merakit bounding box WGS84 `[[south, west], [north, east]]` dari 4 kolom skalar.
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
    /// Fungsi murni: mengonversi `StoredImageMetadata` (dan opsional `TechnicalMetadata`)
    /// menjadi baris `OrthoImageRow` siap simpan ke SQLite.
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

    /// Fungsi murni: mengonversi baris SQLite `OrthoImageRow` menjadi DTO `StoredImageMetadata`.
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
    /// Fungsi murni: mengonversi `JobRecord` menjadi baris `ImportJobRow` siap simpan.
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

    /// Fungsi murni: mengonversi baris SQLite `ImportJobRow` menjadi DTO `JobRecord`.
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

/// Fungsi murni: menerapkan pembaruan nama dan/atau koordinat WGS84 secara immutable
/// pada salinan `StoredImageMetadata` tanpa mengubah field immutable (`id`, `imported_at`, `schema_version`).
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
                    "Nama citra tidak boleh kosong".to_string(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_meta() -> StoredImageMetadata {
        StoredImageMetadata {
            schema_version: 1,
            id: "ortho_1000".to_string(),
            filename: "Kebun Sawit.tif".to_string(),
            category: ImageCategory::Ortho,
            extension: "png".to_string(),
            file_path: "/map_storage/images/ortho_1000/display.png".to_string(),
            size_bytes: 2048,
            dimensions: Some([4000, 3000]),
            thumbnail_url: Some("/map_storage/images/ortho_1000/display.png".to_string()),
            bounds: Some([[-1.25, 116.80], [-1.20, 116.85]]),
            aspect_ratio: Some(4000.0 / 3000.0),
            display_size_bytes: Some(1024),
            display_dimensions: Some([2000, 1500]),
            warnings: Some(vec!["Peringatan uji".to_string()]),
            imported_at: Some("2026-12-06T00:00:00Z".to_string()),
            updated_at: None,
            is_corrupted: Some(false),
        }
    }

    #[test]
    fn test_ortho_image_row_roundtrip_is_lossless() {
        let meta = sample_meta();
        let row = OrthoImageRow::from_metadata(&meta, None, None, None, "2026-12-06T00:00:00Z")
            .expect("from_metadata");
        let restored = row.into_metadata(false, None);
        assert_eq!(restored, meta);
    }

    #[test]
    fn test_apply_ortho_image_update_preserves_immutable_fields() {
        let current = sample_meta();
        let payload = UpdateOrthoImagePayload {
            id: current.id.clone(),
            filename: Some("  Kebun Baru  ".to_string()),
            west: Some(116.81),
            south: None,
            east: None,
            north: None,
        };

        let updated = apply_ortho_image_update(&current, &payload, "2026-12-06T12:00:00Z")
            .expect("valid update");

        assert_eq!(updated.id, current.id);
        assert_eq!(updated.imported_at, current.imported_at);
        assert_eq!(updated.schema_version, current.schema_version);
        assert_eq!(updated.filename, "Kebun Baru");
        assert_eq!(updated.bounds, Some([[-1.25, 116.81], [-1.20, 116.85]]));
        assert_eq!(updated.updated_at.as_deref(), Some("2026-12-06T12:00:00Z"));
    }

    #[test]
    fn test_apply_ortho_image_update_rejects_empty_filename() {
        let current = sample_meta();
        let payload = UpdateOrthoImagePayload {
            id: current.id.clone(),
            filename: Some("   ".to_string()),
            west: None,
            south: None,
            east: None,
            north: None,
        };
        assert!(apply_ortho_image_update(&current, &payload, "2026-12-06T12:00:00Z").is_err());
    }

    #[test]
    fn test_import_job_row_roundtrip() {
        let record = JobRecord {
            job_id: "job_42".to_string(),
            status: "completed".to_string(),
            stage: "selesai".to_string(),
            progress_percent: 100.0,
            message: "Selesai".to_string(),
            created_at: "2026-12-06T00:00:00Z".to_string(),
            updated_at: "2026-12-06T00:01:00Z".to_string(),
            error: None,
            result_image_id: Some("ortho_1000".to_string()),
        };

        let restored = ImportJobRow::from_record(&record).into_record();
        assert_eq!(restored, record);
    }
}
