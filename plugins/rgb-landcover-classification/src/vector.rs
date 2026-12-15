//! Pure contour polygon vectorization, Douglas-Peucker simplification, and WGS84 GeoJSON export.

use crate::geo::GeoReference;
use crate::types::{ClassSpec, PluginError};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

type PointI = [i32; 2];
type EdgeI = (PointI, PointI);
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
    kept.iter()
        .copied()
        .chain(std::iter::once(kept[0]))
        .collect()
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
    (0..n).fold(false, |inside, i| {
        let j = if i == 0 { n - 1 } else { i - 1 };
        let (xi, yi) = (ring[i][0] as f64, ring[i][1] as f64);
        let (xj, yj) = (ring[j][0] as f64, ring[j][1] as f64);
        let crosses =
            ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / ((yj - yi) + 1e-15) + xi);
        inside ^ crosses
    })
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
        let left = dp_simplify_open(&pts[..=max_idx], tol_sq);
        let right = dp_simplify_open(&pts[max_idx..], tol_sq);
        left[..left.len() - 1]
            .iter()
            .copied()
            .chain(right)
            .collect()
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
    let back_chain: Vec<PointI> = pts[far_idx..]
        .iter()
        .copied()
        .chain(std::iter::once(p0))
        .collect();
    let half2 = dp_simplify_open(&back_chain, tol_sq);

    let merged: RingI = half1[..half1.len() - 1]
        .iter()
        .copied()
        .chain(half2)
        .collect();
    if merged.len() < 4 {
        return ring.to_vec();
    }
    merged
}

/// Pure SplitMix64 hash giving every directed edge a deterministic pseudorandom rank.
fn edge_rank(edge: EdgeI) -> (u64, EdgeI) {
    let h0 = ((edge.0[0] as u64) << 32) ^ (edge.0[1] as u32 as u64);
    let h1 = ((edge.1[0] as u64) << 32) ^ (edge.1[1] as u32 as u64);
    let z = h0.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(h1);
    let z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31), edge)
}

/// Purely traces a single cycle starting at `start` iff `start` has the unique minimum `edge_rank`
/// on that cycle. Returns `None` as soon as a lower-ranked edge is encountered.
fn trace_canonical_cycle(start: EdgeI, next_edge: &HashMap<EdgeI, EdgeI>) -> Option<RingI> {
    let start_rank = edge_rank(start);
    let traversed: Vec<EdgeI> = std::iter::successors(Some(start), |&curr| {
        let nxt = *next_edge.get(&curr)?;
        (nxt != start).then_some(nxt)
    })
    .take_while(|&e| e == start || edge_rank(e) > start_rank)
    .collect();

    let last = *traversed.last()?;
    let closes_at_start = next_edge.get(&last).copied() == Some(start);
    if !closes_at_start || traversed.len() < 4 {
        return None;
    }

    let ring: RingI = traversed
        .iter()
        .map(|&(from, _)| from)
        .chain(std::iter::once(start.0))
        .collect();
    Some(remove_collinear(&ring))
}

