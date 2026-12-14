//! Entity and DTO struct definitions for spatial analytics results (Spatial Results).
//!
//! Components and data types defined in this file:
//! - `LayerPayload`: Complete analytical map layer container.
//! - `LayerDisplayMode`: Rendering mode and styling preferences on the map.
//! - `SpatialResult`: Individual analytical spatial feature/object.
//! - `SpatialProperties`: Polymorphic enum of AI feature properties (Tree, Vegetation, LandCover, etc.).
//! - `SpatialResultSummary`: Lightweight spatial result metadata summary without loading full GeoJSON geometries.
//! - `UpdateSpatialResultPayload`: Payload for updating spatial result attributes.
//! - `DeleteSpatialResultSummary`: Confirmation summary for spatial result deletion.

use serde::{Deserialize, Serialize};

use crate::modules::module_03::error::MapControllerError;
pub use crate::modules::module_03::types::geometry_type::SpatialGeometry;

/// Returns the default layer opacity (0.6).
fn default_opacity() -> f64 {
    0.6
}

/// Returns the default vector line weight (3.0).
fn default_line_weight() -> f64 {
    3.0
}

/// Returns the default field visibility flag (true).
fn default_field_visible() -> bool {
    true
}

/// Presentation column/field definition for spatial result popups and tables.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FieldDef {
    pub key: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default = "default_field_visible")]
    pub visible: bool,
    #[serde(default)]
    pub custom: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>, // "text" | "number" | "boolean"
}

/// Represents a unified map layer containing display preferences
/// and a collection of spatial analytics results.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct LayerPayload {
    pub layer_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub layer_name: String,
    pub display_preference: LayerDisplayMode,
    pub spatial_results: Vec<SpatialResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency_token: Option<String>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl LayerPayload {
    /// Validates the entire configuration and data before passing it to the frontend.
    pub fn validate(&self) -> Result<(), MapControllerError> {
        if let LayerDisplayMode::ImageOverlay { opacity, .. } = &self.display_preference {
            if *opacity < 0.0 || *opacity > 1.0 {
                return Err(MapControllerError::InvalidGeometry(
                    "ImageOverlay opacity must be between 0.0 and 1.0".to_string(),
                ));
            }
        }

        self.spatial_results
            .iter()
            .try_for_each(SpatialResult::validate)?;
        Ok(())
    }
}

/// Specifies how the frontend should render (style) the layer.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(tag = "type")]
pub enum LayerDisplayMode {
    #[serde(rename = "polygon")]
    Polygon {
        color: String,
        #[serde(default = "default_opacity")]
        opacity: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image_url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<FieldDef>>,
    },
    #[serde(rename = "point")]
    Point {
        color: String,
        #[serde(default)]
        icon: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image_url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<FieldDef>>,
    },
    #[serde(rename = "line")]
    Line {
        color: String,
        #[serde(default = "default_line_weight")]
        weight: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image_url: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<FieldDef>>,
    },
    #[serde(rename = "image_overlay")]
    ImageOverlay {
        image_url: String,
        opacity: f64,
        bounds: [[f64; 2]; 2],
        /// Degrees the picture is turned clockwise about the centre of
        /// `bounds` (a flight photo's camera heading); absent for north-up.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation_deg: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<FieldDef>>,
    },
}

/// Represents a single analytical feature/result on the map.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct SpatialResult {
    pub source: String,
    pub geometry: SpatialGeometry,
    pub properties: SpatialProperties,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_fields: Option<Vec<String>>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl SpatialResult {
    /// Runs validation on a single spatial result object.
    pub fn validate(&self) -> Result<(), MapControllerError> {
        self.geometry.validate()?;
        Ok(())
    }
}

/// Attributes specific to individual tree detection results (Module 7).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct TreeProperties {
    pub tree_id: String,
    pub confidence: f64,
    pub height_est_m: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Attributes specific to vegetation index analysis results (Module 4).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct VegetationProperties {
    pub vegetation_index_type: String,
    pub mean_greenness_score: f64,
    pub area_sqm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Attributes specific to land cover classification results (Module 8).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct LandCoverProperties {
    pub land_cover_class: String,
    pub confidence: f64,
    pub area_sqm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Attributes specific to inspection paths.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct InspectionPathProperties {
    pub path_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_type: Option<String>,
    pub length_m: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Polymorphic container for different analytical spatial feature properties.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(untagged)]
pub enum SpatialProperties {
    Tree(TreeProperties),
    Vegetation(VegetationProperties),
    LandCover(LandCoverProperties),
    InspectionPath(InspectionPathProperties),
    Generic(serde_json::Map<String, serde_json::Value>),
}

/// Lightweight spatial result summary for list views (without loading heavy GeoJSON geometries).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpatialResultSummary {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub layer_name: String,
    pub feature_count: usize,
    pub geom_type: String, // "Point" | "Polygon" | "Line" | "ImageOverlay" | "Mixed"
    pub display_color: String,
    pub icon: Option<String>,
    pub thumbnail_url: Option<String>,
    pub format_type: String, // "sqlite"
    pub is_corrupted: bool,
    pub updated_at: Option<String>,
    #[serde(default)]
    pub has_manual_edits: bool,
    #[serde(default)]
    pub concurrency_token: String,
    /// Source AOI name for the analysis (extracted from `sp_result.extra.aoi_name`, if present).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aoi_name: Option<String>,
    /// Count of non-null scalar plugin metrics in `sp_result.extra.metrics`.
    #[serde(default)]
    pub metrics_count: usize,
    /// Source plugin execution ID (`sp_result.extra.plugin_execution_id`, if present).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_execution_id: Option<String>,
}

/// Partial edit for a specific feature identified by its index in the features array.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct FeatureEdit {
    pub index: usize,
    #[serde(default)]
    pub set: std::collections::HashMap<String, serde_json::Value>,
    #[serde(default)]
    pub remove: Vec<String>,
}

/// Input payload for safely updating spatial result presentation fields.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct UpdateSpatialResultPayload {
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub display_color: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub image_action: Option<String>, // "keep" | "delete" | "replace"
    #[serde(default)]
    pub image_path: Option<String>, // Local image file path on disk
    #[serde(default)]
    pub fields: Option<Vec<FieldDef>>,
    #[serde(default)]
    pub feature_edits: Option<Vec<FeatureEdit>>,
    #[serde(default)]
    pub expected_updated_at: Option<String>,
}

/// Summary of dependents and entities cleaned up when deleting a spatial result.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeleteSpatialResultSummary {
    pub id: String,
    pub deleted_from_disk: bool,
    pub layers_removed: usize,
    pub feature_count: usize,
    #[serde(default)]
    pub photos_count: usize,
}
