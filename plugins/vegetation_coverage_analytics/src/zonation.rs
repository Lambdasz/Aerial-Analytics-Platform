//! NxN Spatial grid zonation and GeoJSON feature collection assembly (Module 5 §4).
//!
//! Pure spatial partitioning and GeoJSON conversion.

use serde_json::{json, Value};

use crate::coverage::{area_metrics, classification_style, classify_coverage};
use crate::types::{BinaryMask, Coverage, GridCell, PluginError, Result};

// Referensi: Martinez-Casasnovas et al. (2022), Agronomy 12(1), 102 (hal. 8, 13).
// Pembagian spasial lahan menjadi sel grid NxN untuk pemetaan zona manajemen vegetasi.
/// Splits the mask into `grid_size` × `grid_size` cells and counts coverage in each.
/// When an AOI pixel selector (`keep`) is provided, the grid subdivides the
/// selector's tight pixel bounding box so even small AOIs receive a full NxN
/// zonation grid. Cell boundaries use integer arithmetic, so uneven dimensions
/// never lose pixels. Pure.
pub fn generate_zonation(
    mask: &BinaryMask,
    keep: Option<&[bool]>,
    grid_size: usize,
) -> Result<Vec<GridCell>> {
    if grid_size == 0 || grid_size > 64 {
        return Err(PluginError::Value(format!(
            "grid_size must be between 1 and 64, got {grid_size}"
        )));
    }
    if mask.width == 0 || mask.height == 0 {
        return Err(PluginError::Value("mask has no pixels".into()));
    }
    let (min_x, min_y, max_x, max_y) = match keep {
        Some(selector) => {
            let extent = selector
                .iter()
                .enumerate()
                .take(mask.width * mask.height)
                .filter(|&(_, &inside)| inside)
                .fold(
                    (mask.width, mask.height, 0usize, 0usize),
                    |(x0, y0, x1, y1), (i, _)| {
                        let x = i % mask.width;
                        let y = i / mask.width;
                        (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1))
                    },
                );
            if extent.0 < extent.2 && extent.1 < extent.3 {
                extent
            } else {
                (0, 0, mask.width, mask.height)
            }
        }
        None => (0, 0, mask.width, mask.height),
    };
    let span = |origin: usize, len: usize, part: usize, index: usize| -> (usize, usize) {
        let start = origin + index * len / part;
        let end = origin + (index + 1) * len / part;
        (start, end)
    };
    let span_w = max_x - min_x;
    let span_h = max_y - min_y;
    let cells = (0..grid_size)
        .flat_map(|row| {
            let (y0, y1) = span(min_y, span_h, grid_size, row);
            (0..grid_size).map(move |col| {
                let (x0, x1) = span(min_x, span_w, grid_size, col);
                let (total, vegetation) = (y0..y1)
                    .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                    .filter(|&(x, y)| {
                        let i = y * mask.width + x;
                        keep.is_none_or(|selector| selector.get(i).copied().unwrap_or(false))
                    })
                    .fold((0usize, 0usize), |(tot, veg), (x, y)| {
                        (tot + 1, veg + mask.at(x, y) as usize)
                    });
                GridCell {
                    row,
                    col,
                    x0,
                    y0,
                    x1,
                    y1,
                    coverage: Coverage {
                        total_pixels: total,
                        vegetation_pixels: vegetation,
                        coverage_percentage: if total == 0 {
                            0.0
                        } else {
                            (vegetation as f64 / total as f64) * 100.0
                        },
                    },
                }
            })
        })
        .collect();
    Ok(cells)
}

/// Geographic bounding rectangle `[min_lon, min_lat, max_lon, max_lat]` of one grid cell. Pure.
pub fn cell_bounds(cell: &GridCell, bounds: [f64; 4], width: usize, height: usize) -> [f64; 4] {
    let [min_lon, min_lat, max_lon, max_lat] = bounds;
    let lon_at = |x: usize| min_lon + (max_lon - min_lon) * (x as f64 / width as f64);
    let lat_at = |y: usize| max_lat - (max_lat - min_lat) * (y as f64 / height as f64);
    [
        lon_at(cell.x0),
        lat_at(cell.y1),
        lon_at(cell.x1),
        lat_at(cell.y0),
    ]
}

/// Pixel window of a cell projected into lon/lat. Pure.
pub fn cell_ring(cell: &GridCell, bounds: [f64; 4], width: usize, height: usize) -> Vec<Vec<f64>> {
    let [west, south, east, north] = cell_bounds(cell, bounds, width, height);
    let corners = [
        (west, north),
        (east, north),
        (east, south),
        (west, south),
        (west, north),
    ];
    corners.iter().map(|&(lon, lat)| vec![lon, lat]).collect()
}

