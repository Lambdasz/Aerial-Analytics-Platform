//! Pure geospatial clipping calculations and tiled slicing geometry (zero I/O).

use super::clipper_struct::{ClipperError, PixelBBox, SliceWindow};

/// Pure: Validates polygon length, raster dimensions, and WGS84 bounds.
fn validate_bbox_inputs(
    polygon_coords: &[[f64; 2]],
    bounds: [[f64; 2]; 2],
    img_w: u32,
    img_h: u32,
) -> Result<(f64, f64, f64, f64), ClipperError> {
    if polygon_coords.len() < 3 {
        return Err(ClipperError::InvalidGeometry(
            "Polygon requires at least 3 coordinate positions".to_string(),
        ));
    }
    if img_w == 0 || img_h == 0 {
        return Err(ClipperError::InvalidGeometry(
            "Invalid image dimensions (0 pixels)".to_string(),
        ));
    }

    let (south, west, north, east) = (bounds[0][0], bounds[0][1], bounds[1][0], bounds[1][1]);
    if south >= north || west >= east {
        return Err(ClipperError::InvalidGeometry(
            "Invalid raster coordinate bounds (south >= north or west >= east)".to_string(),
        ));
    }
    Ok((south, west, north, east))
}

/// Pure: Computes `(min_lon, max_lon, min_lat, max_lat)` for a polygon coordinate slice.
fn polygon_lon_lat_extent(polygon_coords: &[[f64; 2]]) -> (f64, f64, f64, f64) {
    let init = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    polygon_coords.iter().fold(init, |acc, &[lon, lat]| {
        (
            acc.0.min(lon),
            acc.1.max(lon),
            acc.2.min(lat),
            acc.3.max(lat),
        )
    })
}

/// Pure: Converts WGS84 polygon coordinates `[[lon, lat], ...]` into raster pixel bounds.
pub fn polygon_to_pixel_bbox(
    polygon_coords: &[[f64; 2]],
    bounds: [[f64; 2]; 2],
    img_w: u32,
    img_h: u32,
    padding: u32,
) -> Result<PixelBBox, ClipperError> {
    let (south, west, north, east) = validate_bbox_inputs(polygon_coords, bounds, img_w, img_h)?;
    let (poly_min_lon, poly_max_lon, poly_min_lat, poly_max_lat) =
        polygon_lon_lat_extent(polygon_coords);

    if poly_max_lon < west || poly_min_lon > east || poly_max_lat < south || poly_min_lat > north {
        return Err(ClipperError::OutOfBounds);
    }

    let clamped_min_lon = poly_min_lon.max(west);
    let clamped_max_lon = poly_max_lon.min(east);
    let clamped_min_lat = poly_min_lat.max(south);
    let clamped_max_lat = poly_max_lat.min(north);

    let span_lon = east - west;
    let span_lat = north - south;

    let raw_col_min = ((clamped_min_lon - west) / span_lon) * img_w as f64;
    let raw_col_max = ((clamped_max_lon - west) / span_lon) * img_w as f64;
    let raw_row_min = ((north - clamped_max_lat) / span_lat) * img_h as f64;
    let raw_row_max = ((north - clamped_min_lat) / span_lat) * img_h as f64;

    const EPSILON: f64 = 1e-7;
    let pad = padding as f64;
    let col_min = ((raw_col_min + EPSILON) - pad).floor().max(0.0) as u32;
    let col_max = (((raw_col_max - EPSILON) + pad).ceil() as u32).min(img_w);
    let row_min = ((raw_row_min + EPSILON) - pad).floor().max(0.0) as u32;
    let row_max = (((raw_row_max - EPSILON) + pad).ceil() as u32).min(img_h);

    if col_min >= col_max || row_min >= row_max {
        return Err(ClipperError::OutOfBounds);
    }

    Ok(PixelBBox {
        min_col: col_min,
        min_row: row_min,
        max_col: col_max,
        max_row: row_max,
    })
}

