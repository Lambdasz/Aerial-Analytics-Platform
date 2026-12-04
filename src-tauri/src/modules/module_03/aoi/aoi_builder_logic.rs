//! Berkas ini berisi logika murni pembentukan entitas Area of Interest (AOI).
//!
//! Komponen dan fungsi yang didefinisikan dalam berkas ini:
//! - `create_aoi`: Membentuk struct GeoJSON AOI Feature secara deterministik dan murni (zero I/O).

use super::aoi_entity_struct::{AoiFeature, AoiGeometry, AoiProperties, CreateAoiInput};

/// Membentuk polygon yang valid menjadi objek GeoJSON AOI standar dari input terstruktur.
///
/// # Example
///
/// ```
/// use aerial_analytics_platform_lib::map_controller::aoi::{create_aoi, CreateAoiInput};
///
/// let polygon = vec![vec![
///     [116.833, -1.270],
///     [116.834, -1.270],
///     [116.834, -1.271],
///     [116.833, -1.271],
///     [116.833, -1.270],
/// ]];
/// let aoi = create_aoi(CreateAoiInput {
///     aoi_id: "aoi_001".into(),
///     project_id: None,
///     session_id: None,
///     name: "Area Analisis".into(),
///     aoi_type: Some("Analisis".into()),
///     polygon,
///     created_at: "2026-09-14T19:00:15Z".into(),
///     area_sq_m: 12500.5,
///     perimeter_m: 500.0,
/// });
/// assert_eq!(aoi.r#type, "Feature");
/// assert_eq!(aoi.geometry.r#type, "Polygon");
/// ```
pub fn create_aoi(input: CreateAoiInput) -> AoiFeature {
    AoiFeature {
        r#type: "Feature".to_string(),
        properties: AoiProperties {
            aoi_id: input.aoi_id,
            project_id: input.project_id,
            session_id: input.session_id,
            name: input.name,
            aoi_type: input.aoi_type,
            calculated_area_sq_m: input.area_sq_m,
            perimeter_m: input.perimeter_m,
            created_at: input.created_at,
        },
        geometry: AoiGeometry {
            r#type: "Polygon".to_string(),
            coordinates: input.polygon,
        },
    }
}
