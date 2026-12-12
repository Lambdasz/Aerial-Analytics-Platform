#![allow(dead_code)]

//! Spatial change detection (Module 10.7) between two observation dates.

use std::path::Path;

use serde::Serialize;
use serde_json::{json, Map, Value};

use crate::models::photo_frame::rotate_lon_lat;
use crate::modules::module_10::analysis::coverage::{is_vegetation, MAX_ANALYSIS_EDGE};
use crate::modules::module_10::analysis::observations::ImageObservation;
use crate::modules::module_10::errors::SpatialChangeError;

const METERS_PER_DEGREE_LAT: f64 = 111_320.0;
const ASSUMED_HFOV_DEG: f64 = 60.0;

/// A vegetation mask over a WGS 84 rectangle, possibly turned.
#[derive(Debug, Clone, PartialEq)]
pub struct VegetationMask {
    pub width: usize,
    pub height: usize,
    /// The photo's unrotated footprint `[min_lon, min_lat, max_lon, max_lat]`:
    /// north-up, centred on the photo.
    pub bounds: [f64; 4],
    /// Degrees the picture is turned clockwise about the centre of `bounds`
    /// (the camera heading); 0 for north-up.
    pub rotation_deg: f64,
    /// Row-major, 0 = empty, 1 = vegetation.
    pub data: Vec<u8>,
}

impl VegetationMask {
    /// The same mask turned by `degrees` clockwise about its centre. Pure.
    pub fn with_rotation(self, degrees: f64) -> Self {
        let rotation_deg = if degrees.is_finite() {
            degrees.rem_euclid(360.0)
        } else {
            0.0
        };
        Self {
            rotation_deg,
            ..self
        }
    }

    fn center(&self) -> [f64; 2] {
        [
            (self.bounds[0] + self.bounds[2]) / 2.0,
            (self.bounds[1] + self.bounds[3]) / 2.0,
        ]
    }

    /// Axis-aligned box around the turned footprint. Pure.
    pub fn envelope(&self) -> [f64; 4] {
        let [min_lon, min_lat, max_lon, max_lat] = self.bounds;
        let center = self.center();
        [
            [min_lon, min_lat],
            [max_lon, min_lat],
            [max_lon, max_lat],
            [min_lon, max_lat],
        ]
        .iter()
        .map(|corner| rotate_lon_lat(*corner, center, self.rotation_deg))
        .fold(
            [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ],
            |acc, [lon, lat]| {
                [
                    acc[0].min(lon),
                    acc[1].min(lat),
                    acc[2].max(lon),
                    acc[3].max(lat),
                ]
            },
        )
    }

    /// The mask value at a map position, or `None` outside the turned
    /// footprint. Pure.
    pub fn sample(&self, lon: f64, lat: f64) -> Option<u8> {
        let [lon, lat] = rotate_lon_lat([lon, lat], self.center(), -self.rotation_deg);
        let [min_lon, min_lat, max_lon, max_lat] = self.bounds;
        let (lon_span, lat_span) = (max_lon - min_lon, max_lat - min_lat);
        if lon_span <= 0.0
            || lat_span <= 0.0
            || self.width == 0
            || self.height == 0
            || lon < min_lon
            || lon > max_lon
            || lat < min_lat
            || lat > max_lat
        {
            return None;
        }
        let sx = ((lon - min_lon) / lon_span * self.width as f64).floor() as usize;
        let sy = ((max_lat - lat) / lat_span * self.height as f64).floor() as usize;
        let x = sx.min(self.width - 1);
        let y = sy.min(self.height - 1);
        self.data.get(y * self.width + x).copied()
    }
}

/// Pixels that changed between the two masks over the shared footprint.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangeGrid {
    pub width: usize,
    pub height: usize,
    pub bounds: [f64; 4],
    pub gain: Vec<u8>,
    pub loss: Vec<u8>,
    pub gain_pixels: usize,
    pub loss_pixels: usize,
    pub total_pixels: usize,
}

