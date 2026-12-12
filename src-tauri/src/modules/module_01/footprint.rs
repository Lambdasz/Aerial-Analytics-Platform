//! # Photo footprint (Module 1)
//!
//! Each flight photo's north-up footprint `[min_lon, min_lat, max_lon,
//! max_lat]`, computed in one place from what Module 1 stores: the GPS
//! position, the pixel size and the per-image GSD ([`super::gsd`]), with the
//! height above take-off (else the GPS altitude) only as a fallback scale.
//! The formula is [`aap_geo::photo_bounds`], shared with every plugin.
//!
//! The box is derived whenever a row is read rather than stored, so it can
//! never disagree with a GSD a drone profile re-applies later. Plugins get
//! it as `target.metadata.bounds`; the frontend gets it as
//! `footprintBounds` on image records (Modules 3, 9 and 10 draw it instead
//! of computing their own).

use crate::models::Image;

/// What [`aap_geo::photo_bounds`] needs from a stored image. Pure.
pub fn footprint_input(image: &Image) -> aap_geo::FootprintInput {
    aap_geo::FootprintInput {
        lat: image.location_lat,
        lon: image.location_lon,
        width_px: image.width,
        height_px: image.height,
        gsd_m: image.gsd_m,
        altitude_m: image.relative_altitude_m.or(image.gps_altitude_m),
    }
}

/// The image's north-up footprint, or `None` without a position or a scale.
/// Pure.
pub fn footprint_for(image: &Image) -> Option<[f64; 4]> {
    aap_geo::photo_bounds(&footprint_input(image))
}

/// `image` with [`Image::footprint_bounds`] filled from its own fields. Pure.
pub fn with_footprint(image: Image) -> Image {
    let footprint_bounds = footprint_for(&image);
    Image {
        footprint_bounds,
        ..image
    }
}

#[cfg(test)]
mod tests;
