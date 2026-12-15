//! Parser murni konfigurasi pipeline, sumber masker kanopi, batas georeferensi, AOI, serta poligon plot.
//!
//! Mendukung masukan terstruktur baik dari mapping YAML (`serde_yaml` → `serde_json::Value`)
//! maupun representasi string JSON tersemat sesuai definisi `plugin.yaml`.

use std::path::PathBuf;

use serde_json::Value;

use crate::models::{
    BrowningFilter, CanopyFilterConfig, CanopyMaskSource, ConditionThresholds, GeoBounds,
    PipelineConfig, PlotRequest, PluginError, Result, YellowingFilter, DEFAULT_BROWNING_MIN_RBVI,
    DEFAULT_BROWNING_R_G_RATIO, DEFAULT_EXG_THRESHOLD, DEFAULT_GRID_SIZE, DEFAULT_MAX_BRIGHTNESS,
    DEFAULT_MIN_BRIGHTNESS, DEFAULT_MODULE4_METHOD, DEFAULT_MODULE4_THRESHOLD,
    DEFAULT_VARI_MODERATE, DEFAULT_VARI_VIGOROUS, DEFAULT_YELLOWING_HUE_MAX,
    DEFAULT_YELLOWING_HUE_MIN, DEFAULT_YELLOWING_SAT_MIN,
};

/// Membaca nilai angka berhingga `f64` dari objek parameter atau mengembalikan nilai baku.
///
/// # Arguments
/// * `parameters` - Objek parameter terurai.
/// * `key_and_fallback` - Pasangan `(nama_kunci, nilai_baku)`.
///
/// # Returns
/// Nilai `f64` berhingga atau nilai cadangan jika kunci tidak valid/kosong.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::utils::number_param;
///
/// assert_eq!(number_param(&json!({ "grid_size": "8" }), ("grid_size", 4.0)), 8.0);
/// ```
pub fn number_param(parameters: &Value, key_and_fallback: (&str, f64)) -> f64 {
    let (key, fallback) = key_and_fallback;
    match &parameters[key] {
        Value::Number(n) => n.as_f64().filter(|v| v.is_finite()).unwrap_or(fallback),
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or(fallback),
        _ => fallback,
    }
}

/// Mengurai satu titik koordinat `[lon, lat]` dari elemen array GeoJSON.
fn parse_lon_lat_point(pt: &Value) -> Option<(f64, f64)> {
    let pair = pt.as_array()?;
    Some((pair.first()?.as_f64()?, pair.get(1)?.as_f64()?))
}

/// Mengekstrak daftar titik simpul `(lon, lat)` dari irisan array koordinat GeoJSON tanpa duplikasi logika.
fn extract_lon_lat_ring(coords: &[Value]) -> Option<Vec<(f64, f64)>> {
    let points: Vec<(f64, f64)> = coords.iter().filter_map(parse_lon_lat_point).collect();
    (points.len() >= 3).then_some(points)
}

/// Menentukan ukuran grid zonasi dari `parameters["grid_size"]`: nilai positif dipakai langsung,
/// sedangkan `0` atau kosong memilih `1` (1×1) saat AOI aktif dan [`DEFAULT_GRID_SIZE`] (`4`) untuk citra penuh.
///
/// # Arguments
/// * `parameters` - Objek parameter eksekusi.
/// * `has_aoi` - `true` apabila payload menyertakan poligon AOI valid.
///
/// # Returns
/// Jumlah partisi grid per sumbu minimal `1`.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::utils::resolve_grid_size;
///
/// assert_eq!(resolve_grid_size(&json!({}), true), 1);
/// assert_eq!(resolve_grid_size(&json!({}), false), 4);
/// assert_eq!(resolve_grid_size(&json!({ "grid_size": 0 }), true), 1);
/// assert_eq!(resolve_grid_size(&json!({ "grid_size": 3 }), true), 3);
/// ```
pub fn resolve_grid_size(parameters: &Value, has_aoi: bool) -> usize {
    let raw = number_param(parameters, ("grid_size", 0.0));
    if raw >= 1.0 {
        raw as usize
    } else if has_aoi {
        1
    } else {
        DEFAULT_GRID_SIZE
    }
}

