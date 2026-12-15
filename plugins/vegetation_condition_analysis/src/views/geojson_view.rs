//! Pembangun dokumen GeoJSON `FeatureCollection` murni bagi lapisan zonasi grid dan plot kondisi.
//!
//! Mendukung pemotongan poligon *Sutherland-Hodgman* terhadap batas AOI serta atribut warna
//! *Simplestyle* (`fill`, `fill-opacity`, `stroke`, `condition_class`) per kelas kondisi dominan.

use serde_json::{json, Value};

use crate::domain::cell_dominant;
use crate::models::{GridCell, PlotResult, PlotRingEntry, RasterExtent};
use crate::utils::{round6, safe_pct_round6};

/// Properti gaya poligon *Simplestyle* GeoJSON untuk satu kelas kondisi vegetasi.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConditionStyle {
    /// Kode warna heksadesimal isian poligon (`fill`).
    pub fill: &'static str,
    /// Tingkat opasitas isian poligon (`fill-opacity`) dalam `[0.0, 1.0]`.
    pub fill_opacity: f64,
    /// Kode warna heksadesimal garis tepi poligon (`stroke`).
    pub stroke: &'static str,
}

/// Memetakan label kelas kondisi dominan ke warna *Simplestyle* bagi Map Explorer.
///
/// # Arguments
/// * `dominant` - Label kondisi (`"vigorous"`, `"moderate_stress"`, `"severe_stress"`, atau lainnya).
///
/// # Returns
/// [`ConditionStyle`] berisi warna `fill`, `fill_opacity`, dan `stroke`.
///
/// # Examples
/// ```
/// use vegetation_condition::views::condition_style;
///
/// assert_eq!(condition_style("vigorous").fill, "#10b981");
/// assert_eq!(condition_style("moderate_stress").fill, "#f59e0b");
/// assert_eq!(condition_style("severe_stress").fill, "#ef4444");
/// assert_eq!(condition_style("none").fill, "#9ca3af");
/// ```
pub fn condition_style(dominant: &str) -> ConditionStyle {
    match dominant {
        "vigorous" => ConditionStyle {
            fill: "#10b981",
            fill_opacity: 0.4,
            stroke: "#059669",
        },
        "moderate_stress" => ConditionStyle {
            fill: "#f59e0b",
            fill_opacity: 0.4,
            stroke: "#d97706",
        },
        "severe_stress" => ConditionStyle {
            fill: "#ef4444",
            fill_opacity: 0.4,
            stroke: "#dc2626",
        },
        _ => ConditionStyle {
            fill: "#9ca3af",
            fill_opacity: 0.4,
            stroke: "#6b7280",
        },
    }
}

/// Batas setengah-bidang (*half-plane*) persegi panjang pemotong pada algoritma *Sutherland-Hodgman*.
#[derive(Clone, Copy)]
enum ClipEdge {
    MinX(f64),
    MaxX(f64),
    MinY(f64),
    MaxY(f64),
}

/// Menguji apakah satu titik `(x, y)` berada di sisi dalam setengah-bidang `edge`.
fn is_inside_edge(pt: (f64, f64), edge: ClipEdge) -> bool {
    let (x, y) = pt;
    match edge {
        ClipEdge::MinX(bound) => x >= bound,
        ClipEdge::MaxX(bound) => x <= bound,
        ClipEdge::MinY(bound) => y >= bound,
        ClipEdge::MaxY(bound) => y <= bound,
    }
}

/// Menghitung titik perpotongan segmen garis `((x1, y1), (x2, y2))` dengan batas `edge`.
fn intersect_edge(segment: ((f64, f64), (f64, f64)), edge: ClipEdge) -> (f64, f64) {
    let ((x1, y1), (x2, y2)) = segment;
    match edge {
        ClipEdge::MinX(bx) | ClipEdge::MaxX(bx) => {
            let t = (bx - x1) / (x2 - x1);
            (bx, y1 + t * (y2 - y1))
        }
        ClipEdge::MinY(by) | ClipEdge::MaxY(by) => {
            let t = (by - y1) / (y2 - y1);
            (x1 + t * (x2 - x1), by)
        }
    }
}

/// Memotong cincin poligon terbuka terhadap satu batas setengah-bidang secara murni.
fn clip_half_plane(points: &[(f64, f64)], edge: ClipEdge) -> Vec<(f64, f64)> {
    if points.len() < 3 {
        return Vec::new();
    }
    let prev_points = points.iter().cycle().skip(points.len() - 1);
    points
        .iter()
        .zip(prev_points)
        .flat_map(
            |(&curr, &prev)| match (is_inside_edge(prev, edge), is_inside_edge(curr, edge)) {
                (true, true) => vec![curr],
                (true, false) => vec![intersect_edge((prev, curr), edge)],
                (false, true) => vec![intersect_edge((prev, curr), edge), curr],
                (false, false) => Vec::new(),
            },
        )
        .collect()
}

