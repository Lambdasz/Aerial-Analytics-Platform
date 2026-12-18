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
    /// Property key the field reads from.
    pub key: String,
    /// Label shown in popups and tables.
    pub label: String,
    /// Unit shown after the value, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Whether the field is shown.
    #[serde(default = "default_field_visible")]
    pub visible: bool,
    /// True for a field the user added.
    #[serde(default)]
    pub custom: bool,
    /// Value kind: `text`, `number` or `boolean`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>, // "text" | "number" | "boolean"
}

/// Represents a unified map layer containing display preferences
/// and a collection of spatial analytics results.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct LayerPayload {
    /// Layer id.
    pub layer_id: String,
    /// Project the layer belongs to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Session the layer belongs to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Display name of the layer.
    pub layer_name: String,
    /// How the layer is drawn.
    pub display_preference: LayerDisplayMode,
    /// The features of the layer.
    pub spatial_results: Vec<SpatialResult>,
    /// Last update time (RFC 3339), if known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Token used to detect concurrent edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concurrency_token: Option<String>,
    /// Unknown fields, kept so they round-trip unchanged.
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
    /// Filled polygons.
    #[serde(rename = "polygon")]
    Polygon {
        /// Fill and outline colour (CSS colour).
        color: String,
        /// Fill opacity from 0 to 1.
        #[serde(default = "default_opacity")]
        opacity: f64,
        /// Image shown in the feature popup, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image_url: Option<String>,
        /// Popup and table fields, if customised.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<FieldDef>>,
    },
    /// Point markers.
    #[serde(rename = "point")]
    Point {
        /// Marker colour (CSS colour).
        color: String,
        /// Marker icon name.
        #[serde(default)]
        icon: String,
        /// Image shown in the feature popup, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image_url: Option<String>,
        /// Popup and table fields, if customised.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<FieldDef>>,
    },
    /// Polylines.
    #[serde(rename = "line")]
    Line {
        /// Line colour (CSS colour).
        color: String,
        /// Line weight in pixels.
        #[serde(default = "default_line_weight")]
        weight: f64,
        /// Image shown in the feature popup, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        image_url: Option<String>,
        /// Popup and table fields, if customised.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<FieldDef>>,
    },
    /// A raster image stretched over geographic bounds.
    #[serde(rename = "image_overlay")]
    ImageOverlay {
        /// Path or URL of the image.
        image_url: String,
        /// Opacity from 0 to 1.
        opacity: f64,
        /// South-west and north-east corners as `[lat, lon]` pairs.
        bounds: [[f64; 2]; 2],
        /// Degrees the picture is turned clockwise about the centre of
        /// `bounds` (a flight photo's camera heading); absent for north-up.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotation_deg: Option<f64>,
        /// Popup and table fields, if customised.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fields: Option<Vec<FieldDef>>,
    },
}

