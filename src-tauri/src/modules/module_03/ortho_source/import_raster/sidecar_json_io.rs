//! I/O logic for reading Sidecar JSON metadata files (.json or _meta.json) for orthomosaic imagery.
//!
//! Functions:
//! - `find_candidate_sidecar_file`: Finds companion Sidecar JSON candidates in the source image directory.
//! - `read_sidecar_envelope`: Reads and parses the WGS84 bounding box from a Sidecar JSON file.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::modules::module_03::error::OrthoImportError;

#[derive(Debug, Deserialize)]
struct GenericSidecarMeta {
    #[serde(default)]
    bounds: Option<serde_json::Value>,
    #[serde(default)]
    envelope: Option<serde_json::Value>,
    #[serde(default)]
    coordinates: Option<serde_json::Value>,
    #[serde(default)]
    west: Option<f64>,
    #[serde(default)]
    south: Option<f64>,
    #[serde(default)]
    east: Option<f64>,
    #[serde(default)]
    north: Option<f64>,
}

/// Searches for a companion Sidecar JSON file for the source image.
/// Example: `ortho_01.jpg` -> `ortho_01.json`, `ortho_01_meta.json`
pub fn find_candidate_sidecar_file(image_path: &Path) -> Option<PathBuf> {
    let parent = image_path.parent()?;
    let stem = image_path.file_stem()?.to_str()?;

    let c1 = parent.join(format!("{}.json", stem));
    if c1.is_file() {
        return Some(c1);
    }

    let c2 = parent.join(format!("{}_meta.json", stem));
    if c2.is_file() {
        return Some(c2);
    }

    None
}

/// Pure: Extracts `(south, west, north, east)` from a JSON array (`[[s,w],[n,e]]` or `[w,s,e,n]`).
fn parse_sidecar_array_bounds(arr: &[serde_json::Value]) -> Option<(f64, f64, f64, f64)> {
    if arr.len() == 2 {
        let c1 = arr[0].as_array()?;
        let c2 = arr[1].as_array()?;
        if c1.len() == 2 && c2.len() == 2 {
            return Some((
                c1[0].as_f64().unwrap_or(f64::NAN),
                c1[1].as_f64().unwrap_or(f64::NAN),
                c2[0].as_f64().unwrap_or(f64::NAN),
                c2[1].as_f64().unwrap_or(f64::NAN),
            ));
        }
    } else if arr.len() == 4 {
        return Some((
            arr[1].as_f64().unwrap_or(f64::NAN),
            arr[0].as_f64().unwrap_or(f64::NAN),
            arr[3].as_f64().unwrap_or(f64::NAN),
            arr[2].as_f64().unwrap_or(f64::NAN),
        ));
    }
    None
}

/// Pure: Extracts `(south, west, north, east)` from a JSON object with cardinal keys.
fn parse_sidecar_object_bounds(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Option<(f64, f64, f64, f64)> {
    Some((
        obj.get("south")?.as_f64()?,
        obj.get("west")?.as_f64()?,
        obj.get("north")?.as_f64()?,
        obj.get("east")?.as_f64()?,
    ))
}

/// Reads a WGS84 bounding box from a Sidecar JSON file.
pub fn read_sidecar_envelope(sidecar_path: &Path) -> Result<[[f64; 2]; 2], OrthoImportError> {
    let content = fs::read_to_string(sidecar_path).map_err(|e| {
        OrthoImportError::FileKorup(format!("Failed to read Sidecar JSON file: {}", e))
    })?;
    let meta: GenericSidecarMeta = serde_json::from_str(&content).map_err(|e| {
        OrthoImportError::FileKorup(format!("Invalid Sidecar JSON file format: {}", e))
    })?;

    if let (Some(w), Some(s), Some(e), Some(n)) = (meta.west, meta.south, meta.east, meta.north) {
        return validate_envelope(s, w, n, e);
    }

    if let Some(val) = meta.bounds.or(meta.envelope).or(meta.coordinates) {
        let parsed = val
            .as_array()
            .and_then(|arr| parse_sidecar_array_bounds(arr))
            .or_else(|| val.as_object().and_then(parse_sidecar_object_bounds));
        if let Some((s, w, n, e)) = parsed {
            return validate_envelope(s, w, n, e);
        }
    }

    Err(OrthoImportError::KoordinatTidakValid(
        "Sidecar JSON does not contain a recognizable WGS84 bounding box format".to_string(),
    ))
}

/// Validates that bounding box coordinates are within WGS84 ranges and form a non-degenerate envelope.
fn validate_envelope(s: f64, w: f64, n: f64, e: f64) -> Result<[[f64; 2]; 2], OrthoImportError> {
    if s.is_nan() || w.is_nan() || n.is_nan() || e.is_nan() {
        return Err(OrthoImportError::KoordinatTidakValid(
            "Sidecar JSON coordinate values contain NaN".to_string(),
        ));
    }
    if !(-90.0..=90.0).contains(&s) || !(-90.0..=90.0).contains(&n) {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "Latitude out of range [-90, 90]: south={}, north={}",
            s, n
        )));
    }
    if !(-180.0..=180.0).contains(&w) || !(-180.0..=180.0).contains(&e) {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "Longitude out of range [-180, 180]: west={}, east={}",
            w, e
        )));
    }
    if s >= n {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "South ({}) must be less than North ({})",
            s, n
        )));
    }
    if w >= e {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "West ({}) must be less than East ({})",
            w, e
        )));
    }

    Ok([[s, w], [n, e]])
}
