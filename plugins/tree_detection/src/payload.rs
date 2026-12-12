//! Validate the Module 2 execution payload and pull out what Module 7 needs.
//! Pure: a parsed YAML value in, a [`RunRequest`] or an error out.

use std::path::Path;

use serde::Deserialize;
use serde_json::{Map, Value};

use crate::error::{PluginError, Result};
use crate::geometry::{parse_polygons, Polygon};
use crate::model::{DensityUnit, Detector, GeoCoordinate, ImageGeoreference};

const DEFAULT_FOCAL_35MM: f64 = 24.0;
const FULL_FRAME_WIDTH_MM: f64 = 36.0;
/// Altitudes above this are taken as GPS height above sea level, not above ground.
const MAX_AGL_ALTITUDE_M: f64 = 400.0;
const GSD_M_LIMITS: (f64, f64) = (0.005, 0.50);
const GSD_CM_LIMITS: (f64, f64) = (0.1, 100.0);
const SUPPORTED_EXTENSIONS: [&str; 5] = ["jpg", "jpeg", "png", "tif", "tiff"];

/// User parameters from `plugin.yaml`; unknown keys are ignored.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default)]
pub struct RunParameters {
    pub confidence_threshold: f64,
    pub density_unit: DensityUnit,
    pub detector: Detector,
    pub model_path: String,
    pub iou_threshold: f64,
    pub gsd_cm: f64,
    pub device: String,
    pub review_corrections_path: String,
}

impl Default for RunParameters {
    fn default() -> Self {
        Self {
            confidence_threshold: 0.20,
            density_unit: DensityUnit::PerHa,
            detector: Detector::DeepForest,
            model_path: String::new(),
            iou_threshold: 0.35,
            gsd_cm: 2.0,
            device: "auto".to_string(),
            review_corrections_path: String::new(),
        }
    }
}

impl RunParameters {
    fn validated(self) -> Result<Self> {
        let in_unit_range = |v: f64| (0.0..=1.0).contains(&v);
        if !in_unit_range(self.confidence_threshold) {
            return Err(invalid(format!(
                "confidence_threshold must be within 0.0-1.0, got {}",
                self.confidence_threshold
            )));
        }
        if !in_unit_range(self.iou_threshold) {
            return Err(invalid(format!(
                "iou_threshold must be within 0.0-1.0, got {}",
                self.iou_threshold
            )));
        }
        if !(GSD_CM_LIMITS.0..=GSD_CM_LIMITS.1).contains(&self.gsd_cm) {
            return Err(invalid(format!(
                "gsd_cm must be within {}-{}, got {}",
                GSD_CM_LIMITS.0, GSD_CM_LIMITS.1, self.gsd_cm
            )));
        }
        let device = self.device.trim().to_ascii_lowercase();
        if !matches!(device.as_str(), "" | "auto" | "cuda" | "cpu") {
            return Err(invalid(format!(
                "device must be one of [auto, cuda, cpu], got '{}'",
                self.device
            )));
        }
        Ok(Self {
            device: if device.is_empty() {
                "auto".to_string()
            } else {
                device
            },
            ..self
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunRequest {
    pub execution_id: String,
    pub output_dir: String,
    pub image_path: String,
    pub image_id: String,
    pub project_id: String,
    pub parameters: RunParameters,
    pub georef: ImageGeoreference,
    pub aoi: Option<Vec<Polygon>>,
}

fn invalid(message: impl Into<String>) -> PluginError {
    PluginError::InvalidInput(message.into())
}

/// A number, or a string holding one (EXIF values often arrive as text).
fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|s| s.trim().parse().ok()))
}

fn positive(metadata: &Map<String, Value>, key: &str) -> Option<f64> {
    metadata.get(key).and_then(number).filter(|v| *v > 0.0)
}

fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

pub fn execution_id_of(payload: &Value) -> String {
    text(payload.get("execution_id")).unwrap_or_else(|| "unknown".to_string())
}

/// Ground sampling distance (m/px): explicit `gsd_m`, else drone altitude and
/// camera optics, else the `gsd_cm` parameter.
pub fn resolve_gsd_m(metadata: &Map<String, Value>, width_px: u32, fallback_gsd_cm: f64) -> f64 {
    if let Some(gsd_m) = positive(metadata, "gsd_m") {
        return gsd_m;
    }
    let altitude = metadata
        .get("relative_altitude")
        .filter(|v| !v.is_null())
        .or_else(|| metadata.get("altitude"))
        .and_then(number)
        .filter(|alt| *alt > 0.0 && *alt <= MAX_AGL_ALTITUDE_M);
    match altitude {
        Some(altitude_m) if width_px > 0 => {
            let sensor_per_focal = match (
                positive(metadata, "sensor_width_mm"),
                positive(metadata, "focal_length_mm"),
            ) {
                (Some(sensor_mm), Some(focal_mm)) => sensor_mm / focal_mm,
                _ => {
                    FULL_FRAME_WIDTH_MM
                        / positive(metadata, "focal_length_35mm").unwrap_or(DEFAULT_FOCAL_35MM)
                }
            };
            let (low, high) = GSD_M_LIMITS;
            (altitude_m * sensor_per_focal / f64::from(width_px)).clamp(low, high)
        }
        _ => fallback_gsd_cm / 100.0,
    }
}

fn mapping<'a>(value: Option<&'a Value>, message: &str) -> Result<&'a Map<String, Value>> {
    value
        .and_then(Value::as_object)
        .ok_or_else(|| invalid(message))
}

