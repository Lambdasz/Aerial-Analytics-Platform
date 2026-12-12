//! Resolusi georeferensi spasial (terintegrasi Modul 4) dan uji *point-in-polygon* fungsional murni.
//!
//! Mendelegasikan kalkulasi GSD dan kotak batas WGS84 kepada `rgb_vegetation`,
//! dilengkapi *ray-casting* fungsional murni melalui iterator `zip` + `cycle` + `fold`.

use serde_json::Value;

use crate::models::{GeoBounds, GeoPoint, PluginError, RasterExtent, Result, ASSUMED_HFOV_DEG};
use crate::utils::{cartesian, parse_bounds_override};

/// Menghitung [`GeoBounds`] dari geometri GeoJSON Polygon melalui `rgb_vegetation::calculate_bounds_from_geometry`.
///
/// # Arguments
/// * `geometry` - Objek geometri GeoJSON.
///
/// # Returns
/// [`GeoBounds`] `[min_lon, min_lat, max_lon, max_lat]`.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika struktur koordinat poligon tidak valid.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::domain::bounds_from_geometry;
/// use vegetation_condition::models::GeoBounds;
///
/// let geom = json!({ "type": "Polygon", "coordinates": [[[1.0, 2.0], [3.0, 0.5], [2.0, 4.0]]] });
/// assert_eq!(bounds_from_geometry(&geom)?, GeoBounds([1.0, 0.5, 3.0, 4.0]));
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn bounds_from_geometry(geometry: &Value) -> Result<GeoBounds> {
    rgb_vegetation::calculate_bounds_from_geometry(geometry)
        .map_err(PluginError::from_module4)
        .and_then(|vals| {
            if vals.len() == 4 {
                Ok(GeoBounds([vals[0], vals[1], vals[2], vals[3]]))
            } else {
                Err(PluginError::Value("Invalid bounds vector length".into()))
            }
        })
}

/// Menghitung *Ground Sample Distance* (meter/piksel) melalui `rgb_vegetation::calculate_gsd` atau `calculate_gsd_from_hfov`.
///
/// # Arguments
/// * `metadata` - Objek `target.metadata` yang memuat ketinggian terbang drone.
/// * `image_dims` - Pasangan dimensi citra `(width_px, height_px)`.
///
/// # Returns
/// `Some(gsd_m_per_px)` apabila ketinggian dan dimensi citra bernilai positif.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::domain::resolve_gsd;
///
/// let meta = json!({ "relative_altitude": 100.0, "focal_length_35mm": 24.0 });
/// assert!(resolve_gsd(&meta, (4000, 3000)).is_some());
/// ```
pub fn resolve_gsd(metadata: &Value, image_dims: (usize, usize)) -> Option<f64> {
    let (width_px, height_px) = image_dims;
    // Module 1's per-image GSD wins, so all modules share one scale.
    if let Some(gsd) = metadata["gsd_m"]
        .as_f64()
        .filter(|g| g.is_finite() && *g > 0.0)
    {
        return Some(gsd);
    }
    let altitude = metadata["relative_altitude"]
        .as_f64()
        .or_else(|| metadata["altitude"].as_f64())?;
    if !altitude.is_finite() || altitude <= 0.0 || width_px == 0 || height_px == 0 {
        return None;
    }

    let gsd = match metadata["focal_length_35mm"].as_f64() {
        Some(focal) if focal.is_finite() && focal > 0.0 => {
            rgb_vegetation::calculate_gsd(altitude, focal, width_px, height_px)
        }
        _ => rgb_vegetation::calculate_gsd_from_hfov(altitude, ASSUMED_HFOV_DEG, width_px),
    };
    (gsd.is_finite() && gsd > 0.0).then_some(gsd)
}

/// Menghitung kotak batas WGS84 citra dari GPS + GSD melalui `rgb_vegetation::calculate_bounds_from_gps`.
///
/// # Arguments
/// * `metadata` - Objek `target.metadata` berisi `gps.lat`, `gps.lon`, dan ketinggian.
/// * `image_dims` - Pasangan dimensi citra `(width_px, height_px)`.
///
/// # Returns
/// `Some(GeoBounds)` apabila koordinat GPS dan ketinggian valid.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::domain::bounds_from_gps_metadata;
///
/// let meta = json!({ "gps": { "lat": 0.0, "lon": 100.0 }, "relative_altitude": 100.0 });
/// assert!(bounds_from_gps_metadata(&meta, (4000, 3000)).is_some());
/// ```
pub fn bounds_from_gps_metadata(metadata: &Value, image_dims: (usize, usize)) -> Option<GeoBounds> {
    let gsd = resolve_gsd(metadata, image_dims)?;
    let lat = metadata["gps"]["lat"].as_f64()?;
    let lon = metadata["gps"]["lon"].as_f64()?;
    if !lat.is_finite() || !lon.is_finite() {
        return None;
    }
    let bounds =
        rgb_vegetation::calculate_bounds_from_gps(lat, lon, gsd, image_dims.0, image_dims.1);
    if bounds.len() == 4 && bounds.iter().all(|v| v.is_finite()) {
        Some(GeoBounds([bounds[0], bounds[1], bounds[2], bounds[3]]))
    } else {
        None
    }
}