/// Mem-parsing serta memvalidasi konfigurasi hiperparameter [`PipelineConfig`] dari `parameters`.
///
/// # Arguments
/// * `parameters` - Referensi objek `parameters` pada payload eksekusi.
///
/// # Returns
/// Instans [`PipelineConfig`] tervalidasi.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] apabila `threshold_moderate > threshold_vigorous`
/// atau `yellowing_hue_min > yellowing_hue_max` (rentang terbalik akan menghasilkan 0% tanpa galat).
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::utils::parse_pipeline_config;
///
/// let cfg = parse_pipeline_config(&json!({ "grid_size": 6 }))?;
/// assert_eq!(cfg.grid_size, 6);
/// assert!(parse_pipeline_config(&json!({ "threshold_vigorous": 0.1, "threshold_moderate": 0.3 })).is_err());
/// assert!(parse_pipeline_config(&json!({ "yellowing_hue_min": 80, "yellowing_hue_max": 60 })).is_err());
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn parse_pipeline_config(parameters: &Value) -> Result<PipelineConfig> {
    let thresholds = ConditionThresholds {
        vigorous: number_param(parameters, ("threshold_vigorous", DEFAULT_VARI_VIGOROUS)),
        moderate: number_param(parameters, ("threshold_moderate", DEFAULT_VARI_MODERATE)),
    };
    if thresholds.moderate > thresholds.vigorous {
        return Err(PluginError::Value(format!(
            "threshold_moderate ({}) must not exceed threshold_vigorous ({})",
            thresholds.moderate, thresholds.vigorous
        )));
    }
    let yellowing = YellowingFilter {
        hue_min: number_param(parameters, ("yellowing_hue_min", DEFAULT_YELLOWING_HUE_MIN)),
        hue_max: number_param(parameters, ("yellowing_hue_max", DEFAULT_YELLOWING_HUE_MAX)),
        sat_min: number_param(parameters, ("yellowing_sat_min", DEFAULT_YELLOWING_SAT_MIN)),
    };
    if yellowing.hue_min > yellowing.hue_max {
        return Err(PluginError::Value(format!(
            "yellowing_hue_min ({}) must not exceed yellowing_hue_max ({})",
            yellowing.hue_min, yellowing.hue_max
        )));
    }
    Ok(PipelineConfig {
        thresholds,
        yellowing,
        browning: BrowningFilter {
            min_rbvi: number_param(parameters, ("browning_min_rbvi", DEFAULT_BROWNING_MIN_RBVI)),
            r_g_ratio: number_param(
                parameters,
                ("browning_r_g_ratio", DEFAULT_BROWNING_R_G_RATIO),
            ),
        },
        grid_size: resolve_grid_size(parameters, false),
    })
}

/// Mem-parsing sumber masker kanopi [`CanopyMaskSource`] dari objek `parameters`.
///
/// Mendukung `"auto"` (`AutoChromatic`), `"module4"` (`Module4Index`), serta `"file"` (`MaskFile`).
///
/// # Arguments
/// * `parameters` - Referensi objek `parameters`.
///
/// # Returns
/// Varian [`CanopyMaskSource`] yang tervalidasi.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika `mask_source` tidak valid, `mask_path` kosong, atau
/// (untuk `"auto"`) `min_brightness` tidak lebih kecil dari `max_brightness`: piksel kanopi harus
/// berada di antara keduanya (batas eksklusif), sehingga rentang kosong menghasilkan 0% tanpa galat.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::models::CanopyMaskSource;
/// use vegetation_condition::utils::parse_canopy_source;
///
/// let src = parse_canopy_source(&json!({ "mask_source": "module4", "module4_method": "VARI" }))?;
/// assert!(matches!(src, CanopyMaskSource::Module4Index { .. }));
/// assert!(parse_canopy_source(&json!({ "min_brightness": 0.9, "max_brightness": 0.9 })).is_err());
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn parse_canopy_source(parameters: &Value) -> Result<CanopyMaskSource> {
    let source = parameters["mask_source"].as_str().unwrap_or("auto");
    match source {
        "auto" => {
            let config = CanopyFilterConfig {
                exg_threshold: number_param(parameters, ("exg_threshold", DEFAULT_EXG_THRESHOLD)),
                min_brightness: number_param(
                    parameters,
                    ("min_brightness", DEFAULT_MIN_BRIGHTNESS),
                ),
                max_brightness: number_param(
                    parameters,
                    ("max_brightness", DEFAULT_MAX_BRIGHTNESS),
                ),
            };
            if config.min_brightness >= config.max_brightness {
                return Err(PluginError::Value(format!(
                    "min_brightness ({}) must be below max_brightness ({})",
                    config.min_brightness, config.max_brightness
                )));
            }
            Ok(CanopyMaskSource::AutoChromatic(config))
        }
        "module4" => Ok(CanopyMaskSource::Module4Index {
            method: parameters["module4_method"]
                .as_str()
                .unwrap_or(DEFAULT_MODULE4_METHOD)
                .to_string(),
            threshold: number_param(parameters, ("module4_threshold", DEFAULT_MODULE4_THRESHOLD)),
        }),
        "file" => {
            let path = parameters["mask_path"].as_str().unwrap_or("").trim();
            if path.is_empty() {
                Err(PluginError::Value(
                    "mask_source is 'file' but mask_path is empty".into(),
                ))
            } else {
                Ok(CanopyMaskSource::MaskFile(PathBuf::from(path)))
            }
        }
        other => Err(PluginError::Value(format!(
            "mask_source must be 'auto', 'module4', or 'file', got {other:?}"
        ))),
    }
}

