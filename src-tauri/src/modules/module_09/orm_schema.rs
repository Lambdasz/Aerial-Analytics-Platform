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
    /// A named plot boundary with its geodesic area and perimeter.
    plot (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning project id.
        project_id -> Nullable<Text>,
        /// Owning flight session id.
        session_id -> Nullable<Text>,
        /// Display name.
        name -> Text,
        /// GeoJSON geometry as text.
        geometry -> Text,
        /// Id of the area of interest the plot was created from.
        source_aoi_id -> Nullable<Text>,
        /// Geodesic area in square metres.
        area_m2 -> Double,
        /// Geodesic perimeter in metres.
        perimeter_m -> Double,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::table! {
    /// The latest value of one indicator a plugin reported for a plot.
    plot_indicator (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Id of the plot.
        plot_id -> Text,
        /// Id of the plugin that produced the value.
        plugin_id -> Text,
        /// Id of the plugin run that produced the value.
        execution_id -> Nullable<Text>,
        /// Indicator name.
        indicator -> Text,
        /// Unit of the value.
        unit -> Nullable<Text>,
        /// Numeric value.
        value -> Nullable<Double>,
        /// Text value, for non-numeric indicators.
        text_value -> Nullable<Text>,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
    }
}

// Read-only Module 1 table. `name` is nullable here so a row with a missing
// name reads as "no name" instead of failing the query.
diesel::table! {
    /// A project: the top-level container for flight sessions, plots and results.
    project (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Display name.
        name -> Nullable<Text>,
    }
}

// Read-only Module 2 table (`plugin_manager::result_store`): the latest
// stored run per (image, plugin). `metrics` and `artifacts` are JSON text.
diesel::table! {
    /// The latest metrics and artifact paths of a plugin run on one image.
    plugin_image_result (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Id of the analysed image.
        image_id -> Text,
        /// Owning flight session id.
        session_id -> Nullable<Text>,
        /// Id of the plugin that produced the value.
        plugin_id -> Text,
        /// Id of the plugin run that produced the value.
        execution_id -> Nullable<Text>,
        /// Metrics reported by the plugin (JSON).
        metrics -> Text,
        /// Paths of the files the plugin wrote (JSON).
        artifacts -> Text,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
    }
}

// Read-only Module 3 table (`modules::module_03::orm`): only the name,
// project and bounds of an orthomosaic.
diesel::table! {
    /// An imported orthomosaic or georeferenced raster image.
    ortho_image (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning project id.
        project_id -> Nullable<Text>,
        /// File name of the imported image.
        filename -> Text,
        /// Western bound in degrees longitude.
        bounds_west -> Nullable<Double>,
        /// Southern bound in degrees latitude.
        bounds_south -> Nullable<Double>,
        /// Eastern bound in degrees longitude.
        bounds_east -> Nullable<Double>,
        /// Northern bound in degrees latitude.
        bounds_north -> Nullable<Double>,
    }
}

diesel::joinable!(plot_indicator -> plot (plot_id));
diesel::allow_tables_to_appear_in_same_query!(plot, plot_indicator);