// Referensi: Sutherland & Hodgman (1974), Reentrant Polygon Clipping, CACM 17(1), 32-42;
// Qatawneh et al. (2009), Am. J. Applied Sci. 6(2), 214-218 (hal. 1-2, Ref. 12 hal. 5).
// Pemotongan poligon terhadap 1 bidang setengah (4 kasus inside/outside per segmen).
/// Clips an open polygon ring against one half-plane. Pure.
fn clip_half_plane(
    points: &[(f64, f64)],
    is_inside: impl Fn((f64, f64)) -> bool,
    intersect: impl Fn((f64, f64), (f64, f64)) -> (f64, f64),
) -> Vec<(f64, f64)> {
    if points.len() < 3 {
        return Vec::new();
    }
    let prev_points = points.iter().cycle().skip(points.len() - 1);
    points
        .iter()
        .zip(prev_points)
        .flat_map(|(&curr, &prev)| match (is_inside(prev), is_inside(curr)) {
            (true, true) => vec![curr],
            (true, false) => vec![intersect(prev, curr)],
            (false, true) => vec![intersect(prev, curr), curr],
            (false, false) => Vec::new(),
        })
        .collect()
}

// Referensi: Sutherland & Hodgman (1974), CACM 17(1), 32-42 (clipping 4 batas persegi panjang);
// Qatawneh et al. (2009), Am. J. Applied Sci. 6(2), 214-218;
// Rumus luas poligon Shoelace (Gauss's area formula: twice_area = |sum(x1*y2 - x2*y1)|).
/// Clips an AOI polygon ring to an axis-aligned cell rectangle
/// `[min_lon, min_lat, max_lon, max_lat]`. Returns a closed GeoJSON ring, or
/// `None` when the intersection has no area. Pure.
pub fn clip_ring_to_rect(ring: &[(f64, f64)], rect: [f64; 4]) -> Option<Vec<Vec<f64>>> {
    let open = match ring.first().zip(ring.last()) {
        Some((first, last)) if ring.len() > 1 && first == last => &ring[..ring.len() - 1],
        _ => ring,
    };
    if open.len() < 3 {
        return None;
    }
    let [min_x, min_y, max_x, max_y] = rect;
    let clipped = clip_half_plane(
        open,
        |(x, _)| x >= min_x,
        |(x1, y1), (x2, y2)| (min_x, y1 + (min_x - x1) / (x2 - x1) * (y2 - y1)),
    );
    let clipped = clip_half_plane(
        &clipped,
        |(x, _)| x <= max_x,
        |(x1, y1), (x2, y2)| (max_x, y1 + (max_x - x1) / (x2 - x1) * (y2 - y1)),
    );
    let clipped = clip_half_plane(
        &clipped,
        |(_, y)| y >= min_y,
        |(x1, y1), (x2, y2)| (x1 + (min_y - y1) / (y2 - y1) * (x2 - x1), min_y),
    );
    let clipped = clip_half_plane(
        &clipped,
        |(_, y)| y <= max_y,
        |(x1, y1), (x2, y2)| (x1 + (max_y - y1) / (y2 - y1) * (x2 - x1), max_y),
    );
    let deduped: Vec<(f64, f64)> = clipped.into_iter().fold(Vec::new(), |acc, pt| {
        let same_as_prev = acc
            .last()
            .is_some_and(|&(px, py)| (px - pt.0).abs() < 1e-12 && (py - pt.1).abs() < 1e-12);
        if same_as_prev {
            acc
        } else {
            acc.into_iter().chain(std::iter::once(pt)).collect()
        }
    });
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

// Referensi: Butler et al. (2016), IETF RFC 7946: The GeoJSON Format (§3.1.6 Polygon, §5 BBox).
/// Zone grid as a GeoJSON FeatureCollection with per-cell attributes.
/// Cells with zero evaluated pixels (outside the AOI) are omitted, and when an
/// AOI ring is provided each cell polygon is clipped to the AOI boundary. Pure.
#[allow(clippy::too_many_arguments)]
pub fn zonation_geojson(
    cells: &[GridCell],
    bounds: [f64; 4],
    width: usize,
    height: usize,
    low_threshold: f64,
    medium_threshold: f64,
    gsd_m: Option<f64>,
    aoi: Option<&[(f64, f64)]>,
) -> Result<Value> {
    let features: Vec<Value> = cells
        .iter()
        .filter(|cell| cell.coverage.total_pixels > 0)
        .filter_map(|cell| {
            let geometry_ring = match aoi {
                Some(ring) => clip_ring_to_rect(ring, cell_bounds(cell, bounds, width, height))?,
                None => cell_ring(cell, bounds, width, height),
            };
            let class = classify_coverage(
                cell.coverage.coverage_percentage,
                low_threshold,
                medium_threshold,
            )
            .unwrap_or_else(|_| "unknown".into());
            let style = classification_style(&class);
            let (vegetation_area_sqm, total_area_sqm) = area_metrics(&cell.coverage, gsd_m);
            Some(json!({
                "type": "Feature",
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [geometry_ring]
                },
                "properties": {
                    "cell_id": format!("r{}c{}", cell.row + 1, cell.col + 1),
                    "row": cell.row,
                    "col": cell.col,
                    "total_pixels": cell.coverage.total_pixels,
                    "vegetation_pixels": cell.coverage.vegetation_pixels,
                    "coverage_percentage": round6(cell.coverage.coverage_percentage),
                    "vegetation_area_sqm": vegetation_area_sqm.map(round6),
                    "total_area_sqm": total_area_sqm.map(round6),
                    "classification": class,
                    "fill": style.fill,
                    "fill_opacity": style.fill_opacity,
                    "stroke": style.stroke,
                }
            }))
        })
        .collect();
    Ok(json!({ "type": "FeatureCollection", "features": features }))
}