/// Pure recursive polygon simplification under a vertex budget.
fn simplify_polygon_to_budget(poly: &PolygonI, tol: f64, max_vertices: usize) -> PolygonI {
    let simplified: PolygonI = poly
        .iter()
        .map(|r| simplify_closed_ring(r, tol))
        .collect();
    let vertex_count: usize = simplified.iter().map(Vec::len).sum();
    if max_vertices > 0 && vertex_count > max_vertices && tol < 64.0 {
        let next_tol = if tol <= 0.0 { 1.5 } else { tol * 1.5 };
        simplify_polygon_to_budget(poly, next_tol, max_vertices)
    } else {
        simplified
    }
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
    let edges: Vec<EdgeI> = (0..height as isize)
        .flat_map(|y| {
            (0..width as isize).flat_map(move |x| {
                if !at(x, y) {
                    return Vec::new();
                }
                let (xi, yi) = (x as i32, y as i32);
                [
                    (!at(x, y - 1)).then_some(([xi, yi], [xi + 1, yi])),
                    (!at(x + 1, y)).then_some(([xi + 1, yi], [xi + 1, yi + 1])),
                    (!at(x, y + 1)).then_some(([xi + 1, yi + 1], [xi, yi + 1])),
                    (!at(x - 1, y)).then_some(([xi, yi + 1], [xi, yi])),
                ]
                .into_iter()
                .flatten()
                .collect()
            })
        })
        .collect();

    // O(E) edge membership set: each vertex on a 2D grid has at most 4 cardinal outgoing neighbors
    let edge_set: HashSet<EdgeI> = edges.iter().copied().collect();

    // Deterministic bijection: every edge maps to its unique successor (right-hand turn at saddles)
    let next_edge: HashMap<EdgeI, EdgeI> = edges
        .iter()
        .filter_map(|&edge @ (u, v)| {
            let candidates: Vec<PointI> = [
                [v[0] + 1, v[1]],
                [v[0] - 1, v[1]],
                [v[0], v[1] + 1],
                [v[0], v[1] - 1],
            ]
            .into_iter()
            .filter(|&w| edge_set.contains(&(v, w)))
            .collect();
            let next_v = match candidates.as_slice() {
                [only] => *only,
                [first, second, ..] => {
                    let dx = v[0] - u[0];
                    let dy = v[1] - u[1];
                    let right_dir = (-dy, dx);
                    if (first[0] - v[0], first[1] - v[1]) == right_dir {
                        *first
                    } else {
                        *second
                    }
                }
                [] => return None,
            };
            Some((edge, (v, next_v)))
        })
        .collect();

    let rings: Vec<RingI> = edges
        .iter()
        .filter_map(|&start| trace_canonical_cycle(start, &next_edge))
        .collect();

    let outers: Vec<(RingI, f64)> = rings
        .iter()
        .filter_map(|ring| {
            let area = signed_area(ring);
            (area > 0.0).then(|| (ring.clone(), area))
        })
        .collect();
    let holes: Vec<RingI> = rings
        .into_iter()
        .filter(|ring| signed_area(ring) < 0.0)
        .collect();

    // Assign each hole to the smallest enclosing outer ring
    let hole_parents: Vec<(usize, RingI)> = holes
        .into_iter()
        .filter_map(|hole| {
            let pt = hole[0];
            let parent = outers
                .iter()
                .enumerate()
                .filter(|(_, (outer, _))| point_in_ring_i(pt[0] as f64, pt[1] as f64, outer))
                .min_by(|a, b| a.1 .1.total_cmp(&b.1 .1))
                .map(|(idx, _)| idx);
            parent.map(|idx| (idx, hole))
        })
        .collect();

    let polygons: Vec<PolygonI> = outers
        .into_iter()
        .enumerate()
        .map(|(idx, (outer, _))| {
            std::iter::once(outer)
                .chain(
                    hole_parents
                        .iter()
                        .filter(|(p_idx, _)| *p_idx == idx)
                        .map(|(_, h)| h.clone()),
                )
                .collect()
        })
        .collect();

    polygons
        .iter()
        .map(|poly| simplify_polygon_to_budget(poly, simplify_tolerance, max_vertices_per_polygon))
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
                    let area_m2_entry = gsd_val.map(|g| {
                        let area_m2 = ((area_px * g * g) * 10_000.0).round() / 10_000.0;
                        ("area_m2".to_string(), json!(area_m2))
                    });
                    let props: Map<String, Value> = [
                        Some(("class_id".to_string(), json!(cls.id))),
                        Some(("class_name".to_string(), json!(cls.name))),
                        Some(("color".to_string(), json!(cls.color))),
                        Some(("area_px".to_string(), json!(area_px.round() as i64))),
                        area_m2_entry,
                    ]
                    .into_iter()
                    .flatten()
                    .collect();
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
    let project_pt = |pt: &Value| -> Value {
        match pt.as_array() {
            Some(coords) if coords.len() >= 2 => {
                let x = coords[0].as_f64().unwrap_or(0.0);
                let y = coords[1].as_f64().unwrap_or(0.0);
                let lon = ((min_lon + (x / width as f64) * (max_lon - min_lon)) * 1_000_000.0)
                    .round()
                    / 1_000_000.0;
                let lat = ((max_lat - (y / height as f64) * (max_lat - min_lat)) * 1_000_000.0)
                    .round()
                    / 1_000_000.0;
                json!([lon, lat])
            }
            _ => pt.clone(),
        }
    };

    let transform_feature = |feat: &Value| -> Value {
        let Some(obj) = feat.as_object() else {
            return feat.clone();
        };
        let transformed_geom = obj.get("geometry").map(|geom| {
            let Some(g_obj) = geom.as_object() else {
                return geom.clone();
            };
            let transformed_coords = g_obj.get("coordinates").and_then(Value::as_array).map(|rings| {
                Value::Array(
                    rings
                        .iter()
                        .map(|ring| match ring.as_array() {
                            Some(pts) => Value::Array(pts.iter().map(project_pt).collect()),
                            None => ring.clone(),
                        })
                        .collect(),
                )
            });
            let new_g: Map<String, Value> = g_obj
                .iter()
                .map(|(k, v)| {
                    if k == "coordinates" {
                        (k.clone(), transformed_coords.clone().unwrap_or_else(|| v.clone()))
                    } else {
                        (k.clone(), v.clone())
                    }
                })
                .collect();
            Value::Object(new_g)
        });
        let new_f: Map<String, Value> = obj
            .iter()
            .map(|(k, v)| {
                if k == "geometry" {
                    (k.clone(), transformed_geom.clone().unwrap_or_else(|| v.clone()))
                } else {
                    (k.clone(), v.clone())
                }
            })
            .collect();
        Value::Object(new_f)
    };

    let features_val = boundary
        .get("features")
        .and_then(Value::as_array)
        .map(|feats| Value::Array(feats.iter().map(transform_feature).collect()));

    let out_obj: Map<String, Value> = boundary
        .as_object()
        .into_iter()
        .flat_map(|obj| obj.iter())
        .filter(|(k, _)| !matches!(k.as_str(), "features" | "coordinate_system" | "crs"))
        .map(|(k, v)| (k.clone(), v.clone()))
        .chain(features_val.map(|f| ("features".to_string(), f)))
        .chain([
            ("coordinate_system".to_string(), json!("WGS84")),
            ("crs".to_string(), json!("EPSG:4326")),
        ])
        .collect();

    Ok(Value::Object(out_obj))
}