/// One connected change region, polygonalised as its bounding box.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeFeature {
    pub change_type: String,
    pub pixels: usize,
    pub area_m2: f64,
    pub bbox: [f64; 4],
}

/// Spatial comparison summary returned to the UI and persisted to Map Explorer.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpatialChangeReport {
    pub before_bounds: [f64; 4],
    pub after_bounds: [f64; 4],
    pub change_bounds: [f64; 4],
    pub grid_width: usize,
    pub grid_height: usize,
    pub gain_area_m2: f64,
    pub loss_area_m2: f64,
    pub changed_fraction_percent: f64,
    pub magnitude: f64,
    pub magnitude_level: String,
    pub features: Vec<ChangeFeature>,
    pub geojson: Value,
    pub layer_id: String,
    pub layer_name: String,
    pub before_mask_source: String,
    pub after_mask_source: String,
}

/// Footprint of an observation from its GPS point and pixel size, scaled by
/// Module 1's GSD when stored, otherwise by altitude and an assumed field of
/// view. Pure.
pub fn bounds_for_observation(observation: &ImageObservation) -> Option<[f64; 4]> {
    let lat = observation.latitude?;
    let lon = observation.longitude?;
    let width = observation.width.filter(|value| *value > 0)?;
    let height = observation.height.filter(|value| *value > 0)?;

    let ground_width = match observation.gsd_m.filter(|g| g.is_finite() && *g > 0.0) {
        Some(gsd) => f64::from(width) * gsd,
        None => {
            let altitude = observation.altitude_m.filter(|value| *value > 0.0)?;
            2.0 * altitude * (ASSUMED_HFOV_DEG / 2.0).to_radians().tan()
        }
    };
    let ground_height = ground_width * (height as f64 / width as f64);
    let delta_lat = (ground_height / 2.0) / METERS_PER_DEGREE_LAT;
    let delta_lon = (ground_width / 2.0) / (METERS_PER_DEGREE_LAT * lat.to_radians().cos());
    Some([
        lon - delta_lon,
        lat - delta_lat,
        lon + delta_lon,
        lat + delta_lat,
    ])
}

/// Builds a mask from an RGB buffer over the given bounds. Pure.
pub fn mask_from_rgb(rgb: &[u8], width: usize, height: usize, bounds: [f64; 4]) -> VegetationMask {
    let data = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|pixel| u8::from(is_vegetation(pixel[0], pixel[1], pixel[2])))
        .collect();
    VegetationMask {
        width,
        height,
        bounds,
        rotation_deg: 0.0,
        data,
    }
}

/// Decodes an image into a downscaled vegetation mask. I/O edge.
pub fn mask_from_image(
    path: &Path,
    bounds: [f64; 4],
) -> Result<VegetationMask, SpatialChangeError> {
    let image = image::open(path).map_err(|source| SpatialChangeError::ReadImage {
        path: path.display().to_string(),
        source,
    })?;
    let image = if image.width() > MAX_ANALYSIS_EDGE || image.height() > MAX_ANALYSIS_EDGE {
        image.thumbnail(MAX_ANALYSIS_EDGE, MAX_ANALYSIS_EDGE)
    } else {
        image
    };
    let rgb = image.to_rgb8();
    let (width, height) = (rgb.width() as usize, rgb.height() as usize);
    if width == 0 || height == 0 {
        return Err(SpatialChangeError::EmptyImage);
    }
    Ok(mask_from_rgb(rgb.as_raw(), width, height, bounds))
}

/// Loads a plugin vegetation mask PNG over `bounds`. I/O edge.
pub fn mask_from_png(path: &Path, bounds: [f64; 4]) -> Result<VegetationMask, SpatialChangeError> {
    let image = image::open(path).map_err(|source| SpatialChangeError::ReadImage {
        path: path.display().to_string(),
        source,
    })?;
    let luma = image.to_luma8();
    let (width, height) = (luma.width() as usize, luma.height() as usize);
    if width == 0 || height == 0 {
        return Err(SpatialChangeError::EmptyImage);
    }
    let data = luma.pixels().map(|pixel| u8::from(pixel[0] > 10)).collect();
    Ok(VegetationMask {
        width,
        height,
        bounds,
        rotation_deg: 0.0,
        data,
    })
}