/// Menambahkan simpul poligon baru ke akumulator hanya bila berbeda dari simpul sebelumnya.
fn append_distinct_point(acc: Vec<(f64, f64)>, pt: (f64, f64)) -> Vec<(f64, f64)> {
    let same_as_prev = acc
        .last()
        .is_some_and(|&(px, py)| (px - pt.0).abs() < 1e-12 && (py - pt.1).abs() < 1e-12);
    if same_as_prev {
        acc
    } else {
        acc.into_iter().chain(std::iter::once(pt)).collect()
    }
}

/// Memotong cincin poligon AOI terhadap kotak sel `[min_lon, min_lat, max_lon, max_lat]` (*Sutherland-Hodgman*).
///
/// Mengembalikan cincin GeoJSON tertutup `Some(ring)`, atau `None` bila irisan kosong/berluas nol.
///
/// # Arguments
/// * `ring` - Simpul poligon AOI `(lon, lat)` dalam koordinat WGS84 (terbuka maupun tertutup).
/// * `rect` - Kotak batas sel `[min_lon, min_lat, max_lon, max_lat]`.
///
/// # Returns
/// `Some(Vec<Vec<f64>>)` berupa cincin poligon tertutup GeoJSON apabila irisan berluas positif.
///
/// # Examples
/// ```
/// use vegetation_condition::views::clip_ring_to_rect;
///
/// let triangle = [(0.0, 0.0), (4.0, 0.0), (0.0, 4.0)];
/// assert!(clip_ring_to_rect(&triangle, [2.0, 2.0, 4.0, 4.0]).is_none());
/// let clipped = clip_ring_to_rect(&triangle, [0.0, 0.0, 2.0, 2.0]).expect("overlap");
/// assert!(clipped.len() >= 4);
/// assert_eq!(clipped.first(), clipped.last());
/// ```
pub fn clip_ring_to_rect(ring: &[(f64, f64)], rect: [f64; 4]) -> Option<Vec<Vec<f64>>> {
    let open = match ring.first().zip(ring.last()) {
        Some((first, last)) if ring.len() > 1 && first == last => &ring[..ring.len() - 1],
        _ => ring,
    };
    if open.len() < 3 {
        return None;
    }
    let [min_x, min_y, max_x, max_y] = rect;
    let clipped = [
        ClipEdge::MinX(min_x),
        ClipEdge::MaxX(max_x),
        ClipEdge::MinY(min_y),
        ClipEdge::MaxY(max_y),
    ]
    .into_iter()
    .fold(open.to_vec(), |pts, edge| clip_half_plane(&pts, edge));

    let deduped: Vec<(f64, f64)> = clipped.into_iter().fold(Vec::new(), append_distinct_point);
    let cleaned = match deduped.first().zip(deduped.last()) {
        Some((&(fx, fy), &(lx, ly)))
            if deduped.len() > 1 && (fx - lx).abs() < 1e-12 && (fy - ly).abs() < 1e-12 =>
        {
            &deduped[..deduped.len() - 1]
        }
        _ => &deduped[..],
    };
    if cleaned.len() < 3 {
        return None;
    }
    let twice_area: f64 = cleaned
        .iter()
        .zip(cleaned.iter().cycle().skip(1))
        .map(|(&(x1, y1), &(x2, y2))| x1 * y2 - x2 * y1)
        .sum::<f64>()
        .abs();
    if twice_area <= 1e-20 {
        return None;
    }
    Some(
        cleaned
            .iter()
            .chain(cleaned.first())
            .map(|&(lon, lat)| vec![lon, lat])
            .collect(),
    )
}

/// Menghitung kotak batas geografis `[west, south, east, north]` satu [`GridCell`] pada `extent`.
fn cell_bounds(cell: &GridCell, extent: &RasterExtent) -> [f64; 4] {
    let [min_lon, min_lat, max_lon, max_lat] = extent.bounds.as_array();
    let lon_at = |x: usize| min_lon + (max_lon - min_lon) * (x as f64 / extent.width as f64);
    let lat_at = |y: usize| max_lat - (max_lat - min_lat) * (y as f64 / extent.height as f64);
    [
        lon_at(cell.x0),
        lat_at(cell.y1),
        lon_at(cell.x1),
        lat_at(cell.y0),
    ]
}

