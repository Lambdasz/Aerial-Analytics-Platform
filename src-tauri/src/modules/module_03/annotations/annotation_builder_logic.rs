//! Pure functional logic for constructing map annotations and computing their metrics (zero I/O).
//!
//! Rust built-in note: uses `core::iter::Iterator` (`map`, `collect` into
//! `Result<Vec<_>, _>`, `sum`) and `core::slice::windows(2)` to assemble polygons and
//! compute geodesic lengths without local mutation.
//!
//! Components and functions defined in this file:
//! - `compute_annotation_metrics`: Validates WGS84 geometry and computes geodesic area/length on the backend.
//! - `create_annotation`: Deterministically constructs an `AnnotationFeature` struct with computed metrics.
//! - `recompute_annotation_metrics`: Recomputes geodesic metrics when an annotation's geometry is updated.

use super::annotation_entity_struct::AnnotationFeature;
use crate::modules::module_03::aoi::aoi_entity_struct::{Coordinate, Polygon};
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::geometry::{
    calculate_area, calculate_distance, calculate_perimeter, validate_coordinate, validate_polygon,
};
use crate::modules::module_03::photos::photo_query_logic::normalize_optional_id;
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

/// Converts a `[lon, lat]` slice into a `Coordinate` and validates WGS84 bounds.
fn vec_to_coordinate(coords: &[f64]) -> Result<Coordinate, MapControllerError> {
    if coords.len() < 2 {
        return Err(MapControllerError::InvalidGeometry(
            "Coordinate must contain at least [longitude, latitude]".to_string(),
        ));
    }
    let pt = [coords[0], coords[1]];
    validate_coordinate(pt[0], pt[1])?;
    Ok(pt)
}

/// Functionally converts an array of coordinate rings into a validated `Polygon`.
fn to_polygon(rings: &[Vec<Vec<f64>>]) -> Result<Polygon, MapControllerError> {
    let polygon: Polygon = rings
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|pt| vec_to_coordinate(pt))
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    validate_polygon(&polygon)?;
    Ok(polygon)
}

/// Validates annotation geometry and computes geodesic metrics `(area_sq_m, length_m)`.
pub fn compute_annotation_metrics(
    geometry: &SpatialGeometry,
) -> Result<(Option<f64>, Option<f64>), MapControllerError> {
    match geometry {
        SpatialGeometry::Point { coordinates } => {
            let _ = vec_to_coordinate(coordinates)?;
            Ok((None, None))
        }
        SpatialGeometry::LineString { coordinates } => {
            if coordinates.len() < 2 {
                return Err(MapControllerError::InvalidGeometry(
                    "LineString must have at least 2 coordinate points".to_string(),
                ));
            }
            let points: Vec<Coordinate> = coordinates
                .iter()
                .map(|pt| vec_to_coordinate(pt))
                .collect::<Result<Vec<_>, _>>()?;
            let total_length_m: f64 = points
                .windows(2)
                .map(|pair| calculate_distance(pair[0], pair[1]))
                .sum();
            Ok((None, Some(total_length_m)))
        }
        SpatialGeometry::Polygon { coordinates } => {
            let polygon = to_polygon(coordinates)?;
            let area = calculate_area(&polygon);
            let perimeter = calculate_perimeter(&polygon);
            Ok((Some(area), Some(perimeter)))
        }
    }
}

/// Purely constructs an annotation with WGS84 validation and backend metric calculation.
pub fn create_annotation(
    id: String,
    text: String,
    geometry: SpatialGeometry,
    created_at: String,
    project_id: Option<String>,
    session_id: Option<String>,
) -> Result<AnnotationFeature, MapControllerError> {
    let (calculated_area_sq_m, calculated_length_m) = compute_annotation_metrics(&geometry)?;
    Ok(AnnotationFeature {
        id,
        project_id: normalize_optional_id(project_id.as_deref()),
        session_id: normalize_optional_id(session_id.as_deref()),
        schema_version: 1,
        text,
        geometry,
        created_at,
        calculated_area_sq_m,
        calculated_length_m,
    })
}

/// Recomputes geodesic metrics on an existing `AnnotationFeature` entity.
pub fn recompute_annotation_metrics(
    annotation: AnnotationFeature,
) -> Result<AnnotationFeature, MapControllerError> {
    let (area, length) = compute_annotation_metrics(&annotation.geometry)?;
    Ok(AnnotationFeature {
        calculated_area_sq_m: area,
        calculated_length_m: length,
        ..annotation
    })
}