/// Intersection of two footprints, or `None` when they do not overlap. Pure.
pub fn intersect_bounds(left: &[f64; 4], right: &[f64; 4]) -> Option<[f64; 4]> {
    let bounds = [
        left[0].max(right[0]),
        left[1].max(right[1]),
        left[2].min(right[2]),
        left[3].min(right[3]),
    ];
    (bounds[2] > bounds[0] && bounds[3] > bounds[1]).then_some(bounds)
}

/// Nearest-neighbour resample of a mask onto `target` bounds and grid:
/// `None` for cells outside the mask's (turned) footprint. Pure.
pub fn resample_nearest(
    mask: &VegetationMask,
    target: [f64; 4],
    width: usize,
    height: usize,
) -> Vec<Option<u8>> {
    if width == 0 || height == 0 {
        return Vec::new();
    }
    (0..height)
        .flat_map(|y| {
            let lat = target[3] - (target[3] - target[1]) * ((y as f64 + 0.5) / height as f64);
            (0..width).map(move |x| {
                let lon = target[0] + (target[2] - target[0]) * ((x as f64 + 0.5) / width as f64);
                mask.sample(lon, lat)
            })
        })
        .collect()
}

/// Compares two masks over their shared footprint using functional `zip` and `fold`.
/// The grid covers the overlap of the two footprint envelopes; cells outside
/// either turned footprint are neither gain nor loss and are not counted.
/// Pure.
pub fn diff_masks(
    before: &VegetationMask,
    after: &VegetationMask,
) -> Result<ChangeGrid, SpatialChangeError> {
    let bounds = intersect_bounds(&before.envelope(), &after.envelope())
        .ok_or(SpatialChangeError::NoOverlap)?;
    let width = before.width.min(after.width).max(1);
    let height = before.height.min(after.height).max(1);
    let before_data = resample_nearest(before, bounds, width, height);
    let after_data = resample_nearest(after, bounds, width, height);

    let cells = width * height;
    let total = before_data
        .iter()
        .zip(&after_data)
        .filter(|(b, a)| b.is_some() && a.is_some())
        .count();
    if total == 0 {
        return Err(SpatialChangeError::NoOverlap);
    }
    let (gain, loss, gain_pixels, loss_pixels) = before_data.iter().zip(&after_data).fold(
        (
            Vec::with_capacity(cells),
            Vec::with_capacity(cells),
            0usize,
            0usize,
        ),
        |(mut g_vec, mut l_vec, g_cnt, l_cnt), (&b_px, &a_px)| match (b_px, a_px) {
            (Some(0), Some(1)) => {
                g_vec.push(1);
                l_vec.push(0);
                (g_vec, l_vec, g_cnt + 1, l_cnt)
            }
            (Some(1), Some(0)) => {
                g_vec.push(0);
                l_vec.push(1);
                (g_vec, l_vec, g_cnt, l_cnt + 1)
            }
            _ => {
                g_vec.push(0);
                l_vec.push(0);
                (g_vec, l_vec, g_cnt, l_cnt)
            }
        },
    );

    Ok(ChangeGrid {
        width,
        height,
        bounds,
        gain,
        loss,
        gain_pixels,
        loss_pixels,
        total_pixels: total,
    })
}

/// Area of one grid pixel in m² over the grid bounds. Pure.
pub fn pixel_area_m2(bounds: [f64; 4], width: usize, height: usize) -> f64 {
    if width == 0 || height == 0 {
        return 0.0;
    }
    let center_lat = (bounds[1] + bounds[3]) / 2.0;
    let width_m = (bounds[2] - bounds[0]) * METERS_PER_DEGREE_LAT * center_lat.to_radians().cos();
    let height_m = (bounds[3] - bounds[1]) * METERS_PER_DEGREE_LAT;
    (width_m * height_m) / (width as f64 * height as f64)
}

