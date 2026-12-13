//! Pure mapping functions (zero I/O) between the `sp_result` domain and Diesel ORM rows.

use super::sp_result_feature_id_logic::get_feature_id;
use super::sp_result_orm_struct::{SpResultFeatureRow, SpResultRow};
use super::types::{
    LayerDisplayMode, LayerPayload, SpatialProperties, SpatialResult, SpatialResultSummary,
    UpdateSpatialResultPayload,
};
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ipc_handler;

/// Determines `(opacity, category)` values for synchronizing to the `layer` table.
pub fn layer_display_meta(pref: &LayerDisplayMode) -> (f64, &'static str) {
    match pref {
        LayerDisplayMode::Polygon { opacity, .. } => (*opacity, "vector"),
        LayerDisplayMode::Point { .. } | LayerDisplayMode::Line { .. } => (1.0, "vector"),
        LayerDisplayMode::ImageOverlay { opacity, .. } => (*opacity, "raster"),
    }
}

/// Builds an `SpResultRow` from a `LayerPayload` with resolved `(project_id, session_id)`.
pub fn payload_to_header_row(
    payload: &LayerPayload,
    project_id: Option<String>,
    session_id: Option<String>,
    now: &str,
) -> Result<SpResultRow, MapControllerError> {
    let display_preference = ipc_handler::serialize_json(&payload.display_preference)?;
    let extra = ipc_handler::serialize_json_or_default(&payload.extra, "{}");
    let created_at = payload.updated_at.as_deref().unwrap_or(now).to_string();

    Ok(SpResultRow {
        layer_id: payload.layer_id.clone(),
        project_id,
        session_id,
        layer_name: payload.layer_name.clone(),
        display_preference,
        feature_count: payload.spatial_results.len() as i64,
        concurrency_token: payload.concurrency_token.clone(),
        extra,
        created_at,
        updated_at: now.to_string(),
    })
}

/// Builds a list of `SpResultFeatureRow` entries from a `LayerPayload`.
pub fn payload_to_feature_rows(
    payload: &LayerPayload,
) -> Result<Vec<SpResultFeatureRow>, MapControllerError> {
    payload
        .spatial_results
        .iter()
        .enumerate()
        .map(|(idx, feat)| {
            let feat_id = get_feature_id(feat, idx);
            let scoped_id = format!("{}_{}", payload.layer_id, feat_id);
            let geometry = ipc_handler::serialize_json(&feat.geometry)?;
            let properties = ipc_handler::serialize_json(&feat.properties)?;
            let edited_fields = feat
                .edited_fields
                .as_ref()
                .and_then(|ef| ipc_handler::serialize_json(ef).ok());
            let extra = ipc_handler::serialize_json_or_default(&feat.extra, "{}");

            Ok(SpResultFeatureRow {
                id: scoped_id,
                layer_id: payload.layer_id.clone(),
                feature_index: idx as i64,
                source: feat.source.clone(),
                geometry,
                properties,
                image_url: feat.image_url.clone(),
                edited_fields,
                extra,
            })
        })
        .collect()
}

/// Converts ORM header and feature rows into a domain `LayerPayload`.
pub fn rows_to_layer_payload(
    header: SpResultRow,
    features: Vec<SpResultFeatureRow>,
) -> Result<LayerPayload, MapControllerError> {
    let display_preference: LayerDisplayMode =
        ipc_handler::deserialize_json(&header.display_preference)?;
    let extra = ipc_handler::deserialize_json_or_default(&header.extra);

    let spatial_results = features
        .into_iter()
        .filter_map(|row| {
            let geometry = ipc_handler::deserialize_json(&row.geometry).ok()?;
            let properties: SpatialProperties =
                ipc_handler::deserialize_json(&row.properties).ok()?;
            let edited_fields: Option<Vec<String>> =
                ipc_handler::deserialize_json_optional(row.edited_fields.as_deref());
            let feat_extra = ipc_handler::deserialize_json_or_default(&row.extra);

            Some(SpatialResult {
                source: row.source,
                geometry,
                properties,
                image_url: row.image_url,
                edited_fields,
                extra: feat_extra,
            })
        })
        .collect();

    Ok(LayerPayload {
        layer_id: header.layer_id,
        project_id: header.project_id,
        session_id: header.session_id,
        layer_name: header.layer_name,
        display_preference,
        spatial_results,
        updated_at: Some(header.updated_at),
        concurrency_token: header.concurrency_token,
        extra,
    })
}

