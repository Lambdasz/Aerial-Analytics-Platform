//! Pixel ↔ lon/lat over a north-up box.
//!
//! Pixel `(x, y)` runs right and down from the top-left corner, which sits at
//! `(min_lon, max_lat)`. Coordinates are continuous: `(0, 0)` is the corner,
//! `(0.5, 0.5)` the centre of the first pixel, `(width, height)` the
//! bottom-right corner.

use crate::bounds::Bounds;
use crate::Position;

/// The position of continuous pixel coordinate `(x, y)`. Pure.
pub fn pixel_to_lon_lat(bounds: Bounds, width: usize, height: usize, x: f64, y: f64) -> Position {
    let [min_lon, min_lat, max_lon, max_lat] = bounds;
    (
        min_lon + (max_lon - min_lon) * (x / width as f64),
        max_lat - (max_lat - min_lat) * (y / height as f64),
    )
}

/// Continuous pixel coordinate `(x, y)` of a position, the inverse of
/// [`pixel_to_lon_lat`]. A flat box maps every position to `x` or `y` 0. Pure.
pub fn lon_lat_to_pixel(bounds: Bounds, width: usize, height: usize, at: Position) -> (f64, f64) {
    let [min_lon, min_lat, max_lon, max_lat] = bounds;
    let span_x = (max_lon - min_lon).max(1e-12);
    let span_y = (max_lat - min_lat).max(1e-12);
    (
        (at.0 - min_lon) / span_x * width as f64,
        (max_lat - at.1) / span_y * height as f64,
    )
}

// Referensi: OGC GeoTIFF Standard 1.1 (OGC 19-008r4, 2019, hal. 29 §7.2.1 & hal. 70-71: RasterPixelIsArea +0.5);
// Santos et al. (2023), Int. J. Appl. Earth Obs. Geoinf. 125 (hal. 4, Pers. 2-3: offset pusat piksel 0.5).
/// The position of the centre of pixel `(col, row)`. Pure.
pub fn pixel_center(
    bounds: Bounds,
    width: usize,
    height: usize,
    col: usize,
    row: usize,
) -> Position {
    pixel_to_lon_lat(bounds, width, height, col as f64 + 0.5, row as f64 + 0.5)
}

/// Every pixel centre in row-major order as `(index, lon, lat)`. Pure.
pub fn pixel_centers(
    bounds: Bounds,
    width: usize,
    height: usize,
) -> impl Iterator<Item = (usize, f64, f64)> {
    (0..height).flat_map(move |row| {
        (0..width).map(move |col| {
            let (lon, lat) = pixel_center(bounds, width, height, col, row);
            (row * width + col, lon, lat)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centers_run_row_major_from_the_north_west() {
        let centers: Vec<_> = pixel_centers([0.0, 0.0, 2.0, 2.0], 2, 2).collect();
        assert_eq!(centers[0], (0, 0.5, 1.5));
        assert_eq!(centers[1], (1, 1.5, 1.5));
        assert_eq!(centers[3], (3, 1.5, 0.5));
    }

    #[test]
    fn pixel_and_position_round_trip() {
        let b = [116.85, -1.25, 116.86, -1.24];
        let at = pixel_to_lon_lat(b, 4000, 3000, 1234.5, 987.25);
        let (x, y) = lon_lat_to_pixel(b, 4000, 3000, at);
        assert!((x - 1234.5).abs() < 1e-6 && (y - 987.25).abs() < 1e-6);
        assert_eq!(pixel_to_lon_lat(b, 4000, 3000, 0.0, 0.0), (116.85, -1.24));
    }
}
