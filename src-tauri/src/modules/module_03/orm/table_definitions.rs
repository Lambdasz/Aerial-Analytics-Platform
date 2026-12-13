//! Pure Functions: Canonical catalog of Module 03's 7 SQLite tables and 14 indexes.
//!
//! All column names, data types, *nullability*, and *foreign keys* are validated at compile time
//! against [`super::orm_schema`].

use super::ddl_types::{Col, IndexDef, IndexSpec, OnDelete, SqlDefault, TableDef, TableSpec};
use super::orm_schema::{
    annotation, aoi, import_job, layer, ortho_image, project, session, sp_result, sp_result_feature,
};

/// Generates definitions for all 7 relational tables owned by Module 03 from `orm_schema`.
pub fn map_table_definitions() -> Vec<TableSpec> {
    vec![
        TableDef::new(aoi::table)
            .col(Col::of(aoi::id).primary_key())
            .col(Col::of(aoi::project_id).references(project::id, OnDelete::SetNull))
            .col(Col::of(aoi::session_id).references(session::id, OnDelete::SetNull))
            .col(Col::of(aoi::name))
            .col(Col::of(aoi::aoi_type))
            .col(Col::of(aoi::calculated_area_sq_m))
            .col(Col::of(aoi::perimeter_m))
            .col(Col::of(aoi::geometry))
            .col(Col::of(aoi::created_at))
            .col(Col::of(aoi::updated_at))
            .finish(),
        TableDef::new(annotation::table)
            .col(Col::of(annotation::id).primary_key())
            .col(Col::of(annotation::project_id).references(project::id, OnDelete::SetNull))
            .col(Col::of(annotation::session_id).references(session::id, OnDelete::SetNull))
            .col(Col::of(annotation::schema_version).default(SqlDefault::Integer(1)))
            .col(Col::of(annotation::text))
            .col(Col::of(annotation::geometry))
            .col(Col::of(annotation::calculated_area_sq_m))
            .col(Col::of(annotation::calculated_length_m))
            .col(Col::of(annotation::created_at))
            .col(Col::of(annotation::updated_at))
            .finish(),
        TableDef::new(layer::table)
            .col(Col::of(layer::id).primary_key())
            .col(Col::of(layer::project_id).references(project::id, OnDelete::SetNull))
            .col(Col::of(layer::session_id).references(session::id, OnDelete::SetNull))
            .col(Col::of(layer::name))
            .col(Col::of(layer::category))
            .col(Col::of(layer::is_visible).default(SqlDefault::Integer(1)))
            .col(Col::of(layer::opacity).default(SqlDefault::Real(1.0)))
            .col(Col::of(layer::z_index).default(SqlDefault::Integer(0)))
            .col(Col::of(layer::source_type))
            .col(Col::of(layer::source_id))
            .col(Col::of(layer::created_at))
            .col(Col::of(layer::updated_at))
            .finish(),
        TableDef::new(sp_result::table)
            .col(Col::of(sp_result::layer_id).primary_key())
            .col(Col::of(sp_result::project_id).references(project::id, OnDelete::SetNull))
            .col(Col::of(sp_result::session_id).references(session::id, OnDelete::SetNull))
            .col(Col::of(sp_result::layer_name))
            .col(Col::of(sp_result::display_preference))
            .col(Col::of(sp_result::feature_count).default(SqlDefault::Integer(0)))
            .col(Col::of(sp_result::concurrency_token))
            .col(Col::of(sp_result::extra).default(SqlDefault::Text("{}")))
            .col(Col::of(sp_result::created_at))
            .col(Col::of(sp_result::updated_at))
            .finish(),
        TableDef::new(sp_result_feature::table)
            .col(Col::of(sp_result_feature::id).primary_key())
            .col(
                Col::of(sp_result_feature::layer_id)
                    .references(sp_result::layer_id, OnDelete::Cascade),
            )
            .col(Col::of(sp_result_feature::feature_index))
            .col(Col::of(sp_result_feature::source))
            .col(Col::of(sp_result_feature::geometry))
            .col(Col::of(sp_result_feature::properties))
            .col(Col::of(sp_result_feature::image_url))
            .col(Col::of(sp_result_feature::edited_fields))
            .col(Col::of(sp_result_feature::extra).default(SqlDefault::Text("{}")))
            .finish(),
        TableDef::new(ortho_image::table)
            .col(Col::of(ortho_image::id).primary_key())
            .col(Col::of(ortho_image::project_id).references(project::id, OnDelete::SetNull))
            .col(Col::of(ortho_image::session_id).references(session::id, OnDelete::SetNull))
            .col(Col::of(ortho_image::schema_version).default(SqlDefault::Integer(1)))
            .col(Col::of(ortho_image::filename))
            .col(Col::of(ortho_image::category))
            .col(Col::of(ortho_image::extension))
            .col(Col::of(ortho_image::file_path))
            .col(Col::of(ortho_image::thumbnail_url))
            .col(Col::of(ortho_image::size_bytes))
            .col(Col::of(ortho_image::display_size_bytes))
            .col(Col::of(ortho_image::width))
            .col(Col::of(ortho_image::height))
            .col(Col::of(ortho_image::display_width))
            .col(Col::of(ortho_image::display_height))
            .col(Col::of(ortho_image::bounds_south))
            .col(Col::of(ortho_image::bounds_west))
            .col(Col::of(ortho_image::bounds_north))
            .col(Col::of(ortho_image::bounds_east))
            .col(Col::of(ortho_image::aspect_ratio))
            .col(Col::of(ortho_image::warnings))
            .col(Col::of(ortho_image::technical_metadata))
            .col(Col::of(ortho_image::imported_at))
            .col(Col::of(ortho_image::updated_at))
            .finish(),
        TableDef::new(import_job::table)
            .col(Col::of(import_job::job_id).primary_key())
            .col(Col::of(import_job::status))
            .col(Col::of(import_job::stage))
            .col(Col::of(import_job::progress_percent).default(SqlDefault::Real(0.0)))
            .col(Col::of(import_job::message))
            .col(Col::of(import_job::error))
            .col(
                Col::of(import_job::result_image_id).references(ortho_image::id, OnDelete::SetNull),
            )
            .col(Col::of(import_job::created_at))
            .col(Col::of(import_job::updated_at))
            .finish(),
    ]
}