fn lon_at(bounds: [f64; 4], x: usize, width: usize) -> f64 {
    bounds[0] + (bounds[2] - bounds[0]) * (x as f64 / width as f64)
}

fn lat_at(bounds: [f64; 4], y: usize, height: usize) -> f64 {
    bounds[3] - (bounds[3] - bounds[1]) * (y as f64 / height as f64)
}

/// 4-neighbour connected components of one change class, filtered by area. Pure.
pub fn connected_features(
    grid: &ChangeGrid,
    class: &[u8],
    change_type: &str,
    min_area_m2: f64,
) -> Vec<ChangeFeature> {
    let (width, height) = (grid.width, grid.height);
    let pixel_area = pixel_area_m2(grid.bounds, width, height);
    let mut visited = vec![false; width * height];
    let mut features = Vec::new();

    for start in 0..width * height {
        if visited[start] || class[start] == 0 {
            continue;
        }
        let mut queue = vec![start];
        visited[start] = true;
        let (mut min_x, mut max_x, mut min_y, mut max_y) = (width, 0, height, 0);
        let mut pixels = 0usize;
        while let Some(index) = queue.pop() {
            let x = index % width;
            let y = index / width;
            pixels += 1;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            let neighbours = [
                (x.wrapping_sub(1), y),
                (x + 1, y),
                (x, y.wrapping_sub(1)),
                (x, y + 1),
            ];
            for (nx, ny) in neighbours {
                if nx >= width || ny >= height {
                    continue;
                }
                let neighbour = ny * width + nx;
                if !visited[neighbour] && class[neighbour] == 1 {
                    visited[neighbour] = true;
                    queue.push(neighbour);
                }
            }
        }
        let area_m2 = pixels as f64 * pixel_area;
        if area_m2 < min_area_m2 {
            continue;
        }
        features.push(ChangeFeature {
            change_type: change_type.to_string(),
            pixels,
            area_m2,
            bbox: [
                lon_at(grid.bounds, min_x, width),
                lat_at(grid.bounds, max_y + 1, height),
                lon_at(grid.bounds, max_x + 1, width),
                lat_at(grid.bounds, min_y, height),
            ],
        });
    }
    features
}

/// GeoJSON FeatureCollection of the change regions. Pure.
pub fn features_geojson(features: &[ChangeFeature]) -> Value {
    let items: Vec<Value> = features
        .iter()
        .map(|feature| {
            let [min_lon, min_lat, max_lon, max_lat] = feature.bbox;
            let mut properties = Map::new();
            properties.insert("change_type".into(), json!(feature.change_type));
            properties.insert("pixels".into(), json!(feature.pixels));
            properties.insert("area_m2".into(), json!(feature.area_m2.round()));
            json!({
                "type": "Feature",
                "geometry": {
                    "type": "Polygon",
                    "coordinates": [[
                        [min_lon, min_lat],
                        [max_lon, min_lat],
                        [max_lon, max_lat],
                        [min_lon, max_lat],
                        [min_lon, min_lat],
                    ]]
                },
                "properties": properties,
            })
        })
        .collect();
    json!({ "type": "FeatureCollection", "features": items })
}

/// Builds the report from two masks, the magnitude level supplied by the caller. Pure.
pub fn build_report(
    before: &VegetationMask,
    after: &VegetationMask,
    min_area_m2: f64,
    magnitude_level: String,
    layer_id: String,
    layer_name: String,
) -> Result<SpatialChangeReport, SpatialChangeError> {
    let grid = diff_masks(before, after)?;
    let pixel_area = pixel_area_m2(grid.bounds, grid.width, grid.height);
    let mut features = connected_features(&grid, &grid.gain, "gain", min_area_m2);
    features.extend(connected_features(&grid, &grid.loss, "loss", min_area_m2));

    let gain_area_m2 = grid.gain_pixels as f64 * pixel_area;
    let loss_area_m2 = grid.loss_pixels as f64 * pixel_area;
    let changed_fraction_percent = if grid.total_pixels == 0 {
        0.0
    } else {
        ((grid.gain_pixels + grid.loss_pixels) as f64 / grid.total_pixels as f64) * 100.0
    };
    let geojson = features_geojson(&features);

    Ok(SpatialChangeReport {
        before_bounds: before.envelope(),
        after_bounds: after.envelope(),
        change_bounds: grid.bounds,
        grid_width: grid.width,
        grid_height: grid.height,
        gain_area_m2,
        loss_area_m2,
        changed_fraction_percent,
        magnitude: changed_fraction_percent,
        magnitude_level,
        features,
        geojson,
        layer_id,
        layer_name,
        before_mask_source: String::new(),
        after_mask_source: String::new(),
    })
}

