//! Struct baris Diesel ORM untuk tabel `sp_result` dan `sp_result_feature`.

use diesel::prelude::*;

use crate::modules::module_03::orm_schema::{sp_result, sp_result_feature};

/// Representasi baris header hasil spasial pada tabel `sp_result`.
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

/// Representasi baris satu fitur spasial pada tabel `sp_result_feature`.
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
