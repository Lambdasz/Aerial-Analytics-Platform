//! Pembangun dokumen GeoJSON `FeatureCollection` murni bagi lapisan zonasi grid dan plot kondisi.

use serde_json::{json, Value};

use crate::domain::cell_dominant;
use crate::models::{GridCell, PlotResult, PlotRingEntry, RasterExtent};
use crate::utils::{round6, safe_pct_round6};

/// Membangun cincin poligon tertutup GeoJSON dalam koordinat WGS84 dari satu [`GridCell`].
fn cell_ring(cell: &GridCell, extent: &RasterExtent) -> Vec<Vec<f64>> {
    let [min_lon, min_lat, max_lon, max_lat] = extent.bounds.as_array();
    let lon_at = |x: usize| min_lon + (max_lon - min_lon) * (x as f64 / extent.width as f64);
    let lat_at = |y: usize| max_lat - (max_lat - min_lat) * (y as f64 / extent.height as f64);
    [
        (lon_at(cell.x0), lat_at(cell.y0)),
        (lon_at(cell.x1), lat_at(cell.y0)),
        (lon_at(cell.x1), lat_at(cell.y1)),
        (lon_at(cell.x0), lat_at(cell.y1)),
        (lon_at(cell.x0), lat_at(cell.y0)),
    ]
    .into_iter()
    .map(|(lon, lat)| vec![lon, lat])
    .collect()
}

/// Membangun GeoJSON `FeatureCollection` dari daftar sel zonasi kondisi kanopi (Submodul M6.6).
///
/// # Arguments
/// * `cells` - Irisan daftar sel zonasi [`GridCell`].
/// * `extent` - Konteks batas geografis dan dimensi citra raster ([`RasterExtent`]).
///
/// # Returns
/// Nilai [`Value`] berformat GeoJSON `FeatureCollection`.
///
/// # Examples
/// ```
/// use vegetation_condition::models::{GeoBounds, GridCell, RasterExtent};
/// use vegetation_condition::views::zonation_geojson;
///
/// let cell = GridCell {
///     row: 0, col: 0, x0: 0, y0: 0, x1: 2, y1: 2,
///     canopy_pixels: 4, total_pixels: 4, vigorous: 1, moderate: 3, severe: 0,
/// };
/// let extent = RasterExtent { bounds: GeoBounds([0.0, 0.0, 2.0, 2.0]), width: 2, height: 2 };
/// let fc = zonation_geojson(&[cell], &extent);
/// assert_eq!(fc["features"][0]["properties"]["dominant_condition"], "moderate_stress");
/// ```
pub fn zonation_geojson(cells: &[GridCell], extent: &RasterExtent) -> Value {
    let features: Vec<Value> = cells
        .iter()
        .map(|cell| {
            let (dominant, share) = cell_dominant(cell);
            json!({
                "type": "Feature",
                "geometry": { "type": "Polygon", "coordinates": [cell_ring(cell, extent)] },
                "properties": {
                    "cell_id": format!("r{}c{}", cell.row + 1, cell.col + 1),
                    "row": cell.row,
                    "col": cell.col,
                    "total_pixels": cell.total_pixels,
                    "canopy_pixels": cell.canopy_pixels,
                    "canopy_pct": safe_pct_round6(cell.canopy_pixels, cell.total_pixels),
                    "vigorous_pct": safe_pct_round6(cell.vigorous, cell.canopy_pixels),
                    "moderate_stress_pct": safe_pct_round6(cell.moderate, cell.canopy_pixels),
                    "severe_stress_pct": safe_pct_round6(cell.severe, cell.canopy_pixels),
                    "dominant_condition": dominant,
                    "dominant_pct": round6(share),
                }
            })
        })
        .collect();
    json!({ "type": "FeatureCollection", "features": features })
}

/// Menutup cincin poligon GeoJSON secara murni apabila simpul awal dan akhir belum identik.
fn closed_geojson_ring(ring: &[(f64, f64)]) -> Vec<Vec<f64>> {
    let base: Vec<Vec<f64>> = ring.iter().map(|&(lon, lat)| vec![lon, lat]).collect();
    let needs_closing = base
        .first()
        .zip(base.last())
        .is_some_and(|(first, last)| first != last);
    if needs_closing {
        base.iter().cloned().chain(base.first().cloned()).collect()
    } else {
        base
    }
}

/// Membangun GeoJSON `FeatureCollection` hasil perbandingan kondisi antar-plot (Submodul M6.7).
///
/// # Arguments
/// * `plots` - Irisan daftar hasil evaluasi [`PlotResult`].
/// * `rings` - Irisan pasangan [`PlotRingEntry`] tiap plot dalam koordinat WGS84.
///
/// # Returns
/// Nilai [`Value`] berformat GeoJSON `FeatureCollection`.
///
/// # Examples
/// ```
/// use vegetation_condition::models::PlotResult;
/// use vegetation_condition::views::plots_geojson;
///
/// let plot = PlotResult {
///     plot_id: "P1".into(), canopy_pixels: 10, total_pixels: 12, mean_vari: 0.28,
///     vigorous_pct: 70.0, moderate_pct: 20.0, severe_pct: 10.0, dominant_condition: "vigorous".into(),
/// };
/// let fc = plots_geojson(&[plot], &[("P1".into(), vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)])]);
/// assert_eq!(fc["features"][0]["properties"]["plot_id"], "P1");
/// ```
pub fn plots_geojson(plots: &[PlotResult], rings: &[PlotRingEntry]) -> Value {
    let features: Vec<Value> = plots
        .iter()
        .map(|plot| {
            let ring = rings
                .iter()
                .find(|(id, _)| id == &plot.plot_id)
                .map(|(_, r)| r.as_slice())
                .unwrap_or(&[]);
            json!({
                "type": "Feature",
                "geometry": { "type": "Polygon", "coordinates": [closed_geojson_ring(ring)] },
                "properties": {
                    "plot_id": plot.plot_id,
                    "total_pixels": plot.total_pixels,
                    "canopy_pixels": plot.canopy_pixels,
                    "mean_vari": round6(plot.mean_vari),
                    "vigorous_pct": round6(plot.vigorous_pct),
                    "moderate_stress_pct": round6(plot.moderate_pct),
                    "severe_stress_pct": round6(plot.severe_pct),
                    "dominant_condition": plot.dominant_condition,
                }
            })
        })
        .collect();
    json!({ "type": "FeatureCollection", "features": features })
}