/// Compact metadata extracted purely from the `sp_result.extra` JSON column.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SummaryExtraMeta {
    pub aoi_name: Option<String>,
    pub plugin_execution_id: Option<String>,
    pub metrics_count: usize,
}

/// Defensively parses the `sp_result.extra` JSON string to extract
/// `aoi_name`, `plugin_execution_id`, and the count of non-null scalar metrics.
pub fn extract_summary_extra_meta(extra_json: &str) -> SummaryExtraMeta {
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(extra_json)
    else {
        return SummaryExtraMeta::default();
    };

    let non_empty_str = |key: &str| {
        map.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    };

    let metrics_count = map
        .get("metrics")
        .and_then(serde_json::Value::as_object)
        .map(|metrics| {
            metrics
                .values()
                .filter(|v| {
                    matches!(
                        v,
                        serde_json::Value::Bool(_)
                            | serde_json::Value::Number(_)
                            | serde_json::Value::String(_)
                    )
                })
                .count()
        })
        .unwrap_or(0);

    SummaryExtraMeta {
        aoi_name: non_empty_str("aoi_name"),
        plugin_execution_id: non_empty_str("plugin_execution_id"),
        metrics_count,
    }
}

/// Counts custom fields (`custom == true`) in `display_preference.fields`.
fn count_custom_fields(pref: &LayerDisplayMode) -> usize {
    let fields = match pref {
        LayerDisplayMode::Polygon { fields, .. }
        | LayerDisplayMode::Point { fields, .. }
        | LayerDisplayMode::Line { fields, .. }
        | LayerDisplayMode::ImageOverlay { fields, .. } => fields.as_deref(),
    };

    fields
        .into_iter()
        .flatten()
        .filter(|field| field.custom)
        .count()
}

/// Applies `image_action` (`"delete"` or `"replace"`) to `display_preference`.
/// `ImageOverlay` layers are protected so they never lose their primary raster path.
fn apply_image_action(pref: &mut LayerDisplayMode, action: Option<&str>, image_path: Option<&str>) {
    let target_url = match pref {
        LayerDisplayMode::Polygon { image_url, .. }
        | LayerDisplayMode::Point { image_url, .. }
        | LayerDisplayMode::Line { image_url, .. } => image_url,
        LayerDisplayMode::ImageOverlay { .. } => return,
    };

    match action.map(str::trim) {
        Some("delete") => *target_url = None,
        Some("replace") => {
            let next_path = image_path
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            if next_path.is_some() {
                *target_url = next_path;
            }
        }
        _ => {}
    }
}

/// Converts a single `SpResultRow` header into a `SpatialResultSummary` for the UI.
pub fn row_to_summary(row: SpResultRow, has_edited_features: bool) -> SpatialResultSummary {
    let disp_pref: Result<LayerDisplayMode, _> =
        ipc_handler::deserialize_json(&row.display_preference);
    let extra_meta = extract_summary_extra_meta(&row.extra);

    let (geom_type, display_color, icon, thumbnail_url, custom_fields_count) =
        if let Ok(ref dp) = disp_pref {
            let color = match dp {
                LayerDisplayMode::Polygon { color, .. }
                | LayerDisplayMode::Point { color, .. }
                | LayerDisplayMode::Line { color, .. } => color.clone(),
                LayerDisplayMode::ImageOverlay { .. } => "#2ECC71".to_string(),
            };
            let icon_str = match dp {
                LayerDisplayMode::Point { icon, .. } => Some(icon.clone()),
                _ => None,
            };
            let gtype = match dp {
                LayerDisplayMode::Polygon { .. } => "Polygon",
                LayerDisplayMode::Point { .. } => "Point",
                LayerDisplayMode::Line { .. } => "Line",
                LayerDisplayMode::ImageOverlay { .. } => "ImageOverlay",
            };
            let thumb = match dp {
                LayerDisplayMode::Polygon { image_url, .. }
                | LayerDisplayMode::Point { image_url, .. }
                | LayerDisplayMode::Line { image_url, .. } => image_url.clone(),
                LayerDisplayMode::ImageOverlay { image_url, .. } => Some(image_url.clone()),
            };
            (
                gtype.to_string(),
                color,
                icon_str,
                thumb,
                count_custom_fields(dp),
            )
        } else {
            ("Mixed".to_string(), "#2ECC71".to_string(), None, None, 0)
        };

    SpatialResultSummary {
        id: row.layer_id,
        project_id: row.project_id,
        session_id: row.session_id,
        layer_name: row.layer_name,
        feature_count: row.feature_count.max(0) as usize,
        geom_type,
        display_color,
        icon,
        thumbnail_url,
        format_type: "sqlite".to_string(),
        is_corrupted: false,
        updated_at: Some(row.updated_at),
        has_manual_edits: has_edited_features || custom_fields_count > 0,
        concurrency_token: row.concurrency_token.unwrap_or_else(|| "token".to_string()),
        aoi_name: extra_meta.aoi_name,
        metrics_count: extra_meta.metrics_count,
        plugin_execution_id: extra_meta.plugin_execution_id,
    }
}

