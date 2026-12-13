//! Tauri IPC command endpoints for spatial geometry measurements.
//!
//! Components and command functions defined in this file:
//! - `measure_distance`: Command to compute great-circle distance between two points via Haversine.
//! - `measure_area`: Command to compute spherical polygon surface area via Spherical Excess.
//! - `measure_perimeter`: Command to compute polygon boundary perimeter in meters.

use super::geometry_ipc_struct::{
    MeasureAreaRequest, MeasureAreaResponse, MeasureDistanceRequest, MeasureDistanceResponse,
    MeasurePerimeterRequest, MeasurePerimeterResponse,
};
use crate::modules::module_03::{error::MapControllerError, geometry, ipc_handler};
use crate::plugin_manager::error::CommandError;

/// Measures the great-circle distance between two coordinate points via Haversine.
#[tauri::command]
pub fn measure_distance(
    request: MeasureDistanceRequest,
) -> Result<MeasureDistanceResponse, CommandError> {
    ipc_handler::handle_command(|| -> Result<MeasureDistanceResponse, MapControllerError> {
        geometry::validate_coordinate(request.point_a[0], request.point_a[1])?;
        geometry::validate_coordinate(request.point_b[0], request.point_b[1])?;

        let distance_meters = geometry::calculate_distance(request.point_a, request.point_b);
        Ok(MeasureDistanceResponse { distance_meters })
    })
}

/// Measures the spherical surface area of a polygon via the spherical excess method.
#[tauri::command]
pub fn measure_area(request: MeasureAreaRequest) -> Result<MeasureAreaResponse, CommandError> {
    ipc_handler::handle_command(|| -> Result<MeasureAreaResponse, MapControllerError> {
        geometry::validate_polygon(&request.polygon)?;

        let area_square_meters = geometry::calculate_area(&request.polygon);
        Ok(MeasureAreaResponse { area_square_meters })
    })
}

/// Measures the perimeter (total boundary length) of a polygon.
#[tauri::command]
pub fn measure_perimeter(
    request: MeasurePerimeterRequest,
) -> Result<MeasurePerimeterResponse, CommandError> {
    ipc_handler::handle_command(|| -> Result<MeasurePerimeterResponse, MapControllerError> {
        geometry::validate_polygon(&request.polygon)?;

        let perimeter_meters = geometry::calculate_perimeter(&request.polygon);
        Ok(MeasurePerimeterResponse { perimeter_meters })
    })
}