/// Mem-parsing override eksplisit `[min_lon, min_lat, max_lon, max_lat]` dari `parameters["image_bounds"]`.
///
/// # Arguments
/// * `parameters` - Nilai objek `parameters` pada payload eksekusi.
///
/// # Returns
/// `Some(GeoBounds)` jika valid dan terurut `max > min`.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::models::GeoBounds;
/// use vegetation_condition::utils::parse_bounds_override;
///
/// let p = json!({ "image_bounds": "[115.0, 29.0, 116.0, 30.0]" });
/// assert_eq!(parse_bounds_override(&p), Some(GeoBounds([115.0, 29.0, 116.0, 30.0])));
/// ```
pub fn parse_bounds_override(parameters: &Value) -> Option<GeoBounds> {
    aap_geo::parse_bounds_value(&parameters["image_bounds"]).map(GeoBounds)
}

/// Mengekstrak cincin poligon luar AOI dalam koordinat `(lon, lat)` dari payload.
///
/// # Arguments
/// * `payload` - Referensi objek payload eksekusi.
///
/// # Returns
/// `Some(Vec<(f64, f64)>)` apabila `aoi.geometry` memuat sedikitnya 3 simpul valid.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::utils::aoi_ring;
///
/// let p = json!({ "aoi": { "geometry": { "coordinates": [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]] } } });
/// assert_eq!(aoi_ring(&p).map(|r| r.len()), Some(3));
/// ```
pub fn aoi_ring(payload: &Value) -> Option<Vec<(f64, f64)>> {
    aap_geo::aoi_ring(payload)
}

/// Mengurai serta memvalidasi satu entri objek plot pada larik JSON `plots`.
fn parse_single_plot_request(entry: (usize, &Value)) -> std::result::Result<PlotRequest, String> {
    let (index, item) = entry;
    let plot_id = item["plot_id"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("plot_{}", index + 1));
    let polygon = item["polygon"]
        .as_array()
        .ok_or_else(|| format!("plot '{plot_id}' is missing a polygon array"))?;
    let ring = extract_lon_lat_ring(polygon)
        .ok_or_else(|| format!("plot '{plot_id}' polygon needs at least 3 lon/lat pairs"))?;
    Ok(PlotRequest { plot_id, ring })
}

/// Mem-parsing parameter `plots` (array YAML/JSON atau string JSON) menjadi daftar [`PlotRequest`].
///
/// # Arguments
/// * `parameters` - Referensi objek `parameters` pada payload.
///
/// # Returns
/// Daftar [`PlotRequest`] tervalidasi atau vektor kosong bila tidak diisi.
///
/// # Errors
/// Mengembalikan pesan string galat apabila sintaks JSON rusak atau poligon berjumlah kurang dari 3 titik.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::utils::parse_plot_requests;
///
/// let p = json!({ "plots": "[{\"plot_id\":\"A\",\"polygon\":[[0,0],[1,0],[1,1]]}]" });
/// assert_eq!(parse_plot_requests(&p).map(|v| v.len()), Ok(1));
/// ```
pub fn parse_plot_requests(parameters: &Value) -> std::result::Result<Vec<PlotRequest>, String> {
    let raw = &parameters["plots"];
    let parsed = match raw {
        Value::Array(items) => Value::Array(items.clone()),
        Value::String(text) if !text.trim().is_empty() => serde_json::from_str::<Value>(text)
            .map_err(|e| format!("plots is not valid JSON: {e}"))?,
        _ => return Ok(Vec::new()),
    };
    let items = parsed
        .as_array()
        .ok_or_else(|| "plots parameter must be a JSON array".to_string())?;

    items
        .iter()
        .enumerate()
        .map(parse_single_plot_request)
        .collect()
}
