//! Membaca kontrak JSON dan menentukan parameter analisis.

use aap_geo::{
    aoi_polygons, photo_ground_size_m, polygons_pixel_mask, resolve_photo_bounds, BoundsSources,
    FootprintInput,
};
use serde_json::Value;

use crate::domain::analysis::default_threshold;
use crate::domain::models::{AnalysisError, Result};

/// Referensi ke field payload, dengan umur yang mengikuti JSON milik controller.
pub(crate) struct AnalysisRequest<'a> {
    pub execution_id: &'a str,
    pub image_path: &'a str,
    pub output_dir: &'a str,
    pub method: &'a str,
    payload: &'a Value,
    parameters: &'a Value,
    metadata: &'a Value,
}

impl<'a> AnalysisRequest<'a> {
    pub fn from_payload(payload: &'a Value) -> Self {
        let target = &payload["target"];
        let parameters = &payload["parameters"];

        Self {
            execution_id: payload["execution_id"].as_str().unwrap_or("exec_unknown"),
            image_path: target["image_path"].as_str().unwrap_or(""),
            output_dir: payload["output_dir"].as_str().unwrap_or(""),
            method: parameters["method"].as_str().unwrap_or("ExG"),
            payload,
            parameters,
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

    /// Image bounds in the order shared by every plugin
    /// (`aap_geo::resolve_photo_bounds`): `image_bounds` parameter, AOI,
    /// the app's `metadata.bounds`, then GPS + GSD.
    pub fn bounds(&self, width: usize, height: usize) -> Option<Vec<f64>> {
        resolve_photo_bounds(&BoundsSources {
            payload: self.payload,
            parameters: self.parameters,
            metadata: self.metadata,
            gsd_m: self.gsd_m(width),
            gsd_overridden: false,
            width_px: width,
            height_px: height,
        })
        .map(|bounds| bounds.to_vec())
    }

    /// Which pixels lie inside the AOI polygons, given the `bounds` the image
    /// covers. `None` (the whole image) without a polygon AOI or bounds.
    pub fn aoi_mask(
        &self,
        bounds: Option<&[f64]>,
        width: usize,
        height: usize,
    ) -> Option<Vec<bool>> {
        let bounds = bounds.and_then(|bounds| bounds.try_into().ok())?;
        aoi_polygons(self.payload)
            .map(|polygons| polygons_pixel_mask(bounds, width, height, &polygons))
    }

    /// GSD in m/px: the app's `metadata.gsd_m` (Module 1 computes it once
    /// per image) when present, otherwise the shared footprint estimate from
    /// `relative_altitude`. `None` when neither is available.
    pub fn gsd_m(&self, width: usize) -> Option<f64> {
        let positive = |key: &str| self.metadata[key].as_f64().filter(|value| *value > 0.0);
        positive("gsd_m").or_else(|| {
            photo_ground_size_m(&FootprintInput {
                altitude_m: positive("relative_altitude"),
                ..Default::default()
            })
            .map(|(width_m, _)| width_m / width as f64)
        })
    }
}