fn optional_mapping<'a>(
    value: Option<&'a Value>,
    message: &str,
) -> Result<Option<&'a Map<String, Value>>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_object().map(Some).ok_or_else(|| invalid(message)),
    }
}

fn parse_resolution(metadata: &Map<String, Value>) -> Result<(u32, u32)> {
    let size = metadata
        .get("resolution")
        .and_then(Value::as_array)
        .filter(|r| r.len() >= 2)
        .ok_or_else(|| invalid("Image metadata must contain 'resolution' as [width, height]"))?;
    let pixels = |v: &Value| {
        number(v)
            .filter(|n| *n >= 1.0 && n.fract() == 0.0)
            .map(|n| n as u32)
    };
    match (pixels(&size[0]), pixels(&size[1])) {
        (Some(width), Some(height)) => Ok((width, height)),
        _ => Err(invalid(format!(
            "Image resolution must be positive whole pixels, got [{}, {}]",
            size[0], size[1]
        ))),
    }
}

fn parse_center(metadata: &Map<String, Value>) -> Result<GeoCoordinate> {
    let gps = metadata.get("gps").and_then(Value::as_object);
    let coordinate = |key: &str| gps.and_then(|g| g.get(key)).and_then(number);
    match (coordinate("lat"), coordinate("lon")) {
        (Some(latitude), Some(longitude))
            if (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude) =>
        {
            Ok(GeoCoordinate {
                latitude,
                longitude,
            })
        }
        _ => Err(invalid(
            "Image metadata must contain 'gps' with valid 'lat' and 'lon'",
        )),
    }
}

/// AOI geometry: the payload wraps it as `{type, geometry}`, raw GeoJSON is accepted too.
fn parse_aoi(payload: &Value) -> Result<Option<Vec<Polygon>>> {
    match payload.get("aoi") {
        None | Some(Value::Null) => Ok(None),
        Some(aoi) => parse_polygons(aoi.get("geometry").unwrap_or(aoi)).map(Some),
    }
}