/// Generates definitions for all 14 indexes owned by Module 03 from `orm_schema`.
pub fn map_index_definitions() -> Vec<IndexSpec> {
    vec![
        IndexDef::new("idx_aoi_project_id", aoi::table)
            .asc(aoi::project_id)
            .finish(),
        IndexDef::new("idx_aoi_session_id", aoi::table)
            .asc(aoi::session_id)
            .finish(),
        IndexDef::new("idx_annotation_project_id", annotation::table)
            .asc(annotation::project_id)
            .finish(),
        IndexDef::new("idx_annotation_session_id", annotation::table)
            .asc(annotation::session_id)
            .finish(),
        IndexDef::new("idx_layer_z_index", layer::table)
            .asc(layer::z_index)
            .finish(),
        IndexDef::new("idx_layer_project_id", layer::table)
            .asc(layer::project_id)
            .finish(),
        IndexDef::new("idx_sp_result_project_id", sp_result::table)
            .asc(sp_result::project_id)
            .finish(),
        IndexDef::new("idx_sp_result_session_id", sp_result::table)
            .asc(sp_result::session_id)
            .finish(),
        IndexDef::new("idx_sp_result_feature_layer", sp_result_feature::table)
            .asc(sp_result_feature::layer_id)
            .asc(sp_result_feature::feature_index)
            .finish(),
        IndexDef::new("idx_ortho_image_project_id", ortho_image::table)
            .asc(ortho_image::project_id)
            .finish(),
        IndexDef::new("idx_ortho_image_session_id", ortho_image::table)
            .asc(ortho_image::session_id)
            .finish(),
        IndexDef::new("idx_ortho_image_imported_at", ortho_image::table)
            .desc(ortho_image::imported_at)
            .finish(),
        IndexDef::new("idx_import_job_status", import_job::table)
            .asc(import_job::status)
            .finish(),
        IndexDef::new("idx_import_job_updated_at", import_job::table)
            .desc(import_job::updated_at)
            .finish(),
    ]
}