/// Represents a single analytical feature/result on the map.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct SpatialResult {
    /// Plugin or tool that produced the feature.
    pub source: String,
    /// Geometry of the feature.
    pub geometry: SpatialGeometry,
    /// Attributes of the feature.
    pub properties: SpatialProperties,
    /// Image shown in the feature popup, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// Names of the properties a user edited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_fields: Option<Vec<String>>,
    /// Unknown fields, kept so they round-trip unchanged.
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
    /// Tree identifier within the run.
    pub tree_id: String,
    /// Detection confidence from 0 to 1.
    pub confidence: f64,
    /// Estimated tree height in metres.
    pub height_est_m: f64,
    /// Image shown in the feature popup, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// Additional attributes.
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Attributes specific to vegetation index analysis results (Module 4).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct VegetationProperties {
    /// Vegetation index used, for example `exg`.
    pub vegetation_index_type: String,
    /// Mean greenness of the vegetated pixels.
    pub mean_greenness_score: f64,
    /// Vegetated area in square metres.
    pub area_sqm: f64,
    /// Image shown in the feature popup, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// Additional attributes.
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Attributes specific to land cover classification results (Module 8).
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct LandCoverProperties {
    /// Land-cover class name.
    pub land_cover_class: String,
    /// Classification confidence from 0 to 1.
    pub confidence: f64,
    /// Area of the class in square metres.
    pub area_sqm: f64,
    /// Image shown in the feature popup, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// Additional attributes.
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Attributes specific to inspection paths.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct InspectionPathProperties {
    /// Path identifier.
    pub path_id: String,
    /// Feature type, if given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    /// Kind of inspection path, if given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path_type: Option<String>,
    /// Path length in metres.
    pub length_m: f64,
    /// Image shown in the feature popup, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_url: Option<String>,
    /// Additional attributes.
    #[serde(default, flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// Polymorphic container for different analytical spatial feature properties.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[serde(untagged)]
pub enum SpatialProperties {
    /// Tree detection attributes.
    Tree(TreeProperties),
    /// Vegetation index attributes.
    Vegetation(VegetationProperties),
    /// Land-cover attributes.
    LandCover(LandCoverProperties),
    /// Inspection path attributes.
    InspectionPath(InspectionPathProperties),
    /// Any other attributes, kept as a JSON object.
    Generic(serde_json::Map<String, serde_json::Value>),
}

/// Lightweight spatial result summary for list views (without loading heavy GeoJSON geometries).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SpatialResultSummary {
    /// Layer id.
    pub id: String,
    /// Project the result belongs to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Session the result belongs to, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Display name of the layer.
    pub layer_name: String,
    /// Number of features.
    pub feature_count: usize,
    /// Geometry kind: `Point`, `Polygon`, `Line`, `ImageOverlay` or `Mixed`.
    pub geom_type: String, // "Point" | "Polygon" | "Line" | "ImageOverlay" | "Mixed"
    /// Display colour (CSS colour).
    pub display_color: String,
    /// Marker icon name, for point layers.
    pub icon: Option<String>,
    /// Path of the result's thumbnail, if any.
    pub thumbnail_url: Option<String>,
    /// Storage format of the result (`sqlite`).
    pub format_type: String, // "sqlite"
    /// True when the stored result could not be read.
    pub is_corrupted: bool,
    /// Last update time (RFC 3339), if known.
    pub updated_at: Option<String>,
    /// True when a user has edited any feature.
    #[serde(default)]
    pub has_manual_edits: bool,
    /// Token used to detect concurrent edits.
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
    /// Position of the feature in the layer's feature list.
    pub index: usize,
    /// Properties to set or replace.
    #[serde(default)]
    pub set: std::collections::HashMap<String, serde_json::Value>,
    /// Property keys to remove.
    #[serde(default)]
    pub remove: Vec<String>,
}

/// Input payload for safely updating spatial result presentation fields.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct UpdateSpatialResultPayload {
    /// Id of the spatial result to update.
    pub id: String,
    /// New layer name.
    #[serde(default)]
    pub name: Option<String>,
    /// New display colour.
    #[serde(default)]
    pub display_color: Option<String>,
    /// New marker icon.
    #[serde(default)]
    pub icon: Option<String>,
    /// What to do with the layer image: `keep`, `delete` or `replace`.
    #[serde(default)]
    pub image_action: Option<String>, // "keep" | "delete" | "replace"
    /// Local path of the replacement image.
    #[serde(default)]
    pub image_path: Option<String>, // Local image file path on disk
    /// New popup and table fields.
    #[serde(default)]
    pub fields: Option<Vec<FieldDef>>,
    /// Edits to individual features.
    #[serde(default)]
    pub feature_edits: Option<Vec<FeatureEdit>>,
    /// Update time the client last saw; the update fails if the result changed since.
    #[serde(default)]
    pub expected_updated_at: Option<String>,
}

/// Summary of dependents and entities cleaned up when deleting a spatial result.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DeleteSpatialResultSummary {
    /// Id of the deleted spatial result.
    pub id: String,
    /// Whether its files were removed from disk.
    pub deleted_from_disk: bool,
    /// Number of map layers removed with it.
    pub layers_removed: usize,
    /// Number of features it held.
    pub feature_count: usize,
    /// Number of photos it referenced.
    #[serde(default)]
    pub photos_count: usize,
}
