//! Fungsi pemetaan murni (zero I/O) antara domain `sp_result` dan baris Diesel ORM.

use super::sp_result_feature_id_logic::get_feature_id;
use super::sp_result_orm_struct::{SpResultFeatureRow, SpResultRow};
use super::types::{
    LayerDisplayMode, LayerPayload, SpatialProperties, SpatialResult, SpatialResultSummary,
    UpdateSpatialResultPayload,
};
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::ipc_handler;

/// Menentukan nilai `(opacity, category)` untuk sinkronisasi ke tabel `layer`.
pub fn layer_display_meta(pref: &LayerDisplayMode) -> (f64, &'static str) {
    match pref {
        LayerDisplayMode::Polygon { opacity, .. } => (*opacity, "vector"),
        LayerDisplayMode::Point { .. } | LayerDisplayMode::Line { .. } => (1.0, "vector"),
        LayerDisplayMode::ImageOverlay { opacity, .. } => (*opacity, "raster"),
    }
}

/// Membangun baris `SpResultRow` dari `LayerPayload`.
pub fn payload_to_header_row(
    payload: &LayerPayload,
    now: &str,
) -> Result<SpResultRow, MapControllerError> {
    let display_preference = ipc_handler::serialize_json(&payload.display_preference)?;
    let extra = ipc_handler::serialize_json_or_default(&payload.extra, "{}");
    let created_at = payload.updated_at.as_deref().unwrap_or(now).to_string();

    Ok(SpResultRow {
        layer_id: payload.layer_id.clone(),
        project_id: None,
        session_id: None,
        layer_name: payload.layer_name.clone(),
        display_preference,
        feature_count: payload.spatial_results.len() as i64,
        concurrency_token: payload.concurrency_token.clone(),
        extra,
        created_at,
        updated_at: now.to_string(),
    })
}

/// Membangun daftar baris `SpResultFeatureRow` dari `LayerPayload`.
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

/// Mengonversi baris header dan baris fitur ORM menjadi domain `LayerPayload`.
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
        layer_name: header.layer_name,
        display_preference,
        spatial_results,
        updated_at: Some(header.updated_at),
        concurrency_token: header.concurrency_token,
        extra,
    })
}

/// Mengonversi satu baris header `SpResultRow` menjadi ringkasan UI `SpatialResultSummary`.
pub fn row_to_summary(row: SpResultRow) -> SpatialResultSummary {
    let disp_pref: Result<LayerDisplayMode, _> =
        ipc_handler::deserialize_json(&row.display_preference);

    let (geom_type, display_color, icon, thumbnail_url) = if let Ok(ref dp) = disp_pref {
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
        (gtype.to_string(), color, icon_str, thumb)
    } else {
        ("Mixed".to_string(), "#2ECC71".to_string(), None, None)
    };

    SpatialResultSummary {
        id: row.layer_id,
        layer_name: row.layer_name,
        feature_count: row.feature_count.max(0) as usize,
        geom_type,
        display_color,
        icon,
        thumbnail_url,
        format_type: "sqlite".to_string(),
        is_corrupted: false,
        updated_at: Some(row.updated_at),
        has_manual_edits: false,
        concurrency_token: row.concurrency_token.unwrap_or_else(|| "token".to_string()),
    }
}

/// Menerapkan perubahan aman `UpdateSpatialResultPayload` ke `LayerPayload` secara murni.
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

        // Opsi 2: Jika pengguna mengganti warna layer secara eksplisit, hapus override warna
        // per-fitur (`fill`, `stroke`, `marker-color`) agar warna baru berlaku seragam.
        if color_changed {
            for feat in &mut current.spatial_results {
                if let SpatialProperties::Generic(ref mut map) = feat.properties {
                    map.remove("fill");
                    map.remove("stroke");
                    map.remove("marker-color");
                }
            }
        }
    }

    if let Some(icon) = payload.icon {
        if let LayerDisplayMode::Point { icon: i, .. } = &mut current.display_preference {
            *i = icon;
        }
    }

    if let Some(fields) = payload.fields {
        match &mut current.display_preference {
            LayerDisplayMode::Polygon { fields: f, .. }
            | LayerDisplayMode::Point { fields: f, .. }
            | LayerDisplayMode::Line { fields: f, .. }
            | LayerDisplayMode::ImageOverlay { fields: f, .. } => *f = Some(fields),
        }
    }

    if let Some(edits) = payload.feature_edits {
        for edit in edits {
            if let Some(feat) = current.spatial_results.get_mut(edit.index) {
                let mut edited_list = feat.edited_fields.clone().unwrap_or_default();
                for (k, v) in edit.set {
                    if let SpatialProperties::Generic(ref mut map) = feat.properties {
                        map.insert(k.clone(), v);
                    }
                    if !edited_list.contains(&k) {
                        edited_list.push(k);
                    }
                }
                for k in edit.remove {
                    if let SpatialProperties::Generic(ref mut map) = feat.properties {
                        map.remove(&k);
                    }
                    if !edited_list.contains(&k) {
                        edited_list.push(k);
                    }
                }
                feat.edited_fields = Some(edited_list);
            }
        }
    }

    current.updated_at = Some(now);
    current
}
