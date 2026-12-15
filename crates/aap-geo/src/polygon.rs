//! Point-in-polygon (ray casting) and pixel masks.

use crate::bounds::Bounds;
use crate::raster::lon_lat_to_pixel;
use crate::{Polygon, Position, Ring};

// Referensi: Galetzka & Glauner (2012/2017), arXiv:1207.3502 (hal. 1-2: algoritma Even-Odd / Ray-Casting).
/// Ray casting: whether `point` lies inside `ring`. The ring may be open or
/// closed; fewer than 3 positions contain nothing. Pure.
///
/// ```
/// let square = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
/// assert!(aap_geo::point_in_ring((1.0, 1.0), &square));
/// assert!(!aap_geo::point_in_ring((3.0, 1.0), &square));
/// ```
pub fn point_in_ring(point: Position, ring: &[Position]) -> bool {
    if ring.len() < 3 {
        return false;
    }
    let (x, y) = point;
    let previous = ring.iter().cycle().skip(ring.len() - 1);
    ring.iter()
        .zip(previous)
        .fold(false, |inside, (&(xi, yi), &(xj, yj))| {
            let crosses = ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi);
            inside != crosses
        })
}

/// Whether `point` lies inside a polygon's exterior ring and outside its
/// holes. An empty polygon contains nothing. Pure.
pub fn point_in_polygon(point: Position, polygon: &[Ring]) -> bool {
    match polygon.split_first() {
        Some((exterior, holes)) => {
            point_in_ring(point, exterior) && !holes.iter().any(|hole| point_in_ring(point, hole))
        }
        None => false,
    }
}

/// Whether `point` lies inside any of `polygons` (a MultiPolygon). Pure.
pub fn point_in_polygons(point: Position, polygons: &[Polygon]) -> bool {
    polygons
        .iter()
        .any(|polygon| point_in_polygon(point, polygon))
}

/// Row-major mask of the pixels whose centres fall inside a polygon given in
/// *pixel* coordinates (x right, y down). Only the exterior's bounding box is
/// scanned. Pure.
pub fn pixel_polygon_mask(width: usize, height: usize, polygon_px: &[Ring]) -> Vec<bool> {
    let mut mask = vec![false; width * height];
    let Some(exterior) = polygon_px.first() else {
        return mask;
    };
    if exterior.len() < 3 || width == 0 || height == 0 {
        return mask;
    }
    let (min_x, max_x, min_y, max_y) = exterior.iter().fold(
        (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ),
        |(a, b, c, d), &(x, y)| (a.min(x), b.max(x), c.min(y), d.max(y)),
    );
    let clamp = |v: f64, limit: usize| (v.max(0.0) as usize).min(limit);
    let (x0, x1) = (clamp(min_x.floor(), width), clamp(max_x.ceil(), width));
    let (y0, y1) = (clamp(min_y.floor(), height), clamp(max_y.ceil(), height));
    for row in y0..y1 {
        for col in x0..x1 {
            let center = (col as f64 + 0.5, row as f64 + 0.5);
            mask[row * width + col] = point_in_polygon(center, polygon_px);
        }
    }
    mask
}

/// Row-major mask of the pixels of a north-up raster over `bounds` whose
/// centres fall inside a lon/lat polygon (exterior plus holes). Pure.
///
/// ```
/// let ring = vec![(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
/// let mask = aap_geo::polygon_pixel_mask([0.0, 0.0, 4.0, 4.0], 4, 4, &[ring]);
/// assert_eq!(mask.iter().filter(|&&k| k).count(), 4);
/// ```
pub fn polygon_pixel_mask(
    bounds: Bounds,
    width: usize,
    height: usize,
    polygon: &[Ring],
) -> Vec<bool> {
    let in_pixels: Polygon = polygon
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|&at| lon_lat_to_pixel(bounds, width, height, at))
                .collect()
        })
        .collect();
    pixel_polygon_mask(width, height, &in_pixels)
}

/// [`polygon_pixel_mask`] for several polygons, joined. Pure.
pub fn polygons_pixel_mask(
    bounds: Bounds,
    width: usize,
    height: usize,
    polygons: &[Polygon],
) -> Vec<bool> {
    polygons
        .iter()
        .map(|polygon| polygon_pixel_mask(bounds, width, height, polygon))
        .fold(vec![false; width * height], |mut acc, mask| {
            acc.iter_mut().zip(mask).for_each(|(a, m)| *a |= m);
            acc
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, size: f64) -> Ring {
        vec![
            (x0, y0),
            (x0 + size, y0),
            (x0 + size, y0 + size),
            (x0, y0 + size),
            (x0, y0),
        ]
    }

    #[test]
    fn rings_with_too_few_points_contain_nothing() {
        assert!(!point_in_ring((1.0, 1.0), &[(0.0, 0.0), (1.0, 1.0)]));
        assert!(!point_in_polygon((1.0, 1.0), &[]));
    }

    #[test]
    fn closed_and_open_rings_agree() {
        let closed = square(0.0, 0.0, 2.0);
        let open = &closed[..4];
        for p in [(1.0, 1.0), (3.0, 1.0), (1.9, 0.1), (-0.1, 1.0)] {
            assert_eq!(point_in_ring(p, &closed), point_in_ring(p, open));
        }
    }

    #[test]
    fn holes_are_excluded() {
        let polygon = vec![square(0.0, 0.0, 10.0), square(4.0, 4.0, 2.0)];
        assert!(point_in_polygon((1.0, 1.0), &polygon));
        assert!(!point_in_polygon((5.0, 5.0), &polygon));
        assert!(point_in_polygons(
            (5.0, 5.0),
            &[polygon, vec![square(4.5, 4.5, 1.0)]]
        ));
    }

    #[test]
    fn pixel_mask_counts_centres_and_honours_holes() {
        let bounds = [0.0, 0.0, 10.0, 10.0];
        let full = polygon_pixel_mask(bounds, 10, 10, &[square(0.0, 0.0, 10.0)]);
        assert_eq!(full.iter().filter(|&&k| k).count(), 100);
        let holed = polygon_pixel_mask(
            bounds,
            10,
            10,
            &[square(0.0, 0.0, 10.0), square(4.0, 4.0, 2.0)],
        );
        assert_eq!(holed.iter().filter(|&&k| k).count(), 96);
    }

    #[test]
    fn mask_rows_start_in_the_north() {
        // The northern half of a 2×2 raster over [0,0,2,2].
        let north = vec![(0.0, 1.0), (2.0, 1.0), (2.0, 2.0), (0.0, 2.0)];
        let mask = polygon_pixel_mask([0.0, 0.0, 2.0, 2.0], 2, 2, &[north]);
        assert_eq!(mask, vec![true, true, false, false]);
    }

    #[test]
    fn several_polygons_are_joined() {
        let bounds = [0.0, 0.0, 4.0, 4.0];
        let mask = polygons_pixel_mask(
            bounds,
            4,
            4,
            &[vec![square(0.0, 0.0, 1.0)], vec![square(3.0, 3.0, 1.0)]],
        );
        assert_eq!(mask.iter().filter(|&&k| k).count(), 2);
        assert!(mask[12] && mask[3]);
    }
}
