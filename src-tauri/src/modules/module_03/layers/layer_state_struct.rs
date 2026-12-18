//! Struct and data type definitions for map layer state.
//!
//! Components and data types defined in this file:
//! - `LayerState`: Struct representing a single map layer's state (visibility, opacity, z-index, category, and optional project/session scope).

use serde::{Deserialize, Serialize};

/// State of a layer on the Leaflet map.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LayerState {
    /// Id of the layer.
    pub layer_id: String,
    /// Display name of the layer.
    pub layer_name: String,
    /// Layer group shown in the layer panel.
    pub category: String,
    /// 1 when the layer is shown.
    pub is_visible: bool,
    /// Opacity from 0 to 1.
    pub opacity: f64,
    /// Drawing order; higher values are drawn on top.
    pub z_index: usize,
    /// Kind of record the layer comes from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_type: Option<String>,
    /// Id of the record the layer comes from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    /// Owning project id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Owning flight session id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}
