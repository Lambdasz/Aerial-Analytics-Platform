//! Georeferenced orthomosaic clipping and tiled slicing engine for AOIs and plots.

#[allow(clippy::module_inception)]
pub mod clipper;
pub mod clipper_geometry_logic;
pub mod clipper_struct;
pub mod clipper_tiff_io;

#[cfg(test)]
pub(super) use clipper::resolve_ortho_sources_from_meta;
pub use clipper::*;
pub use clipper_geometry_logic::{
    bounded_dimensions, calculate_slices, compute_clip_gsd_m, pixel_bbox_to_wgs84_bounds,
    polygon_to_pixel_bbox,
};
pub use clipper_struct::{AoiOrthoClipResult, ClipperError, PixelBBox, SliceWindow};
pub use clipper_tiff_io::crop_raster_region;