/// Pure: Converts a [`PixelBBox`] back to WGS84 `[min_lon, min_lat, max_lon, max_lat]`.
pub fn pixel_bbox_to_wgs84_bounds(
    bbox: &PixelBBox,
    ortho_bounds: [[f64; 2]; 2],
    img_w: u32,
    img_h: u32,
) -> [f64; 4] {
    let (south, west, north, east) = (
        ortho_bounds[0][0],
        ortho_bounds[0][1],
        ortho_bounds[1][0],
        ortho_bounds[1][1],
    );
    let w = img_w.max(1) as f64;
    let h = img_h.max(1) as f64;

    let min_lon = west + (bbox.min_col as f64 / w) * (east - west);
    let max_lon = west + (bbox.max_col as f64 / w) * (east - west);
    let max_lat = north - (bbox.min_row as f64 / h) * (north - south);
    let min_lat = north - (bbox.max_row as f64 / h) * (north - south);

    [min_lon, min_lat, max_lon, max_lat]
}

/// Pure: Estimates Ground Sampling Distance (meters/pixel) from WGS84 bounds and clip dimensions.
pub fn compute_clip_gsd_m(bounds: [f64; 4], width: u32, height: u32) -> f64 {
    let pixels = (width as f64) * (height as f64);
    if pixels <= 0.0 || bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
        return 0.0;
    }
    let (width_m, height_m) = aap_geo::ground_size_m(bounds);
    (width_m * height_m / pixels).max(0.0).sqrt()
}

/// Pure: Determines target dimensions with proportional downscaling if `max_dimension` is exceeded.
pub fn bounded_dimensions(width: u32, height: u32, max_dimension: u32) -> (u32, u32, bool) {
    if max_dimension == 0 || (width <= max_dimension && height <= max_dimension) {
        return (width, height, false);
    }
    let scale = max_dimension as f64 / width.max(height) as f64;
    let new_w = ((width as f64 * scale).round() as u32).max(1);
    let new_h = ((height as f64 * scale).round() as u32).max(1);
    (new_w, new_h, true)
}

/// Pure: Sanitizes an AOI ID so it is safe to use in staging filenames.
pub(super) fn sanitize_clip_token(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(48)
        .collect();
    if cleaned.is_empty() {
        "aoi".to_string()
    } else {
        cleaned
    }
}

/// Pure: Splits a 1D pixel range `[start, end)` into `(offset, len)` windows.
fn compute_axis_slices(start: u32, end: u32, chunk: u32, step: u32) -> Vec<(u32, u32)> {
    std::iter::successors(Some(start), move |&pos| {
        let len = chunk.min(end - pos);
        (pos + len < end).then_some(pos + step)
    })
    .take_while(move |&pos| pos < end)
    .map(move |pos| (pos, chunk.min(end - pos)))
    .collect()
}

/// Pure: Splits a pixel bounding box into fixed-size slice tiles.
pub fn calculate_slices(bbox: &PixelBBox, chunk_size: u32, overlap: u32) -> Vec<SliceWindow> {
    let w = bbox.width();
    let h = bbox.height();
    if w <= 2048 && h <= 2048 {
        return vec![SliceWindow {
            slice_index: 0,
            total_slices: 1,
            col_offset: bbox.min_col,
            row_offset: bbox.min_row,
            width: w,
            height: h,
        }];
    }

    let chunk = if chunk_size == 0 { 1024 } else { chunk_size };
    let step = if chunk > overlap {
        chunk - overlap
    } else {
        chunk
    };

    let rows = compute_axis_slices(bbox.min_row, bbox.max_row, chunk, step);
    let cols = compute_axis_slices(bbox.min_col, bbox.max_col, chunk, step);
    let total = rows.len() * cols.len();

    rows.into_iter()
        .flat_map(|(row_offset, height)| {
            cols.iter()
                .map(move |&(col_offset, width)| (row_offset, height, col_offset, width))
        })
        .enumerate()
        .map(
            |(slice_index, (row_offset, height, col_offset, width))| SliceWindow {
                slice_index,
                total_slices: total,
                col_offset,
                row_offset,
                width,
                height,
            },
        )
        .collect()
}