/// Membangun cincin poligon tertutup GeoJSON dalam koordinat WGS84 dari satu [`GridCell`].
fn cell_ring(cell: &GridCell, extent: &RasterExtent) -> Vec<Vec<f64>> {
    let [west, south, east, north] = cell_bounds(cell, extent);
    [
        (west, north),
        (east, north),
        (east, south),
        (west, south),
        (west, north),
    ]
    .into_iter()
    .map(|(lon, lat)| vec![lon, lat])
    .collect()
}

/// Membangun satu objek GeoJSON `Feature` untuk satu [`GridCell`] dengan pemotongan AOI opsional.
fn build_zonation_feature(
    cell: &GridCell,
    extent_and_aoi: (&RasterExtent, Option<&[(f64, f64)]>),
) -> Option<Value> {
    let (extent, aoi_ring) = extent_and_aoi;
    let geometry_ring = match aoi_ring {
        Some(ring) => clip_ring_to_rect(ring, cell_bounds(cell, extent))?,
        None => cell_ring(cell, extent),
    };
    let (dominant, share) = cell_dominant(cell);
    let style = condition_style(dominant);
    Some(json!({
        "type": "Feature",
        "geometry": { "type": "Polygon", "coordinates": [geometry_ring] },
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
            "condition_class": dominant,
            "dominant_condition": dominant,
            "dominant_pct": round6(share),
            "fill": style.fill,
            "fill-opacity": style.fill_opacity,
            "stroke": style.stroke,
        }
    }))
}

/// Membangun GeoJSON `FeatureCollection` dari daftar sel zonasi dengan pemotongan poligon AOI opsional.
///
/// Sel dengan `total_pixels == 0` dihilangkan; ketika `aoi_ring` tersedia, setiap kotak sel dipotong
/// ketat terhadap poligon AOI via [`clip_ring_to_rect`] dan irisan kosong diabaikan. Setiap fitur
/// dilengkapi properti warna *Simplestyle* (`fill`, `fill-opacity`, `stroke`) sesuai kondisi dominan.
///
/// # Arguments
/// * `cells` - Irisan daftar sel zonasi [`GridCell`].
/// * `extent_and_aoi` - Pasangan `(extent, aoi_ring_opt)`.
///
/// # Returns
/// Nilai [`Value`] berformat GeoJSON `FeatureCollection`.
///
/// # Examples
/// ```
/// use vegetation_condition::models::{GeoBounds, GridCell, RasterExtent};
/// use vegetation_condition::views::zonation_geojson_with_aoi;
///
/// let cell = GridCell {
///     row: 0, col: 0, x0: 0, y0: 0, x1: 2, y1: 2,
///     canopy_pixels: 3, total_pixels: 4, vigorous: 3, moderate: 0, severe: 0,
/// };
/// let extent = RasterExtent { bounds: GeoBounds([0.0, 0.0, 2.0, 2.0]), width: 2, height: 2 };
/// let tri = [(0.0, 0.0), (2.0, 0.0), (0.0, 2.0)];
/// let fc = zonation_geojson_with_aoi(&[cell], (&extent, Some(&tri)));
/// assert_eq!(fc["features"][0]["properties"]["fill"], "#10b981");
/// ```
pub fn zonation_geojson_with_aoi(
    cells: &[GridCell],
    extent_and_aoi: (&RasterExtent, Option<&[(f64, f64)]>),
) -> Value {
    let features: Vec<Value> = cells
        .iter()
        .filter(|cell| cell.total_pixels > 0)
        .filter_map(|cell| build_zonation_feature(cell, extent_and_aoi))
        .collect();
    json!({ "type": "FeatureCollection", "features": features })
}

/// Membangun GeoJSON `FeatureCollection` dari daftar sel zonasi kondisi kanopi tanpa pemotongan AOI (Submodul M6.6).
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
/// assert_eq!(fc["features"][0]["properties"]["fill"], "#f59e0b");
/// ```
pub fn zonation_geojson(cells: &[GridCell], extent: &RasterExtent) -> Value {
    zonation_geojson_with_aoi(cells, (extent, None))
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

/// Membangun satu objek GeoJSON `Feature` untuk satu [`PlotResult`] beserta poligon WGS84-nya.
fn build_plot_feature(plot: &PlotResult, rings: &[PlotRingEntry]) -> Value {
    let ring = rings
        .iter()
        .find(|(id, _)| id == &plot.plot_id)
        .map(|(_, r)| r.as_slice())
        .unwrap_or(&[]);
    let style = condition_style(&plot.dominant_condition);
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
            "condition_class": plot.dominant_condition,
            "dominant_condition": plot.dominant_condition,
            "fill": style.fill,
            "fill-opacity": style.fill_opacity,
            "stroke": style.stroke,
        }
    })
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
        .map(|plot| build_plot_feature(plot, rings))
        .collect();
    json!({ "type": "FeatureCollection", "features": features })
}
