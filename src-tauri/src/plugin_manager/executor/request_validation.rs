//! # Domain 3 (Pure Core): Request Validation Against `plugin.yaml`
//!
//! Checks a [`StartJobRequestDto`](super::StartJobRequestDto) against the
//! contract its plugin declares, before any sandbox is created or process is
//! spawned:
//!
//! - the request MIME type must be one of `inputs.supported_mime_types`;
//! - every declared `number` / `select` / `boolean` parameter that is present
//!   must have the declared type, stay inside `min`/`max`, and name one of the
//!   declared `options`;
//! - an `aoi`, when sent, must hold a WGS84 GeoJSON `Polygon` or
//!   `MultiPolygon` whose rings have at least 3 finite `[lon, lat]`
//!   positions inside the WGS84 ranges (or, for `geojson_bbox`, a valid
//!   4-number box), so every plugin can read it with
//!   [`aap_geo::aoi_polygons`] / [`aap_geo::aoi_bounds`].
//!
//! Parameters the manifest does not declare are passed through untouched:
//! callers inject contextual values such as `image_bounds` (Modules 3 and 9),
//! and the plugin owns their format. `string` parameters are passed through
//! for the same reason. A `null` value, or `"auto"` for a `number`
//! parameter, is dropped so the plugin applies its own default.
//!
//! ## Purity Boundary
//!
//! Strictly pure: zero filesystem, async runtime, database, lock, clock, RNG,
//! process, or app state access.

use std::collections::{BTreeSet, HashMap};

use serde_json::Value;

use crate::plugin_manager::error::PluginError;
use crate::plugin_manager::registry::PluginRegistry;

/// The parts of a plugin contract a job request is validated against.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct RequestContract {
    /// The manifest's `parameters` value (an array of definitions).
    pub parameter_defs: Value,
    /// `inputs.supported_mime_types`; empty means "accept any".
    pub supported_mime_types: Vec<String>,
}

/// Projects the [`RequestContract`] of a registered plugin.
///
/// # Purity
/// Pure deterministic projection over `&PluginRegistry`.
pub(super) fn extract_request_contract(
    plugin_id: &str,
    registry: &PluginRegistry,
) -> Result<RequestContract, PluginError> {
    let bundle = registry
        .plugins
        .get(plugin_id)
        .ok_or_else(|| PluginError::PluginUnavailable(plugin_id.to_string()))?;
    Ok(RequestContract {
        parameter_defs: bundle.parameters_raw.clone(),
        supported_mime_types: bundle.inputs_spec.supported_mime_types.clone(),
    })
}

/// Rejects a MIME type the plugin does not declare in `supported_mime_types`.
///
/// # Purity
/// Pure predicate.
pub(super) fn validate_mime_type(supported: &[String], mime: &str) -> Result<(), PluginError> {
    if supported.is_empty()
        || supported
            .iter()
            .any(|m| m.eq_ignore_ascii_case(mime.trim()))
    {
        return Ok(());
    }
    Err(PluginError::UnsupportedMimeType {
        mime: mime.to_string(),
        supported: supported.join(", "),
    })
}

/// Rejects an `aoi` plugins could not read (see the module docs).
///
/// # Purity
/// Pure predicate.
pub(super) fn validate_aoi(aoi: Option<&Value>) -> Result<(), PluginError> {
    let Some(aoi) = aoi.filter(|value| !value.is_null()) else {
        return Ok(());
    };
    let wrapper = serde_json::json!({ "aoi": aoi });
    if aoi.get("type").and_then(Value::as_str) == Some("geojson_bbox") {
        return validate_bbox_aoi(&wrapper);
    }
    validate_polygon_aoi(&wrapper)
}

/// `true` for a longitude/latitude pair inside WGS84 degrees.
///
/// # Purity
/// Pure predicate.
fn in_wgs84((lon, lat): (f64, f64)) -> bool {
    (-180.0..=180.0).contains(&lon) && (-90.0..=90.0).contains(&lat)
}

/// Accepts a `geojson_bbox` AOI whose corners are ordered and inside WGS84.
///
/// # Purity
/// Pure predicate.
fn validate_bbox_aoi(wrapper: &Value) -> Result<(), PluginError> {
    let valid = aap_geo::aoi_bounds(wrapper).is_some_and(|b| {
        aap_geo::bounds_valid(b) && in_wgs84((b[0], b[1])) && in_wgs84((b[2], b[3]))
    });
    if valid {
        return Ok(());
    }
    Err(PluginError::InvalidAoi(
        "geojson_bbox needs [min_lon, min_lat, max_lon, max_lat] with min < max".into(),
    ))
}

