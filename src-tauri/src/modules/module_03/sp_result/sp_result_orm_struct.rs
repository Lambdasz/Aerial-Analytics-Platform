//! Diesel ORM row structs for the `sp_result` and `sp_result_feature` tables.

use diesel::prelude::*;

use crate::modules::module_03::orm_schema::{sp_result, sp_result_feature};

/// Row representation of a spatial result header in the `sp_result` table.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = sp_result)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct SpResultRow {
    /// Id of the layer.
    pub layer_id: String,
    /// Owning project id.
    pub project_id: Option<String>,
    /// Owning flight session id.
    pub session_id: Option<String>,
    /// Display name of the layer.
    pub layer_name: String,
    /// Display style, as JSON.
    pub display_preference: String,
    /// Number of features in the layer.
    pub feature_count: i64,
    /// Token used to detect concurrent edits.
    pub concurrency_token: Option<String>,
    /// Extra metadata, as JSON.
    pub extra: String,
    /// Creation time (RFC 3339 text).
    pub created_at: String,
    /// Last update time (RFC 3339 text).
    pub updated_at: String,
}

/// Row representation of a single spatial feature in the `sp_result_feature` table.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = sp_result_feature)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct SpResultFeatureRow {
    /// Feature id.
    pub id: String,
    /// Id of the layer.
    pub layer_id: String,
    /// Position of the feature within its layer.
    pub feature_index: i64,
    /// Where the feature came from.
    pub source: String,
    /// GeoJSON geometry, as JSON.
    pub geometry: String,
    /// Feature properties, as JSON.
    pub properties: String,
    /// Optional image shown with the feature.
    pub image_url: Option<String>,
    /// Names of the properties a user edited (JSON).
    pub edited_fields: Option<String>,
    /// Extra metadata, as JSON.
    pub extra: String,
}