/// Purely applies safe changes from `UpdateSpatialResultPayload` to a `LayerPayload`.
pub fn apply_spatial_result_update(
    mut current: LayerPayload,
    payload: UpdateSpatialResultPayload,
    now: String,
) -> LayerPayload {
    if let Some(name) = payload.name {
        current.layer_name = name;
    }

    if let Some(color) = payload.display_color {
        let color_changed = match &mut current.display_preference {
            LayerDisplayMode::Polygon { color: c, .. }
            | LayerDisplayMode::Point { color: c, .. }
            | LayerDisplayMode::Line { color: c, .. } => {
                let changed = !c.eq_ignore_ascii_case(&color);
                *c = color;
                changed
            }
            LayerDisplayMode::ImageOverlay { .. } => false,
        };

        // When the user explicitly changes the layer color, remove per-feature color overrides
        // (`fill`, `stroke`, `marker-color`) so the new color applies uniformly.
        if color_changed {
            current.spatial_results.iter_mut().for_each(|feat| {
                if let SpatialProperties::Generic(ref mut map) = feat.properties {
                    map.remove("fill");
                    map.remove("stroke");
                    map.remove("marker-color");
                }
            });
        }
    }

    if let Some(icon) = payload.icon {
        if let LayerDisplayMode::Point { icon: i, .. } = &mut current.display_preference {
            *i = icon;
        }
    }

    apply_image_action(
        &mut current.display_preference,
        payload.image_action.as_deref(),
        payload.image_path.as_deref(),
    );

    if let Some(fields) = payload.fields {
        match &mut current.display_preference {
            LayerDisplayMode::Polygon { fields: f, .. }
            | LayerDisplayMode::Point { fields: f, .. }
            | LayerDisplayMode::Line { fields: f, .. }
            | LayerDisplayMode::ImageOverlay { fields: f, .. } => *f = Some(fields),
        }
    }

    if let Some(edits) = payload.feature_edits {
        edits.into_iter().for_each(|edit| {
            if let Some(feat) = current.spatial_results.get_mut(edit.index) {
                let prev_edited = feat.edited_fields.clone().unwrap_or_default();
                let set_keys: Vec<String> = edit
                    .set
                    .into_iter()
                    .map(|(k, v)| {
                        if let SpatialProperties::Generic(ref mut map) = feat.properties {
                            map.insert(k.clone(), v);
                        }
                        k
                    })
                    .collect();
                let remove_keys: Vec<String> = edit
                    .remove
                    .into_iter()
                    .inspect(|k| {
                        if let SpatialProperties::Generic(ref mut map) = feat.properties {
                            map.remove(k);
                        }
                    })
                    .collect();
                let edited_list: Vec<String> = prev_edited
                    .into_iter()
                    .chain(set_keys)
                    .chain(remove_keys)
                    // Technical reason for `mut acc`: standard Rust `Iterator::fold` pattern for order-preserving deduplication.
                    .fold(Vec::new(), |mut acc, key| {
                        if !acc.contains(&key) {
                            acc.push(key);
                        }
                        acc
                    });
                feat.edited_fields = Some(edited_list);
            }
        });
    }

    current.updated_at = Some(now);
    current
}
