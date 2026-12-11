//! Pure parameter validation and parsing (Functional Core — zero I/O).

use crate::types::{default_classes, Backbone, ClassSpec, PluginError, ValidatedParams};
use serde_json::Value;
use std::collections::HashSet;

pub fn parse_hex_rgb(hex: &str) -> Result<[u8; 3], PluginError> {
    let stripped = hex.strip_prefix('#').ok_or_else(|| {
        PluginError::InvalidParameter(format!("color must start with '#', got '{hex}'"))
    })?;
    if stripped.len() != 6 || !stripped.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(PluginError::InvalidParameter(format!(
            "color must be #RRGGBB, got '{hex}'"
        )));
    }
    let r = u8::from_str_radix(&stripped[0..2], 16)
        .map_err(|e| PluginError::InvalidParameter(e.to_string()))?;
    let g = u8::from_str_radix(&stripped[2..4], 16)
        .map_err(|e| PluginError::InvalidParameter(e.to_string()))?;
    let b = u8::from_str_radix(&stripped[4..6], 16)
        .map_err(|e| PluginError::InvalidParameter(e.to_string()))?;
    Ok([r, g, b])
}

pub fn parse_classes(raw: &str) -> Result<Vec<ClassSpec>, PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(default_classes());
    }
    let classes: Vec<ClassSpec> = serde_json::from_str(trimmed)
        .map_err(|e| PluginError::InvalidParameter(format!("classes_json is invalid: {e}")))?;

    if classes.len() != 5 {
        return Err(PluginError::InvalidParameter(
            "classes_json must contain exactly five model classes".into(),
        ));
    }

    let ids: HashSet<u8> = classes.iter().map(|c| c.id).collect();
    let expected_ids: HashSet<u8> = (1..=5).collect();
    let names: HashSet<&str> = classes.iter().map(|c| c.name.trim()).collect();

    if ids != expected_ids || names.len() != 5 || names.contains("") {
        return Err(PluginError::InvalidParameter(
            "classes_json IDs must be exactly 1..=5 with unique non-empty names".into(),
        ));
    }

    classes
        .iter()
        .try_for_each(|c| parse_hex_rgb(&c.color).map(|_| ()))?;

    Ok(classes)
}

pub fn parse_image_bounds(raw: &str) -> Result<Option<[f64; 4]>, PluginError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let values: Vec<f64> = if trimmed.starts_with('[') {
        serde_json::from_str(trimmed)
            .map_err(|e| PluginError::InvalidGeoReference(format!("invalid image_bounds: {e}")))?
    } else {
        trimmed
            .split(',')
            .map(|part| {
                part.trim().parse::<f64>().map_err(|e| {
                    PluginError::InvalidGeoReference(format!("invalid image_bounds number: {e}"))
                })
            })
            .collect::<Result<Vec<_>, _>>()?
    };

    if values.len() != 4 {
        return Err(PluginError::InvalidGeoReference(
            "image_bounds must contain 4 numbers: min_lon,min_lat,max_lon,max_lat".into(),
        ));
    }

    let [min_lon, min_lat, max_lon, max_lat] = [values[0], values[1], values[2], values[3]];
    if !(-180.0..=180.0).contains(&min_lon)
        || !(-180.0..=180.0).contains(&max_lon)
        || !(-90.0..=90.0).contains(&min_lat)
        || !(-90.0..=90.0).contains(&max_lat)
        || min_lon >= max_lon
        || min_lat >= max_lat
    {
        return Err(PluginError::InvalidGeoReference(
            "image_bounds must satisfy -180<=min_lon<max_lon<=180 and -90<=min_lat<max_lat<=90"
                .into(),
        ));
    }
    Ok(Some([min_lon, min_lat, max_lon, max_lat]))
}

pub fn validate_parameters(raw: &Value) -> Result<ValidatedParams, PluginError> {
    let obj = raw
        .as_object()
        .ok_or_else(|| PluginError::InvalidParameter("parameters must be an object".into()))?;

    let backbone = Backbone::parse(
        obj.get("backbone")
            .and_then(Value::as_str)
            .unwrap_or("resnet101"),
    )?;

    let weights_path = obj
        .get("weights_path")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(String::from)
        .unwrap_or_else(|| backbone.default_onnx_path().to_string());

    let min_confidence = obj
        .get("min_confidence")
        .and_then(Value::as_f64)
        .unwrap_or(0.5) as f32;
    if !(0.0..=1.0).contains(&min_confidence) {
        return Err(PluginError::InvalidParameter(
            "min_confidence must be between 0 and 1".into(),
        ));
    }

    let gsd_m_per_px = obj
        .get("gsd_m_per_px")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if gsd_m_per_px < 0.0 {
        return Err(PluginError::InvalidParameter(
            "gsd_m_per_px must be non-negative".into(),
        ));
    }

    let parse_non_neg_usize = |key: &str, default: usize| -> Result<usize, PluginError> {
        match obj.get(key) {
            None | Some(Value::Null) => Ok(default),
            Some(v) => {
                let n = v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).ok_or_else(|| {
                    PluginError::InvalidParameter(format!("{key} must be a non-negative integer"))
                })?;
                if n < 0 {
                    return Err(PluginError::InvalidParameter(format!(
                        "{key} must be non-negative"
                    )));
                }
                Ok(n as usize)
            }
        }
    };

    let tile_size = parse_non_neg_usize("tile_size", 512)?;
    let tile_overlap = parse_non_neg_usize("tile_overlap", 64)?;
    if tile_size > 0 && tile_overlap >= tile_size {
        return Err(PluginError::InvalidParameter(
            "tile_overlap must be smaller than tile_size".into(),
        ));
    }

    let grid_rows = parse_non_neg_usize("grid_rows", 0)?;
    let grid_cols = parse_non_neg_usize("grid_cols", 0)?;
    if (grid_rows > 0) != (grid_cols > 0) {
        return Err(PluginError::InvalidParameter(
            "grid_rows and grid_cols must both be positive when using grid division".into(),
        ));
    }

    let spectral_refinement = obj
        .get("spectral_refinement")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let classes = parse_classes(
        obj.get("classes_json")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;

    let plots_json = obj
        .get("plots_json")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    crate::plots::parse_plots(&plots_json)?;

    let image_bounds = parse_image_bounds(
        obj.get("image_bounds")
            .and_then(Value::as_str)
            .unwrap_or(""),
    )?;

    Ok(ValidatedParams {
        backbone,
        weights_path,
        min_confidence,
        gsd_m_per_px,
        tile_size,
        tile_overlap,
        grid_rows,
        grid_cols,
        spectral_refinement,
        classes,
        plots_json,
        image_bounds,
    })
}
