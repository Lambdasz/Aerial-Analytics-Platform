//! Diesel ORM table schemas (`diesel::table!`) for Module 9.
//!
//! Describes the two tables Module 9 owns (`plot`, `plot_indicator`) and the
//! read-only Module 1 `project` table used to name the plot layer, following
//! `modules::module_03::orm_schema`.
//!
//! These macros only describe the tables for the query builder. The tables
//! themselves are still created by the additive startup DDL
//! (`plots::migrate_plot_schema`, `indicators::migrate_indicator_schema`).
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

diesel::joinable!(plot_indicator -> plot (plot_id));
diesel::allow_tables_to_appear_in_same_query!(plot, plot_indicator);