/// Rounds a float to 6 decimal places for stable JSON output. Pure.
pub fn round6(value: f64) -> f64 {
    if value.is_finite() {
        (value * 1_000_000.0).round() / 1_000_000.0
    } else {
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mask_from(width: usize, height: usize, data: Vec<u8>) -> BinaryMask {
        BinaryMask {
            width,
            height,
            data,
        }
    }

    #[test]
    fn zonation_covers_every_pixel_once() {
        let mask = mask_from(7, 5, vec![1; 35]);
        let cells = generate_zonation(&mask, None, 3).unwrap();
        assert_eq!(cells.len(), 9);
        let total: usize = cells.iter().map(|c| c.coverage.total_pixels).sum();
        assert_eq!(total, 35);
        assert!(cells
            .iter()
            .all(|c| (c.coverage.coverage_percentage - 100.0).abs() < 1e-9));
    }

    #[test]
    fn zonation_rejects_bad_grid_size() {
        let mask = mask_from(4, 4, vec![0; 16]);
        assert!(generate_zonation(&mask, None, 0).is_err());
        assert!(generate_zonation(&mask, None, 65).is_err());
    }

    #[test]
    fn zonation_geojson_is_a_feature_collection() {
        let mask = mask_from(4, 4, vec![1; 16]);
        let cells = generate_zonation(&mask, None, 2).unwrap();
        let geojson = zonation_geojson(
            &cells,
            [0.0, 0.0, 4.0, 4.0],
            4,
            4,
            20.0,
            50.0,
            Some(0.5),
            None,
        )
        .unwrap();
        assert_eq!(geojson["type"], "FeatureCollection");
        let features = geojson["features"].as_array().unwrap();
        assert_eq!(features.len(), 4);
        assert_eq!(features[0]["geometry"]["type"], "Polygon");
        assert_eq!(features[0]["properties"]["coverage_percentage"], 100.0);
        assert_eq!(features[0]["properties"]["vegetation_area_sqm"], 1.0);
        assert_eq!(features[0]["properties"]["total_area_sqm"], 1.0);

        assert_eq!(features[0]["properties"]["classification"], "high");
        assert_eq!(features[0]["properties"]["fill"], "#10b981");
        assert_eq!(features[0]["properties"]["fill_opacity"], 0.4);
        assert_eq!(features[0]["properties"]["stroke"], "#059669");
    }

    #[test]
    fn zonation_geojson_clips_cells_to_triangle_aoi_and_handles_missing_gsd() {
        let mask = mask_from(4, 4, vec![1; 16]);
        let bounds = [0.0, 0.0, 4.0, 4.0];
        let triangle = [(0.0, 0.0), (4.0, 0.0), (0.0, 4.0), (0.0, 0.0)];
        let keep = aap_geo::polygon_pixel_mask(bounds, 4, 4, &[triangle.to_vec()]);
        let cells = generate_zonation(&mask, Some(&keep), 2).unwrap();
        let geojson =
            zonation_geojson(&cells, bounds, 4, 4, 20.0, 50.0, None, Some(&triangle)).unwrap();
        let features = geojson["features"].as_array().unwrap();
        // Top-right cell lies outside the triangle (lon + lat > 4), so at most 3 cells remain.
        assert_eq!(features.len(), 3);
        for feature in features {
            assert!(feature["properties"]["vegetation_area_sqm"].is_null());
            assert!(feature["properties"]["total_area_sqm"].is_null());
            let coords = feature["geometry"]["coordinates"][0].as_array().unwrap();
            // Every clipped vertex must stay inside the triangle (lon >= 0, lat >= 0, lon + lat <= 4).
            for pt in coords {
                let lon = pt[0].as_f64().unwrap();
                let lat = pt[1].as_f64().unwrap();
                assert!(lon >= -1e-9 && lat >= -1e-9 && lon + lat <= 4.0 + 1e-9);
            }
        }
    }
}
