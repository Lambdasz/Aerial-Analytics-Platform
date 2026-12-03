//! Berkas ini berisi logika fungsional murni pembentukan dan perhitungan metrik anotasi peta (zero I/O).
//!
//! Catatan fungsi bawaan Rust: memanfaatkan iterator `core::iter::Iterator` (`map`, `collect` ke
//! `Result<Vec<_>, _>`, `sum`) dan `core::slice::windows(2)` untuk menyusun poligon serta
//! menghitung panjang geodesik tanpa mutasi lokal.
//!
//! Komponen dan fungsi yang didefinisikan dalam berkas ini:
//! - `compute_annotation_metrics`: Memvalidasi geometri WGS84 serta menghitung luas/panjang geodesik di backend.
//! - `create_annotation`: Membentuk struct `AnnotationFeature` secara deterministik dengan metrik terhitung.
//! - `recompute_annotation_metrics`: Menghitung ulang metrik geodesik saat geometri anotasi diperbarui.

use super::annotation_entity_struct::AnnotationFeature;
use crate::modules::module_03::aoi::aoi_entity_struct::{Coordinate, Polygon};
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::geometry::{
    calculate_area, calculate_distance, calculate_perimeter, validate_coordinate, validate_polygon,
};
use crate::modules::module_03::types::geometry_type::SpatialGeometry;

/// Mengonversi slice `[lon, lat]` menjadi `Coordinate` dan memvalidasi rentang WGS84.
fn vec_to_coordinate(coords: &[f64]) -> Result<Coordinate, MapControllerError> {
    if coords.len() < 2 {
        return Err(MapControllerError::InvalidGeometry(
            "Koordinat harus memiliki minimal [longitude, latitude]".to_string(),
        ));
    }
    let pt = [coords[0], coords[1]];
    validate_coordinate(pt[0], pt[1])?;
    Ok(pt)
}

/// Mengonversi array ring koordinat menjadi `Polygon` tervalidasi secara fungsional.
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

/// Memvalidasi geometri anotasi dan menghitung metrik geodesik `(area_sq_m, length_m)`.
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
                    "LineString minimal memiliki 2 titik koordinat".to_string(),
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

/// Membentuk data anotasi secara fungsional murni dengan validasi WGS84 dan perhitungan metrik backend.
pub fn create_annotation(
    id: String,
    text: String,
    geometry: SpatialGeometry,
    created_at: String,
) -> Result<AnnotationFeature, MapControllerError> {
    let (calculated_area_sq_m, calculated_length_m) = compute_annotation_metrics(&geometry)?;
    Ok(AnnotationFeature {
        id,
        schema_version: 1,
        text,
        geometry,
        created_at,
        image_id: None,
        calculated_area_sq_m,
        calculated_length_m,
    })
}

/// Menghitung ulang metrik geodesik pada entitas `AnnotationFeature` yang sudah ada.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_annotation_point() {
        let anno = create_annotation(
            "a1".into(),
            "Titik sampel".into(),
            SpatialGeometry::Point {
                coordinates: vec![116.833, -1.270],
            },
            "2026-11-29T00:00:00Z".into(),
        )
        .expect("valid point");
        assert_eq!(anno.calculated_area_sq_m, None);
        assert_eq!(anno.calculated_length_m, None);
    }

    #[test]
    fn test_create_annotation_linestring_calculates_length() {
        let anno = create_annotation(
            "a2".into(),
            "Jalur inspeksi".into(),
            SpatialGeometry::LineString {
                coordinates: vec![vec![116.833, -1.270], vec![116.835, -1.270]],
            },
            "2026-11-29T00:00:00Z".into(),
        )
        .expect("valid linestring");
        assert_eq!(anno.calculated_area_sq_m, None);
        let len = anno.calculated_length_m.expect("length computed");
        assert!((len - 222.71).abs() < 2.0);
    }

    #[test]
    fn test_create_annotation_polygon_calculates_area_and_perimeter() {
        let anno = create_annotation(
            "a3".into(),
            "Area temuan".into(),
            SpatialGeometry::Polygon {
                coordinates: vec![vec![
                    vec![116.833, -1.270],
                    vec![116.834, -1.270],
                    vec![116.834, -1.271],
                    vec![116.833, -1.271],
                    vec![116.833, -1.270],
                ]],
            },
            "2026-11-29T00:00:00Z".into(),
        )
        .expect("valid polygon");
        assert!(anno.calculated_area_sq_m.expect("area") > 0.0);
        assert!(anno.calculated_length_m.expect("perimeter") > 0.0);
    }
}
