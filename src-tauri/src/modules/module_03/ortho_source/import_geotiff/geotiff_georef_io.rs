//! GeoTIFF internal georeferencing extraction (ModelTiepoint, ModelPixelScale, GeoKeyDirectory).

use std::io::{Read, Seek};

use tiff::decoder::Decoder;
use tiff::tags::Tag;

use super::geotiff_struct::GeoTiffGeoreference;
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::geometry::geospatial_projection_logic::compute_wgs84_envelope_from_corners;

/// Rejects rotated GeoTIFF affine transformation matrices (`ModelTransformationTag` 34264).
fn reject_rotated_model_transform<R: Read + Seek>(
    decoder: &mut Decoder<R>,
) -> Result<(), OrthoImportError> {
    let Ok(matrix) = decoder.get_tag_f64_vec(Tag::ModelTransformationTag) else {
        return Ok(());
    };
    if matrix.len() < 16 {
        return Ok(());
    }
    let (m01, m10) = (matrix[1], matrix[4]);
    if m01.abs() > 1e-9 || m10.abs() > 1e-9 {
        return Err(OrthoImportError::RotasiTidakDidukung(m01.atan2(matrix[0])));
    }
    Ok(())
}

/// Reads ModelTiepointTag and ModelPixelScaleTag and resolves the top-left origin `(x, y, sx, sy)`.
fn read_origin_and_scale<R: Read + Seek>(
    decoder: &mut Decoder<R>,
) -> Result<(f64, f64, f64, f64), OrthoImportError> {
    let tiepoints = decoder
        .get_tag_f64_vec(Tag::ModelTiepointTag)
        .map_err(|_| {
            OrthoImportError::CrsTidakDidukung(
                "ModelTiepointTag (33922) was not found in the TIFF file".to_string(),
            )
        })?;
    if tiepoints.len() < 6 {
        return Err(OrthoImportError::FileKorup(
            "ModelTiepointTag must contain at least 6 coordinate values (I, J, K, X, Y, Z)"
                .to_string(),
        ));
    }

    let pixel_scales = decoder
        .get_tag_f64_vec(Tag::ModelPixelScaleTag)
        .map_err(|_| {
            OrthoImportError::CrsTidakDidukung(
                "ModelPixelScaleTag (33550) was not found in the TIFF file".to_string(),
            )
        })?;
    if pixel_scales.len() < 2 {
        return Err(OrthoImportError::FileKorup(
            "ModelPixelScaleTag must contain at least 2 values (ScaleX, ScaleY)".to_string(),
        ));
    }

    let (scale_x, scale_y) = (pixel_scales[0], pixel_scales[1]);
    if scale_x <= 0.0 || scale_y <= 0.0 {
        return Err(OrthoImportError::KoordinatTidakValid(format!(
            "Invalid pixel scale: ScaleX={}, ScaleY={}",
            scale_x, scale_y
        )));
    }

    let x_origin = tiepoints[3] - tiepoints[0] * scale_x;
    let y_origin = tiepoints[4] + tiepoints[1] * scale_y;
    Ok((x_origin, y_origin, scale_x, scale_y))
}

/// Extracts tiepoint coordinates, pixel scale, and GeoKey directory to compute
/// the WGS84 bounding box `[[south, west], [north, east]]`.
pub fn extract_geotiff_georeference<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
) -> Result<GeoTiffGeoreference, OrthoImportError> {
    reject_rotated_model_transform(decoder)?;
    let (x_origin, y_origin, scale_x, scale_y) = read_origin_and_scale(decoder)?;

    let geokeys_raw = decoder
        .get_tag_u16_vec(Tag::GeoKeyDirectoryTag)
        .map_err(|_| {
            OrthoImportError::CrsTidakDidukung(
                "GeoKeyDirectoryTag (34735) was not found in the TIFF file".to_string(),
            )
        })?;
    let (raster_type, crs_code) = parse_geokeys(&geokeys_raw)?;

    let half = if raster_type == 2 { 0.5 } else { 0.0 };
    let x_min = x_origin - half * scale_x;
    let x_max = x_origin + (width as f64 - half) * scale_x;
    let y_max = y_origin + half * scale_y;
    let y_min = y_origin - (height as f64 - half) * scale_y;

    let corners = [
        (x_min, y_max),
        (x_max, y_max),
        (x_min, y_min),
        (x_max, y_min),
    ];
    let bounds = compute_wgs84_envelope_from_corners(&corners, crs_code)?;
    let crs_string = format_crs_name(crs_code);

    Ok(GeoTiffGeoreference {
        crs_code,
        crs_string,
        bounds,
    })
}

/// Pure: Parses GeoKey entries from the `u16` GeoKeyDirectoryTag array.
fn parse_geokeys(keys: &[u16]) -> Result<(u16, u32), OrthoImportError> {
    if keys.len() < 4 {
        return Err(OrthoImportError::FileKorup(
            "GeoKeyDirectoryTag header is incomplete (fewer than 4 values)".to_string(),
        ));
    }

    let num_keys = keys[3] as usize;
    if keys.len() < 4 + num_keys * 4 {
        return Err(OrthoImportError::FileKorup(
            "GeoKeyDirectoryTag is truncated (key count mismatch)".to_string(),
        ));
    }

    let (raster_type, projected_crs, geographic_crs) = keys[4..4 + num_keys * 4]
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|entry| entry[1] == 0)
        .fold(
            (1u16, None::<u32>, None::<u32>),
            |(raster, proj, geo), entry| match entry[0] {
                1025 => (entry[3], proj, geo),
                2048 => (raster, proj, Some(entry[3] as u32)),
                3072 if entry[3] != 32767 => (raster, Some(entry[3] as u32), geo),
                _ => (raster, proj, geo),
            },
        );

    let crs_code = projected_crs.or(geographic_crs).ok_or_else(|| {
        OrthoImportError::CrsTidakDidukung(
            "Coordinate reference system (CRS) code was not found in GeoKeyDirectory".to_string(),
        )
    })?;
    Ok((raster_type, crs_code))
}

/// Pure: Formats a numeric EPSG code into a descriptive human-readable CRS string.
fn format_crs_name(code: u32) -> String {
    match code {
        4326 => "EPSG:4326 (WGS84 Geodetic)".to_string(),
        3857 => "EPSG:3857 (Web Mercator)".to_string(),
        32601..=32660 => format!("EPSG:{} (UTM Zone {}N)", code, code - 32600),
        32701..=32760 => format!("EPSG:{} (UTM Zone {}S)", code, code - 32700),
        other => format!("EPSG:{}", other),
    }
}
