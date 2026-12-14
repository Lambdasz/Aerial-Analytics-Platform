//! Diesel ORM table schemas (`diesel::table!`) for Module 9.
//!
//! Describes the two tables Module 9 owns (`plot`, `plot_indicator`) and,
//! read-only, the tables of other modules it reads: Module 1's `project` (to
//! name the plot layer), Module 2's `plugin_image_result` and Module 3's
//! `ortho_image` (stored runs reused per plot in `existing_results`),
//! following `modules::module_03::orm::orm_schema`. A read-only table lists only
//! the columns Module 9 reads.
//!
//! These macros only describe the tables for the query builder. Module 9's
//! own tables are still created by the additive startup DDL
//! (`plots::migrate_plot_schema`, `indicators::migrate_indicator_schema`); the
//! others belong to their modules' migrations.
//!
//! Rows are always read with `Selectable::as_select()`, so the physical column
//! order (older databases gained `source_aoi_id` via `ALTER TABLE`) does not
//! matter.

diesel::table! {
    plot (id) {
        id -> Text,
        project_id -> Nullable<Text>,
        session_id -> Nullable<Text>,
        name -> Text,
        geometry -> Text,
        source_aoi_id -> Nullable<Text>,
        area_m2 -> Double,
        perimeter_m -> Double,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    plot_indicator (id) {
        id -> Text,
        plot_id -> Text,
        plugin_id -> Text,
        execution_id -> Nullable<Text>,
        indicator -> Text,
        unit -> Nullable<Text>,
        value -> Nullable<Double>,
        text_value -> Nullable<Text>,
        created_at -> Text,
    }
}

// Read-only Module 1 table. `name` is nullable here so a row with a missing
// name reads as "no name" instead of failing the query.
diesel::table! {
    project (id) {
        id -> Text,
        name -> Nullable<Text>,
    }
}

// Read-only Module 2 table (`plugin_manager::result_store`): the latest
// stored run per (image, plugin). `metrics` and `artifacts` are JSON text.
diesel::table! {
    plugin_image_result (id) {
        id -> Text,
        image_id -> Text,
        session_id -> Nullable<Text>,
        plugin_id -> Text,
        execution_id -> Nullable<Text>,
        metrics -> Text,
        artifacts -> Text,
        created_at -> Text,
    }
}

// Read-only Module 3 table (`modules::module_03::orm`): only the name,
// project and bounds of an orthomosaic.
diesel::table! {
    ortho_image (id) {
        id -> Text,
        project_id -> Nullable<Text>,
        filename -> Text,
        bounds_west -> Nullable<Double>,
        bounds_south -> Nullable<Double>,
        bounds_east -> Nullable<Double>,
        bounds_north -> Nullable<Double>,
    }
}

diesel::joinable!(plot_indicator -> plot (plot_id));
diesel::allow_tables_to_appear_in_same_query!(plot, plot_indicator);
