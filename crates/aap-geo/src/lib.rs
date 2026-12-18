//! Shared WGS84 geometry for the Aerial Analytics Platform.
//!
//! One tested implementation of the spatial helpers the core app
//! (`src-tauri`) and the Rust plugins (Modules 4–8) used to copy:
//!
//! - [`projection`]: the local equirectangular frame (`111 320 m` per degree
//!   of latitude, `· cos(lat)` per degree of longitude), offsets, distances
//!   and rotation about a centre.
//! - [`bounds`]: `[min_lon, min_lat, max_lon, max_lat]` boxes and their size
//!   on the ground.
//! - [`footprint`]: the north-up footprint of a nadir photo from its GPS
//!   centre, pixel size and GSD (or altitude). The core computes it once and
//!   sends it to plugins as `target.metadata.bounds`.
//! - [`raster`]: pixel ↔ lon/lat mapping over a north-up box.
//! - [`polygon`]: ray casting and pixel masks for polygons with holes.
//! - [`geojson`]: parsing GeoJSON polygons, the payload AOI and the
//!   `image_bounds` parameter.
//! - [`resolve`]: the one order every plugin uses to pick a photo's bounds.
//!
//! Everything here is pure: no I/O, no global state.

#![warn(missing_docs)]

pub mod bounds;
pub mod footprint;
pub mod geojson;
pub mod polygon;
pub mod projection;
pub mod raster;
pub mod resolve;

pub use bounds::{
    bounds_around, bounds_center, bounds_of_positions, bounds_valid, ground_size_m, Bounds,
};
pub use footprint::{
    photo_bounds, photo_ground_size_m, FootprintInput, ASSUMED_HFOV_DEG, DEFAULT_ASPECT,
};
pub use geojson::{
    aoi_bounds, aoi_polygons, aoi_ring, geometry_bounds, geometry_polygons, metadata_bounds,
    metadata_gps, parse_bounds_text, parse_bounds_value, parse_ring,
};
pub use polygon::{
    pixel_polygon_mask, point_in_polygon, point_in_polygons, point_in_ring, polygon_pixel_mask,
    polygons_pixel_mask,
};
pub use projection::{
    local_distance_m, lon_lat_to_offset_m, meters_per_degree_lon, offset_m_to_lon_lat,
    rotate_lon_lat, METERS_PER_DEGREE_LAT,
};
pub use raster::{lon_lat_to_pixel, pixel_center, pixel_centers, pixel_to_lon_lat};
pub use resolve::{footprint_from_metadata, resolve_photo_bounds, BoundsSources};

/// A `(longitude, latitude)` pair in degrees, GeoJSON order.
pub type Position = (f64, f64);
/// A closed or open ring of positions.
pub type Ring = Vec<Position>;
/// A polygon: the exterior ring first, then any holes.
pub type Polygon = Vec<Ring>;
