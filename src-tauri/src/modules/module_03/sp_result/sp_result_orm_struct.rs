//! Diesel ORM row structs for the `sp_result` and `sp_result_feature` tables.

use diesel::prelude::*;

use crate::modules::module_03::orm_schema::{sp_result, sp_result_feature};

/// Row representation of a spatial result header in the `sp_result` table.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = sp_result)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct SpResultRow {
    pub layer_id: String,
    pub project_id: Option<String>,
    pub session_id: Option<String>,
    pub layer_name: String,
    pub display_preference: String,
    pub feature_count: i64,
    pub concurrency_token: Option<String>,
    pub extra: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Row representation of a single spatial feature in the `sp_result_feature` table.
#[derive(Debug, Clone, Queryable, Selectable, Insertable)]
#[diesel(table_name = sp_result_feature)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct SpResultFeatureRow {
    pub id: String,
    pub layer_id: String,
    pub feature_index: i64,
    pub source: String,
    pub geometry: String,
    pub properties: String,
    pub image_url: Option<String>,
    pub edited_fields: Option<String>,
    pub extra: String,
}