#[cfg(test)]
mod rotation_tests {
    use super::*;

    /// 4×4 mask over a 0.0004° box at the equator, vegetation in its top row.
    fn mask(top_row_vegetation: bool) -> VegetationMask {
        let mut data = vec![0u8; 16];
        if top_row_vegetation {
            data[..4].fill(1);
        }
        VegetationMask {
            width: 4,
            height: 4,
            bounds: [-0.0002, -0.0002, 0.0002, 0.0002],
            rotation_deg: 0.0,
            data,
        }
    }

    #[test]
    fn north_up_masks_compare_as_before() {
        let grid = diff_masks(&mask(false), &mask(true)).unwrap();
        assert_eq!(grid.total_pixels, 16);
        assert_eq!(grid.gain_pixels, 4);
        assert_eq!(grid.loss_pixels, 0);
        assert_eq!(grid.bounds, [-0.0002, -0.0002, 0.0002, 0.0002]);
    }

    #[test]
    fn a_turned_mask_samples_where_its_picture_lies() {
        // Turned a quarter clockwise, the picture's top row lies along the east edge.
        let turned = mask(true).with_rotation(90.0);
        assert_eq!(turned.sample(0.00019, 0.0), Some(1));
        assert_eq!(turned.sample(0.0, 0.00019), Some(0));
        assert_eq!(turned.sample(0.0003, 0.0), None);
    }

    #[test]
    fn cells_outside_a_turned_footprint_are_not_counted() {
        let before = mask(false);
        let after = mask(true).with_rotation(45.0);
        let grid = diff_masks(&before, &after).unwrap();
        // The grid spans the north-up box; its corners fall outside the diamond.
        assert!(grid.total_pixels < grid.width * grid.height);
        assert!(grid.gain_pixels > 0);
    }
}

#[cfg(test)]
mod footprint_tests {
    use super::*;
    use chrono::NaiveDate;
    use uuid::Uuid;

    fn observation(altitude: Option<f64>, gsd: Option<f64>) -> ImageObservation {
        let at = NaiveDate::from_ymd_opt(2026, 1, 1)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap();
        ImageObservation::new(Uuid::nil(), "a.jpg", at)
            .with_metadata(Some(0.0), Some(100.0), altitude, Some(4000), Some(3000))
            .with_gsd(gsd)
    }

    #[test]
    fn stored_gsd_sets_the_footprint_size() {
        let b = bounds_for_observation(&observation(Some(100.0), Some(0.02))).unwrap();
        let width_m = (b[2] - b[0]) * METERS_PER_DEGREE_LAT;
        let height_m = (b[3] - b[1]) * METERS_PER_DEGREE_LAT;
        assert!((width_m - 80.0).abs() < 1e-6);
        assert!((height_m - 60.0).abs() < 1e-6);
    }

    #[test]
    fn without_gsd_the_assumed_fov_is_used() {
        let b = bounds_for_observation(&observation(Some(100.0), None)).unwrap();
        let width_m = (b[2] - b[0]) * METERS_PER_DEGREE_LAT;
        assert!((width_m - 2.0 * 100.0 * 30f64.to_radians().tan()).abs() < 1e-6);
        assert!(bounds_for_observation(&observation(None, None)).is_none());
        assert!(bounds_for_observation(&observation(None, Some(0.02))).is_some());
    }
}
