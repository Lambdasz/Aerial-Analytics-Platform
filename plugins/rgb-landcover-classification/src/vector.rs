//! Pure contour polygon vectorization, Douglas-Peucker simplification, and WGS84 GeoJSON export.

use crate::geo::GeoReference;
use crate::types::{ClassSpec, PluginError};
use serde_json::{json, Value};
use std::collections::HashMap;

type PointI = [i32; 2];
type RingI = Vec<PointI>;
type PolygonI = Vec<RingI>;

fn remove_collinear(ring: &[PointI]) -> RingI {
    if ring.len() <= 4 {
        return ring.to_vec();
    }
    let pts = &ring[..ring.len() - 1];
    let n = pts.len();
    let kept: Vec<PointI> = (0..n)
        .filter_map(|i| {
            let prev = pts[(i + n - 1) % n];
            let curr = pts[i];
            let next = pts[(i + 1) % n];
            let dx1 = curr[0] - prev[0];
            let dy1 = curr[1] - prev[1];
            let dx2 = next[0] - curr[0];
            let dy2 = next[1] - curr[1];
            (dx1 * dy2 != dy1 * dx2).then_some(curr)
        })
        .collect();
    if kept.len() < 3 {
        return ring.to_vec();
    }
    let mut out = kept;
    out.push(out[0]);
    out
}

fn signed_area(ring: &[PointI]) -> f64 {
    if ring.len() < 4 {
        return 0.0;
    }
    let sum: i64 = ring
        .windows(2)
        .map(|w| w[0][0] as i64 * w[1][1] as i64 - w[1][0] as i64 * w[0][1] as i64)
        .sum();
    sum as f64 * 0.5
}

fn point_in_ring_i(x: f64, y: f64, ring: &[PointI]) -> bool {
    let n = ring.len().saturating_sub(1);
    if n < 3 {
        return false;
    }
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = (ring[i][0] as f64, ring[i][1] as f64);
        let (xj, yj) = (ring[j][0] as f64, ring[j][1] as f64);
        if ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / ((yj - yi) + 1e-15) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn point_line_dist_sq(pt: PointI, a: PointI, b: PointI) -> f64 {
    let dx = (b[0] - a[0]) as f64;
    let dy = (b[1] - a[1]) as f64;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-12 {
        let px = (pt[0] - a[0]) as f64;
        let py = (pt[1] - a[1]) as f64;
        return px * px + py * py;
    }
    let t = (((pt[0] - a[0]) as f64 * dx + (pt[1] - a[1]) as f64 * dy) / len_sq).clamp(0.0, 1.0);
    let proj_x = a[0] as f64 + t * dx;
    let proj_y = a[1] as f64 + t * dy;
    let ex = pt[0] as f64 - proj_x;
    let ey = pt[1] as f64 - proj_y;
    ex * ex + ey * ey
}

fn dp_simplify_open(pts: &[PointI], tol_sq: f64) -> Vec<PointI> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let first = pts[0];
    let last = pts[pts.len() - 1];
    let (max_idx, max_dist) = pts[1..pts.len() - 1]
        .iter()
        .enumerate()
        .map(|(i, &p)| (i + 1, point_line_dist_sq(p, first, last)))
        .fold((0usize, -1.0f64), |(bi, bd), (i, d)| {
            if d > bd {
                (i, d)
            } else {
                (bi, bd)
            }
        });

    if max_dist > tol_sq {
        let mut left = dp_simplify_open(&pts[..=max_idx], tol_sq);
        let right = dp_simplify_open(&pts[max_idx..], tol_sq);
        left.pop();
        left.extend(right);
        left
    } else {
        vec![first, last]
    }
}

fn simplify_closed_ring(ring: &[PointI], tolerance: f64) -> RingI {
    if tolerance <= 0.0 || ring.len() <= 5 {
        return ring.to_vec();
    }
    let pts = &ring[..ring.len() - 1];
    let p0 = pts[0];
    let (far_idx, _) = pts
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let dx = (p[0] - p0[0]) as f64;
            let dy = (p[1] - p0[1]) as f64;
            (i, dx * dx + dy * dy)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap_or((0, 0.0));
    if far_idx == 0 {
        return ring.to_vec();
    }

    let tol_sq = tolerance * tolerance;
    let half1 = dp_simplify_open(&pts[..=far_idx], tol_sq);
    let mut back_chain = pts[far_idx..].to_vec();
    back_chain.push(p0);
    let half2 = dp_simplify_open(&back_chain, tol_sq);

    let mut merged = half1;
    merged.pop();
    merged.extend(half2);
    if merged.len() < 4 {
        return ring.to_vec();
    }
    merged
}