/// Accepts a Polygon/MultiPolygon AOI whose positions are all valid WGS84.
///
/// # Purity
/// Pure predicate.
fn validate_polygon_aoi(wrapper: &Value) -> Result<(), PluginError> {
    let polygons = aap_geo::aoi_polygons(wrapper).ok_or_else(|| {
        PluginError::InvalidAoi(
            "expected a GeoJSON Polygon or MultiPolygon whose rings have at least 3 numeric [lon, lat] positions"
                .into(),
        )
    })?;
    if polygons.iter().flatten().flatten().all(|p| in_wgs84(*p)) {
        Ok(())
    } else {
        Err(PluginError::InvalidAoi(
            "coordinates must be WGS84 longitude/latitude in degrees".into(),
        ))
    }
}

/// Validates and normalises request parameters against the manifest
/// definitions, returning the parameters to write into `payload.yaml`.
///
/// Numeric strings (`"0.25"`) become numbers and `"true"`/`"false"` become
/// booleans, so form values reach the plugin with their declared type. All
/// problems are reported together.
///
/// # Purity
/// Pure transformation; the input map is not modified.
pub(crate) fn validate_parameters(
    parameter_defs: &Value,
    given: &HashMap<String, Value>,
) -> Result<HashMap<String, Value>, PluginError> {
    let defs = definitions(parameter_defs);

    // One outcome per kept entry: `null` and `"auto"` numbers drop out, keys
    // without a definition pass through, the rest are checked and normalised.
    let outcomes = given
        .iter()
        .filter(|(_, value)| !value.is_null())
        .filter_map(|(name, value)| {
            match defs
                .iter()
                .find(|d| d["name"].as_str() == Some(name.as_str()))
            {
                None => Some((name, Ok(value.clone()))),
                Some(def) if is_auto_number(def, value) => None,
                Some(def) => Some((name, check_value(name, def, value))),
            }
        });

    let (accepted, rejected): (Vec<_>, Vec<_>) = outcomes.partition(|(_, outcome)| outcome.is_ok());

    // Sorted, so the message does not depend on `HashMap` iteration order.
    let problems: BTreeSet<String> = rejected
        .into_iter()
        .filter_map(|(_, outcome)| outcome.err())
        .collect();

    if problems.is_empty() {
        Ok(accepted
            .into_iter()
            .filter_map(|(name, outcome)| outcome.ok().map(|v| (name.clone(), v)))
            .collect())
    } else {
        Err(PluginError::InvalidParameters(
            problems.into_iter().collect::<Vec<_>>().join("; "),
        ))
    }
}

/// `"auto"` for a `number` parameter means "use the default", like `null`
/// (Module 4 picks the default threshold of the chosen method). Pure.
fn is_auto_number(def: &Value, value: &Value) -> bool {
    def["type"].as_str() == Some("number")
        && value
            .as_str()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("auto"))
}

/// Accepts both the bare array and a `{ parameters: [...] }` wrapper.
fn definitions(parameter_defs: &Value) -> Vec<&Value> {
    let array = parameter_defs
        .as_array()
        .or_else(|| parameter_defs["parameters"].as_array());
    array.map(|a| a.iter().collect()).unwrap_or_default()
}

fn check_value(name: &str, def: &Value, value: &Value) -> Result<Value, String> {
    match def["type"].as_str().unwrap_or("string") {
        "number" => check_number(name, def, value),
        "select" => check_select(name, def, value),
        "boolean" => check_boolean(name, value),
        _ => Ok(value.clone()),
    }
}

fn check_number(name: &str, def: &Value, value: &Value) -> Result<Value, String> {
    let number = match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|n| n.is_finite())
    .ok_or_else(|| format!("'{name}' must be a number, got {value}"))?;

    let below_min = def["min"]
        .as_f64()
        .filter(|min| number < *min)
        .map(|min| format!("'{name}' must be at least {min}, got {number}"));
    let above_max = def["max"]
        .as_f64()
        .filter(|max| number > *max)
        .map(|max| format!("'{name}' must be at most {max}, got {number}"));
    if let Some(problem) = below_min.or(above_max) {
        return Err(problem);
    }
    // Keep integers as integers so plugins that parse into integer types still work.
    Ok(match value {
        Value::Number(n) => Value::Number(n.clone()),
        _ if number.fract() == 0.0 && number.abs() < 9.0e15 => Value::from(number as i64),
        _ => Value::from(number),
    })
}

fn check_select(name: &str, def: &Value, value: &Value) -> Result<Value, String> {
    let options: Vec<&str> = def["options"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    match value.as_str() {
        Some(choice) if options.is_empty() || options.contains(&choice) => Ok(value.clone()),
        Some(choice) => Err(format!(
            "'{name}' must be one of [{}], got '{choice}'",
            options.join(", ")
        )),
        None => Err(format!(
            "'{name}' must be one of [{}], got {value}",
            options.join(", ")
        )),
    }
}

fn check_boolean(name: &str, value: &Value) -> Result<Value, String> {
    match value {
        Value::Bool(_) => Ok(value.clone()),
        Value::String(s) if s.trim().eq_ignore_ascii_case("true") => Ok(Value::Bool(true)),
        Value::String(s) if s.trim().eq_ignore_ascii_case("false") => Ok(Value::Bool(false)),
        _ => Err(format!("'{name}' must be true or false, got {value}")),
    }
}
