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
    /// Id of the plugin run that produced the value.
    pub execution_id: String,
    /// Owning flight session id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Absolute path to the sandboxed output directory.
    pub output_dir: String,
    /// What the run analyses.
    pub target: ExecutionTarget,
    /// Area of interest as GeoJSON, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aoi: Option<serde_json::Value>,
    /// Run parameters by name.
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
/// **Pure function** — no filesystem I/O; the metadata map is built from an array
/// of optional entries, not filled in place. `TryFrom` (not `From`) because
/// `exif.format` is optional; a missing/unrecognized format has no valid MIME mapping
/// and must be surfaced as an explicit error rather than defaulted silently.
impl TryFrom<(&Path, &crate::models::ImageMetadata)> for ExecutionTarget {
    type Error = String;

    fn try_from(
        (image_path, exif): (&Path, &crate::models::ImageMetadata),
    ) -> Result<Self, String> {
        let mime_type = match exif.format {
            Some(crate::models::ImageFormat::Jpeg) => Ok("image/jpeg"),
            Some(crate::models::ImageFormat::Dng) => Ok("image/tiff"),
            None => Err(
                "Image format is unknown; cannot determine MIME type for execution target"
                    .to_string(),
            ),
        }?;

        Ok(ExecutionTarget {
            granularity: "single_image".to_string(),
            image_path: image_path.to_string_lossy().into_owned(),
            mime_type: mime_type.to_string(),
            metadata: exif_metadata(exif),
        })
    }
}

/// Payload `metadata` object for one image; `None` when nothing is known.
///
/// # Purity
/// Pure projection of `exif`; zero I/O.
fn exif_metadata(exif: &crate::models::ImageMetadata) -> Option<serde_json::Value> {
    let gsd = crate::modules::module_01::gsd::estimate_gsd(
        &crate::modules::module_01::gsd::GsdInput::from_metadata(exif),
    );
    // The same north-up footprint Module 1 derives for stored images.
    let bounds = aap_geo::photo_bounds(&aap_geo::FootprintInput {
        lat: exif.gps_latitude,
        lon: exif.gps_longitude,
        width_px: exif.width,
        height_px: exif.height,
        gsd_m: gsd.map(|g| g.gsd_m),
        altitude_m: exif.relative_altitude_m,
    });

    let entries = [
        exif.width
            .zip(exif.height)
            .map(|(w, h)| ("resolution", serde_json::json!([w, h]))),
        exif.gps_latitude
            .zip(exif.gps_longitude)
            .map(|(lat, lon)| ("gps", serde_json::json!({ "lat": lat, "lon": lon }))),
        exif.gps_altitude_m
            .or(exif.absolute_altitude_m)
            .map(|alt| ("altitude", serde_json::json!(alt))),
        exif.relative_altitude_m
            .map(|relative| ("relative_altitude", serde_json::json!(relative))),
        exif.focal_length_35mm
            .map(|focal| ("focal_length_35mm", serde_json::json!(focal))),
        gsd.map(|g| ("gsd_m", serde_json::json!(g.gsd_m))),
        gsd.map(|g| ("gsd_source", serde_json::json!(g.source.as_str()))),
        bounds.map(|b| ("bounds", serde_json::json!(b))),
        exif.date_time_original.map(|dt| {
            (
                "timestamp",
                serde_json::json!(dt.format("%Y-%m-%dT%H:%M:%SZ").to_string()),
            )
        }),
    ];

    let metadata: serde_json::Map<String, serde_json::Value> = entries
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.to_string(), value))
        .collect();
    (!metadata.is_empty()).then(|| serde_json::Value::Object(metadata))
}
