//! Diesel ORM row struct and domain conversion for the `layer` table.

use diesel::prelude::*;

use super::types::LayerState;
use crate::modules::module_03::orm_schema::layer;

/// Diesel ORM representation of a row in the SQLite `layer` table.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = layer)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct LayerRow {
    /// Layer id.
    pub id: String,
    /// Owning project id.
    pub project_id: Option<String>,
    /// Owning flight session id.
    pub session_id: Option<String>,
    /// Layer name.
    pub name: String,
    /// Layer group shown in the layer panel.
    pub category: String,
    /// 1 when the layer is shown.
    pub is_visible: i32,
    /// Opacity from 0 to 1.
    pub opacity: f64,
    /// Drawing order; higher values are drawn on top.
    pub z_index: i64,
    /// Kind of record the layer comes from, if any.
    pub source_type: Option<String>,
    /// Id of the record the layer comes from, if any.
    pub source_id: Option<String>,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
    /// Last update time (RFC 3339 text).
    pub updated_at: String,
}

impl LayerRow {
    /// Converts a `layer` ORM row into the `LayerState` domain struct.
    pub fn into_state(self) -> LayerState {
        LayerState {
            layer_id: self.id,
            layer_name: self.name,
            category: self.category,
            is_visible: self.is_visible != 0,
            opacity: self.opacity,
            z_index: self.z_index.max(0) as usize,
            source_type: self.source_type,
            source_id: self.source_id,
            project_id: self.project_id,
            session_id: self.session_id,
        }
    }
}