/// Pure binary-mask contour tracer returning polygons (`[outer_ring, hole1, ...]`).
pub fn trace_mask_polygons(
    binary: &[bool],
    width: usize,
    height: usize,
    simplify_tolerance: f64,
    max_vertices_per_polygon: usize,
) -> Vec<PolygonI> {
    if width == 0 || height == 0 || !binary.iter().any(|&v| v) {
        return Vec::new();
    }

    let at = |x: isize, y: isize| -> bool {
        if x < 0 || y < 0 || x as usize >= width || y as usize >= height {
            false
        } else {
            binary[y as usize * width + x as usize]
        }
    };

    // Directed boundary edges around foreground pixels (clockwise outer, counter-clockwise holes)
    let mut adj: HashMap<PointI, Vec<PointI>> = HashMap::new();
    for y in 0..height as isize {
        for x in 0..width as isize {
            if !at(x, y) {
                continue;
            }
            let (xi, yi) = (x as i32, y as i32);
            if !at(x, y - 1) {
                adj.entry([xi, yi]).or_default().push([xi + 1, yi]);
            }
            if !at(x + 1, y) {
                adj.entry([xi + 1, yi]).or_default().push([xi + 1, yi + 1]);
            }
            if !at(x, y + 1) {
                adj.entry([xi + 1, yi + 1]).or_default().push([xi, yi + 1]);
            }
            if !at(x - 1, y) {
                adj.entry([xi, yi + 1]).or_default().push([xi, yi]);
            }
        }
    }

    let mut rings: Vec<RingI> = Vec::new();
    let mut keys: Vec<PointI> = adj.keys().copied().collect();
    keys.sort_unstable();

    for start in keys {
        while let Some(next_pt) = adj.get_mut(&start).and_then(|v| v.pop()) {
            let mut ring = vec![start, next_pt];
            let mut curr = next_pt;
            while curr != start {
                match adj.get_mut(&curr).and_then(|v| v.pop()) {
                    Some(n) => {
                        ring.push(n);
                        curr = n;
                    }
                    None => break,
                }
            }
            if ring.len() >= 4 && ring.first() == ring.last() {
                rings.push(remove_collinear(&ring));
            }
        }
    }

    let mut outers: Vec<(RingI, f64)> = Vec::new();
    let mut holes: Vec<RingI> = Vec::new();
    for ring in rings {
        let area = signed_area(&ring);
        if area > 0.0 {
            outers.push((ring, area));
        } else if area < 0.0 {
            holes.push(ring);
        }
    }

    // Assign each hole to the smallest enclosing outer ring
    let mut polygons: Vec<PolygonI> = outers.iter().map(|(r, _)| vec![r.clone()]).collect();
    for hole in holes {
        let pt = hole[0];
        let parent = outers
            .iter()
            .enumerate()
            .filter(|(_, (outer, _))| point_in_ring_i(pt[0] as f64, pt[1] as f64, outer))
            .min_by(|a, b| a.1 .1.total_cmp(&b.1 .1))
            .map(|(idx, _)| idx);
        if let Some(idx) = parent {
            polygons[idx].push(hole);
        }
    }

    polygons
        .into_iter()
        .map(|poly| {
            let mut tol = simplify_tolerance;
            let mut simplified: PolygonI = poly
                .iter()
                .map(|r| simplify_closed_ring(r, tol))
                .collect();
            while max_vertices_per_polygon > 0
                && simplified.iter().map(Vec::len).sum::<usize>() > max_vertices_per_polygon
                && tol < 64.0
            {
                tol = if tol <= 0.0 { 1.5 } else { tol * 1.5 };
                simplified = poly
                    .iter()
                    .map(|r| simplify_closed_ring(r, tol))
                    .collect();
            }
            simplified
        })
        .collect()
}

