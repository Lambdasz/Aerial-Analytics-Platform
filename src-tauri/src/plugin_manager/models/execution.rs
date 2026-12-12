use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

// ---------------------------------------------------------------------------
// Execution Payload & Result (Conforms to schemas/execution_payload.schema.yaml
// and schemas/execution_result.schema.yaml)
// ---------------------------------------------------------------------------

/// Target image descriptor within an `ExecutionPayload`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecutionTarget {
    /// Matches `inputs` granularity in `plugin.yaml`: `"single_image"`, `"batch"`, etc.
    pub granularity: String,
    /// Absolute filesystem path to the source image.
    pub image_path: String,
    /// MIME type of the image.
    pub mime_type: String,
    /// Optional decoded metadata (resolution, GPS, altitude, timestamp).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
}

/// Internal payload written to disk and passed to the plugin via `--input`.
///
/// Matches the `execution_payload.schema.yaml` canonical schema.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ExecutionPayload {
    pub execution_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Absolute path to the sandboxed output directory.
    pub output_dir: String,
    pub target: ExecutionTarget,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aoi: Option<serde_json::Value>,
    pub parameters: HashMap<String, serde_json::Value>,
}

/// A single verified artifact produced by the plugin.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct VerifiedArtifactDto {
    /// Absolute path to the file on physical disk (already verified to exist).
    pub file_path: String,
    /// MIME type: `"image/png"`, `"application/geo+json"`, `"image/tiff"`, `"text/csv"`.
    pub format: String,
    /// Georeferenced bounding box `[min_lon, min_lat, max_lon, max_lat]` for GIS projection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Vec<f64>>,
}

/// Full analytical output — delivered to Modules 3, 5, 6, 7, 9, 10, 11.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StandardJobResultDto {
    /// Matches the `job_id` of the originating request.
    pub job_id: String,
    /// Wall-clock duration of the subprocess in milliseconds.
    pub execution_time_ms: u64,
    /// Exit status: `"success"` | `"warning"` | `"failure"`.
    pub status: String,
    /// Scalar metrics for dashboards (e.g. `{"vegetation_coverage_pct": 68.4}`).
    pub metrics: HashMap<String, serde_json::Value>,
    /// Verified artifact descriptors with layer visualization hints.
    pub artifacts: HashMap<String, VerifiedArtifactDto>,
    /// Diagnostic message if `status` is `"failure"` or `"warning"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

// ---------------------------------------------------------------------------
// Bridge: Core Drone EXIF Metadata -> Plugin Execution Target
// ---------------------------------------------------------------------------

/// Converts Module 1's decoded drone EXIF metadata into the `target` block of an
/// `ExecutionPayload` (see `ExecutionTarget`, defined above in this module).
///
/// **Pure function** — no filesystem I/O, no mutation. `TryFrom` (not `From`) because
/// `exif.format` is optional; a missing/unrecognized format has no valid MIME mapping
/// and must be surfaced as an explicit error rather than defaulted silently.
impl TryFrom<(&Path, &crate::models::ImageMetadata)> for ExecutionTarget {
    type Error = String;

    fn try_from(
        (image_path, exif): (&Path, &crate::models::ImageMetadata),
    ) -> Result<Self, String> {
        let mime_type = match exif.format {
            Some(crate::models::ImageFormat::Jpeg) => "image/jpeg",
            Some(crate::models::ImageFormat::Dng) => "image/tiff",
            None => {
                return Err(
                    "Image format is unknown; cannot determine MIME type for execution target"
                        .to_string(),
                )
            }
        };

        let mut meta = serde_json::Map::new();

        if let (Some(w), Some(h)) = (exif.width, exif.height) {
            meta.insert("resolution".to_string(), serde_json::json!([w, h]));
        }

        if let (Some(lat), Some(lon)) = (exif.gps_latitude, exif.gps_longitude) {
            meta.insert(
                "gps".to_string(),
                serde_json::json!({
                    "lat": lat,
                    "lon": lon,
                }),
            );
        }

        if let Some(alt) = exif.gps_altitude_m.or(exif.absolute_altitude_m) {
            meta.insert("altitude".to_string(), serde_json::json!(alt));
        }
        if let Some(relative) = exif.relative_altitude_m {
            meta.insert("relative_altitude".to_string(), serde_json::json!(relative));
        }
        if let Some(focal) = exif.focal_length_35mm {
            meta.insert("focal_length_35mm".to_string(), serde_json::json!(focal));
        }
        let gsd = crate::modules::module_01::gsd::estimate_gsd(
            &crate::modules::module_01::gsd::GsdInput::from_metadata(exif),
        );
        if let Some(gsd) = gsd {
            meta.insert("gsd_m".to_string(), serde_json::json!(gsd.gsd_m));
            meta.insert(
                "gsd_source".to_string(),
                serde_json::json!(gsd.source.as_str()),
            );
        }
        // The same north-up footprint Module 1 derives for stored images.
        if let Some(bounds) = aap_geo::photo_bounds(&aap_geo::FootprintInput {
            lat: exif.gps_latitude,
            lon: exif.gps_longitude,
            width_px: exif.width,
            height_px: exif.height,
            gsd_m: gsd.map(|g| g.gsd_m),
            altitude_m: exif.relative_altitude_m,
        }) {
            meta.insert("bounds".to_string(), serde_json::json!(bounds));
        }

        if let Some(dt) = exif.date_time_original {
            meta.insert(
                "timestamp".to_string(),
                serde_json::json!(dt.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
            );
        }

        let metadata_val = if meta.is_empty() {
            None
        } else {
            Some(serde_json::Value::Object(meta))
        };

        Ok(ExecutionTarget {
            granularity: "single_image".to_string(),
            image_path: image_path.to_string_lossy().into_owned(),
            mime_type: mime_type.to_string(),
            metadata: metadata_val,
        })
    }
}
