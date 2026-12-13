//! DTO (Data Transfer Object) struct definitions for Area of Interest (AOI) IPC communication.
//!
//! All DTOs are aligned with SQLite relational storage (`aoi` table).

use serde::{Deserialize, Serialize};

use super::aoi_entity_struct::{AoiFeature, Polygon};

/// Request payload for creating or updating an AOI entity in the SQLite database (`aoi` table).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveAoiRequest {
    /// Unique AOI identifier in the SQLite `aoi` table.
    pub aoi_id: String,
    /// Optional project ID in the SQLite `project` table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Optional flight session ID in the SQLite `session` table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Descriptive name of the area.
    pub name: String,
    /// Optional AOI category or type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aoi_type: Option<String>,
    /// WGS84 polygon boundary coordinates.
    pub polygon: Polygon,
    /// ISO 8601 creation timestamp (optional; defaults to current time if omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

/// Response wrapping a single AOI feature object.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AoiFeatureResponse {
    /// Complete GeoJSON AOI Feature including computed area and perimeter properties.
    pub aoi: AoiFeature,
}

/// Response listing all AOIs stored in the SQLite database.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GetSavedAoisResponse {
    /// Collection of AOI features loaded from SQLite.
    pub aois: Vec<AoiFeature>,
    /// Total number of saved AOIs.
    pub total: usize,
}

/// Request payload for deleting an AOI entity from SQLite by ID.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAoiRequest {
    /// Unique identifier of the AOI to delete from SQLite.
    pub aoi_id: String,
}

/// Response indicating the result of an AOI deletion operation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAoiResponse {
    /// Whether the deletion succeeded (`true` if a record was deleted).
    pub success: bool,
    /// ID of the deleted AOI.
    pub aoi_id: String,
}