fn polygon_area_px(poly: &PolygonI) -> f64 {
    if poly.is_empty() {
        return 0.0;
    }
    let outer = signed_area(&poly[0]).abs();
    let hole_sum: f64 = poly[1..].iter().map(|h| signed_area(h).abs()).sum();
    (outer - hole_sum).max(0.0)
}

/// Pure GeoJSON FeatureCollection builder in pixel coordinates.
pub fn build_boundary_geojson(
    labels: &[u8],
    classes: &[ClassSpec],
    analysis_mask: &[bool],
    width: usize,
    height: usize,
    gsd_m_per_px: Option<f64>,
) -> Value {
    let total_px = width * height;
    let simplify_tol = if total_px > 100_000 {
        (width.max(height) as f64 / 600.0).max(1.5)
    } else {
        0.0
    };
    let min_poly_area = if total_px > 100_000 {
        ((total_px as f64 * 0.00005) as usize).max(16) as f64
    } else {
        1.0
    };
    let gsd_val = gsd_m_per_px.filter(|&g| g > 0.0 && g.is_finite());

    let features: Vec<Value> = classes
        .iter()
        .flat_map(|cls| {
            let binary: Vec<bool> = labels
                .iter()
                .zip(analysis_mask.iter())
                .map(|(&l, &m)| m && l == cls.id)
                .collect();

            trace_mask_polygons(&binary, width, height, simplify_tol, 400)
                .into_iter()
                .filter_map(move |poly| {
                    let area_px = polygon_area_px(&poly);
                    if area_px < min_poly_area {
                        return None;
                    }
                    let mut props = serde_json::Map::new();
                    props.insert("class_id".into(), json!(cls.id));
                    props.insert("class_name".into(), json!(cls.name));
                    props.insert("color".into(), json!(cls.color));
                    props.insert("area_px".into(), json!(area_px.round() as i64));
                    if let Some(g) = gsd_val {
                        let area_m2 = ((area_px * g * g) * 10_000.0).round() / 10_000.0;
                        props.insert("area_m2".into(), json!(area_m2));
                    }
                    Some(json!({
                        "type": "Feature",
                        "properties": Value::Object(props),
                        "geometry": {
                            "type": "Polygon",
                            "coordinates": poly,
                        }
                    }))
                })
        })
        .collect();

    json!({
        "type": "FeatureCollection",
        "features": features,
        "coordinate_system": "pixel",
    })
}

/// Pure coordinate transform from pixel GeoJSON to WGS84 (`EPSG:4326`).
pub fn georeference_boundary(
    boundary: &Value,
    georef: &GeoReference,
    width: usize,
    height: usize,
) -> Result<Value, PluginError> {
    if !matches!(georef.crs.as_str(), "EPSG:4326" | "WGS84") {
        return Err(PluginError::InvalidGeoReference(
            "boundary georeferencing requires WGS84/EPSG:4326".into(),
        ));
    }
    if width == 0 || height == 0 {
        return Err(PluginError::InvalidGeoReference(
            "image dimensions must be positive".into(),
        ));
    }
    let [min_lon, min_lat, max_lon, max_lat] = georef.bounds;
    let mut out = boundary.clone();

    if let Some(features) = out.get_mut("features").and_then(Value::as_array_mut) {
        for feat in features {
            if let Some(rings) = feat
                .pointer_mut("/geometry/coordinates")
                .and_then(Value::as_array_mut)
            {
                for ring in rings {
                    if let Some(pts) = ring.as_array_mut() {
                        for pt in pts {
                            if let Some(coords) = pt.as_array() {
                                if coords.len() >= 2 {
                                    let x = coords[0].as_f64().unwrap_or(0.0);
                                    let y = coords[1].as_f64().unwrap_or(0.0);
                                    let lon = ((min_lon + (x / width as f64) * (max_lon - min_lon))
                                        * 1_000_000.0)
                                        .round()
                                        / 1_000_000.0;
                                    let lat = ((max_lat - (y / height as f64) * (max_lat - min_lat))
                                        * 1_000_000.0)
                                        .round()
                                        / 1_000_000.0;
                                    *pt = json!([lon, lat]);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if let Some(obj) = out.as_object_mut() {
        obj.insert("coordinate_system".into(), json!("WGS84"));
        obj.insert("crs".into(), json!("EPSG:4326"));
    }
    Ok(out)
}