/// Mengekstrak batas georeferensi dari objek AOI (poligon GeoJSON maupun larik bbox 4 angka).
///
/// # Arguments
/// * `payload` - Referensi objek payload eksekusi.
///
/// # Returns
/// `Some(GeoBounds)` apabila AOI valid tersedia pada payload.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::domain::bounds_from_aoi;
///
/// let payload = json!({ "aoi": { "geometry": { "coordinates": [1.0, 2.0, 3.0, 4.0] } } });
/// assert!(bounds_from_aoi(&payload).is_some());
/// ```
pub fn bounds_from_aoi(payload: &Value) -> Option<GeoBounds> {
    let geometry = &payload["aoi"]["geometry"];
    if let Ok(bounds) = bounds_from_geometry(geometry) {
        return Some(bounds);
    }
    let bbox = geometry["coordinates"].as_array()?;
    let values: Vec<f64> = bbox.iter().filter_map(Value::as_f64).collect();
    if values.len() == 4 && values.iter().all(|v| v.is_finite()) {
        Some(GeoBounds([values[0], values[1], values[2], values[3]]))
    } else {
        None
    }
}

/// Menentukan batas georeferensi citra: `image_bounds` override → AOI → GPS + GSD Modul 4.
///
/// # Arguments
/// * `payload` - Referensi payload eksekusi lengkap.
/// * `image_dims` - Pasangan dimensi citra `(width_px, height_px)`.
///
/// # Returns
/// `Some(GeoBounds)` jika sumber georeferensi valid ditemukan, atau `None`.
///
/// # Examples
/// ```
/// use serde_json::json;
/// use vegetation_condition::domain::resolve_bounds;
/// use vegetation_condition::models::GeoBounds;
///
/// let p = json!({ "parameters": { "image_bounds": [10.0, 20.0, 11.0, 21.0] }, "target": { "metadata": {} } });
/// assert_eq!(resolve_bounds(&p, (100, 100)), Some(GeoBounds([10.0, 20.0, 11.0, 21.0])));
/// ```
pub fn resolve_bounds(payload: &Value, image_dims: (usize, usize)) -> Option<GeoBounds> {
    parse_bounds_override(&payload["parameters"])
        .or_else(|| bounds_from_aoi(payload))
        .or_else(|| bounds_from_gps_metadata(&payload["target"]["metadata"], image_dims))
}

/// Menguji apakah satu titik koordinat berada di dalam poligon melalui *ray-casting* fungsional murni.
///
/// # Arguments
/// * `point` - Titik uji geografis [`GeoPoint`].
/// * `ring` - Irisan daftar titik simpul poligon `(lon, lat)`.
///
/// # Returns
/// `true` apabila titik terletak di dalam interior poligon.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::point_in_polygon;
/// use vegetation_condition::models::GeoPoint;
///
/// let sq = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
/// assert!(point_in_polygon(GeoPoint { lon: 1.0, lat: 1.0 }, &sq));
/// assert!(!point_in_polygon(GeoPoint { lon: 3.0, lat: 1.0 }, &sq));
/// ```
pub fn point_in_polygon(point: GeoPoint, ring: &[(f64, f64)]) -> bool {
    if ring.len() < 3 {
        return false;
    }
    ring.iter()
        .zip(ring.iter().cycle().skip(ring.len().saturating_sub(1)))
        .fold(false, |inside, (&(xi, yi), &(xj, yj))| {
            let intersects = ((yi > point.lat) != (yj > point.lat))
                && (point.lon < (xj - xi) * (point.lat - yi) / (yj - yi) + xi);
            if intersects {
                !inside
            } else {
                inside
            }
        })
}

/// Memetakan koordinat piksel 2D `(x, y)` menjadi titik tengah geografis [`GeoPoint`].
fn pixel_center_geo(extent: &RasterExtent, coord: (usize, usize)) -> GeoPoint {
    let [min_lon, min_lat, max_lon, max_lat] = extent.bounds.as_array();
    let (x, y) = coord;
    GeoPoint {
        lon: min_lon + (max_lon - min_lon) * ((x as f64 + 0.5) / extent.width as f64),
        lat: max_lat - (max_lat - min_lat) * ((y as f64 + 0.5) / extent.height as f64),
    }
}

/// Membangun mask boolean selektor piksel *row-major* di dalam poligon geografis menggunakan produk Kartesius murni.
///
/// # Arguments
/// * `extent` - Batas geografis dan dimensi citra raster ([`RasterExtent`]).
/// * `ring` - Simpul poligon `(lon, lat)` dalam koordinat WGS84.
///
/// # Returns
/// Vektor `Vec<bool>` sepanjang `width * height`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::polygon_pixel_mask;
/// use vegetation_condition::models::{GeoBounds, RasterExtent};
///
/// let extent = RasterExtent { bounds: GeoBounds([0.0, 0.0, 4.0, 4.0]), width: 4, height: 4 };
/// let ring = [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)];
/// assert_eq!(polygon_pixel_mask(&extent, &ring).iter().filter(|&&k| k).count(), 4);
/// ```
pub fn polygon_pixel_mask(extent: &RasterExtent, ring: &[(f64, f64)]) -> Vec<bool> {
    if extent.width == 0 || extent.height == 0 {
        return Vec::new();
    }
    cartesian(0..extent.height, 0..extent.width)
        .map(|(y, x)| point_in_polygon(pixel_center_geo(extent, (x, y)), ring))
        .collect()
}