fn supported_image(path: String) -> Result<String> {
    let extension = Path::new(&path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if SUPPORTED_EXTENSIONS.contains(&extension.as_str()) {
        Ok(path)
    } else {
        Err(PluginError::UnsupportedFormat(format!(
            "'{}' (expected one of {})",
            if extension.is_empty() {
                "(none)"
            } else {
                &extension
            },
            SUPPORTED_EXTENSIONS.join(", ")
        )))
    }
}

fn file_stem(path: &str) -> String {
    Path::new(path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn parse_payload(payload: &Value) -> Result<RunRequest> {
    let payload_map = payload
        .as_object()
        .ok_or_else(|| invalid("Execution payload must be a YAML mapping"))?;
    let target = mapping(
        payload_map.get("target"),
        "Execution payload must contain a 'target' mapping",
    )?;
    let empty = Map::new();
    let metadata = optional_mapping(
        target.get("metadata"),
        "Target 'metadata' must be a mapping",
    )?
    .unwrap_or(&empty);
    let raw_parameters = mapping(
        payload_map.get("parameters"),
        "Execution payload must contain a 'parameters' mapping",
    )?
    .clone();
    let parameters = RunParameters::deserialize(Value::Object(raw_parameters))
        .map_err(|e| invalid(format!("Invalid parameters: {e}")))?
        .validated()?;

    let center = parse_center(metadata)?;
    let (width_px, height_px) = parse_resolution(metadata)?;
    let aoi = parse_aoi(payload)?;
    let image_path = text(target.get("image_path"))
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .ok_or_else(|| invalid("Target must contain a non-empty 'image_path'"))
        .and_then(supported_image)?;
    let rotation_deg = metadata.get("rotation_deg").and_then(number).unwrap_or(0.0);

    Ok(RunRequest {
        execution_id: execution_id_of(payload),
        output_dir: text(payload.get("output_dir")).unwrap_or_default(),
        image_id: text(metadata.get("image_id"))
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| file_stem(&image_path)),
        project_id: text(payload.get("session_id"))
            .filter(|id| !id.is_empty())
            .unwrap_or_else(|| "unknown".into()),
        georef: ImageGeoreference {
            center,
            gsd_m: resolve_gsd_m(metadata, width_px, parameters.gsd_cm),
            width_px,
            height_px,
            rotation_deg,
        },
        image_path,
        parameters,
        aoi,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn payload() -> Value {
        json!({
            "execution_id": "exec_1",
            "session_id": "session_1",
            "output_dir": "/tmp/out",
            "target": {
                "image_path": "/data/DJI_0042.JPG",
                "metadata": {
                    "resolution": [4000, 3000],
                    "gps": {"lat": -1.2445, "lon": 116.8535},
                    "gsd_m": 0.027
                }
            },
            "aoi": {
                "type": "geojson_polygon",
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[[116.85, -1.24], [116.86, -1.24], [116.86, -1.25], [116.85, -1.24]]]
                }
            },
            "parameters": {"confidence_threshold": 0.3, "density_unit": "per_m2", "detector": "stub"}
        })
    }

    fn metadata_of(value: &mut Value) -> &mut Map<String, Value> {
        value["target"]["metadata"].as_object_mut().unwrap()
    }

    #[test]
    fn parses_the_fields_module_7_uses() {
        let request = parse_payload(&payload()).unwrap();
        assert_eq!(request.image_id, "DJI_0042");
        assert_eq!(request.project_id, "session_1");
        assert_eq!(request.georef.gsd_m, 0.027);
        assert_eq!(request.parameters.detector, Detector::Stub);
        assert_eq!(request.parameters.density_unit, DensityUnit::PerM2);
        assert_eq!(request.parameters.iou_threshold, 0.35);
        assert_eq!(request.aoi.unwrap().len(), 1);
    }

    #[test]
    fn gsd_is_estimated_from_altitude_without_gsd_m() {
        let mut p = payload();
        metadata_of(&mut p).remove("gsd_m");
        metadata_of(&mut p).insert("relative_altitude".into(), json!(80.0));
        // 80 m * (36 / 24) / 4000 px = 0.03 m/px
        assert!((parse_payload(&p).unwrap().georef.gsd_m - 0.03).abs() < 1e-12);
    }

    #[test]
    fn sea_level_altitude_falls_back_to_the_parameter() {
        let mut p = payload();
        metadata_of(&mut p).remove("gsd_m");
        metadata_of(&mut p).insert("altitude".into(), json!(1200.0));
        assert!((parse_payload(&p).unwrap().georef.gsd_m - 0.02).abs() < 1e-12);
    }

    #[test]
    fn missing_or_malformed_fields_are_rejected() {
        let cases: [fn(&mut Value); 6] = [
            |p| *p = json!(["not", "a", "mapping"]),
            |p| drop(metadata_of(p).remove("gps")),
            |p| drop(metadata_of(p).insert("gps".into(), json!({"lat": 0}))),
            |p| drop(metadata_of(p).insert("resolution".into(), json!([0, 100]))),
            |p| p["target"]["image_path"] = json!("  "),
            |p| p["parameters"]["confidence_threshold"] = json!(1.5),
        ];
        for (index, break_payload) in cases.iter().enumerate() {
            let mut p = payload();
            break_payload(&mut p);
            assert!(
                matches!(parse_payload(&p), Err(PluginError::InvalidInput(_))),
                "case {index} should be rejected"
            );
        }
    }

    #[test]
    fn unknown_detector_is_rejected() {
        let mut p = payload();
        p["parameters"]["detector"] = json!("opencv_watershed");
        assert!(matches!(
            parse_payload(&p),
            Err(PluginError::InvalidInput(_))
        ));
    }

    #[test]
    fn unsupported_image_format_is_rejected() {
        let mut p = payload();
        p["target"]["image_path"] = json!("photo.bmp");
        assert!(matches!(
            parse_payload(&p),
            Err(PluginError::UnsupportedFormat(_))
        ));
    }

    #[test]
    fn invalid_aoi_is_rejected_early() {
        let mut p = payload();
        p["aoi"]["geometry"] = json!({"type": "Point", "coordinates": [0, 0]});
        assert!(matches!(
            parse_payload(&p),
            Err(PluginError::InvalidGeometry(_))
        ));
    }

    #[test]
    fn missing_parameters_mapping_is_rejected() {
        let mut p = payload();
        p.as_object_mut().unwrap().remove("parameters");
        assert!(matches!(
            parse_payload(&p),
            Err(PluginError::InvalidInput(_))
        ));
    }

    #[test]
    fn gsd_cm_enforces_manifest_bounds() {
        for bad in [0.0, 0.05, 100.1, 1001.0] {
            let mut p = payload();
            p["parameters"]["gsd_cm"] = json!(bad);
            assert!(
                matches!(parse_payload(&p), Err(PluginError::InvalidInput(_))),
                "gsd_cm={bad} should be rejected"
            );
        }
        for good in [0.1, 2.0, 100.0] {
            let mut p = payload();
            p["parameters"]["gsd_cm"] = json!(good);
            assert!(
                parse_payload(&p).is_ok(),
                "gsd_cm={good} should be accepted"
            );
        }
    }
}
