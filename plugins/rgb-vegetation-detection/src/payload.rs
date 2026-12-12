//! Membaca kontrak JSON dan menentukan parameter analisis.

use serde_json::Value;

use crate::domain::analysis::default_threshold;
use crate::domain::geometry::{
    calculate_bounds_from_geometry, calculate_bounds_from_gps, calculate_gsd,
    calculate_gsd_from_hfov,
};
use crate::domain::models::{AnalysisError, Result};

/// Referensi ke field payload, dengan umur yang mengikuti JSON milik controller.
pub(crate) struct AnalysisRequest<'a> {
    pub execution_id: &'a str,
    pub image_path: &'a str,
    pub output_dir: &'a str,
    pub method: &'a str,
    parameters: &'a Value,
    geometry: &'a Value,
    metadata: &'a Value,
}

impl<'a> AnalysisRequest<'a> {
    pub fn from_payload(payload: &'a Value) -> Self {
        let target = &payload["target"];
        let parameters = &payload["parameters"];

        Self {
            execution_id: execution_id(payload).unwrap_or("exec_unknown"),
            image_path: target["image_path"].as_str().unwrap_or(""),
            output_dir: payload["output_dir"].as_str().unwrap_or(""),
            method: parameters["method"].as_str().unwrap_or("ExG"),
            parameters,
            geometry: &payload["aoi"]["geometry"],
            metadata: &target["metadata"],
        }
    }

    /// Checks the parameters against `plugin.yaml` (types, ranges, options).
    pub fn validate_parameters(&self) -> Result<()> {
        crate::contract_check::validate_parameters(
            crate::contract_check::MANIFEST_YAML,
            self.parameters,
        )
        .map_err(AnalysisError::Value)
    }

    pub fn threshold(&self) -> Result<f64> {
        let fallback = || default_threshold(self.method).unwrap_or(0.10);
        match &self.parameters["threshold_value"] {
            Value::Null => Ok(fallback()),
            Value::String(text) if text.trim().eq_ignore_ascii_case("auto") => Ok(fallback()),
            Value::String(text) => text.trim().parse::<f64>().map_err(|_| {
                AnalysisError::Value(format!("could not convert string to float: {text:?}"))
            }),
            other => other
                .as_f64()
                .ok_or_else(|| AnalysisError::Value(format!("invalid threshold_value: {other}"))),
        }
    }

    pub fn bounds(&self, width: usize, height: usize) -> Result<Option<Vec<f64>>> {
        if let Some(bounds) = parse_bounds_override(&self.parameters["image_bounds"]) {
            return Ok(Some(bounds));
        }
        if truthy(self.geometry) {
            return calculate_bounds_from_geometry(self.geometry).map(Some);
        }

        let (gps, resolution) = (&self.metadata["gps"], &self.metadata["resolution"]);
        if ![gps, resolution].into_iter().all(truthy) {
            return Ok(None);
        }
        let number = |value: &Value, name: &str| {
            value
                .as_f64()
                .ok_or_else(|| AnalysisError::Value(format!("invalid {name}")))
        };
        let Some(gsd) = self.gsd_m(width, height)? else {
            return Ok(None);
        };
        Ok(Some(calculate_bounds_from_gps(
            number(&gps["lat"], "gps.lat")?,
            number(&gps["lon"], "gps.lon")?,
            gsd,
            width,
            height,
        )))
    }
}

impl AnalysisRequest<'_> {
    /// GSD in m/px: the app's `metadata.gsd_m` (Module 1 computes it once
    /// per image) when present, otherwise an estimate from
    /// `relative_altitude` and the focal length, or an assumed 60° field of
    /// view. `None` when neither is available.
    pub fn gsd_m(&self, width: usize, height: usize) -> Result<Option<f64>> {
        if let Some(gsd) = self.metadata["gsd_m"].as_f64().filter(|g| *g > 0.0) {
            return Ok(Some(gsd));
        }
        let altitude = &self.metadata["relative_altitude"];
        if !truthy(altitude) {
            return Ok(None);
        }
        let distance = altitude
            .as_f64()
            .ok_or_else(|| AnalysisError::Value("invalid relative_altitude".into()))?;
        Ok(Some(match self.metadata["focal_length_35mm"].as_f64() {
            Some(focal) if focal > 0.0 => calculate_gsd(distance, focal, width, height),
            _ => calculate_gsd_from_hfov(distance, 60.0, width),
        }))
    }
}

pub(crate) fn execution_id(payload: &Value) -> Option<&str> {
    payload["execution_id"].as_str()
}

/// Setara dengan bool(x) di Python untuk nilai JSON.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(items) => !items.is_empty(),
        Value::Object(fields) => !fields.is_empty(),
    }
}

fn parse_bounds_override(raw: &Value) -> Option<Vec<f64>> {
    let decoded;
    let items = match raw {
        Value::Array(items) => items,
        Value::String(text) if !text.trim().is_empty() => {
            decoded = serde_json::from_str::<Value>(text).ok()?;
            decoded.as_array()?
        }
        _ => return None,
    };
    let values: Vec<f64> = items.iter().filter_map(Value::as_f64).collect();
    (values.len() == 4 && values[2] > values[0] && values[3] > values[1]).then_some(values)
}
