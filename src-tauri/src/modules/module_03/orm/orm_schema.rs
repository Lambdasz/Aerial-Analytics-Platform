//! Diesel ORM table schema (`diesel::table!`) for Module 03 (Map Explorer).
//!
//! Defines the seven tables owned by Module 03 (`aoi`, `annotation`, `layer`,
//! `sp_result`, `sp_result_feature`, `ortho_image`, `import_job`) plus three read-only
//! tables owned by Module 01 (`project`, `session`, `image`) for relational references.

diesel::table! {
    /// A project: the top-level container for flight sessions, plots and results.
    project (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Display name.
        name -> Text,
        /// Optional free-text description.
        description -> Nullable<Text>,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::table! {
    /// A flight session: the photographs taken during one flight, inside a project.
    session (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning project id.
        project_id -> Text,
        /// Display name.
        name -> Text,
        /// Capture date of the earliest photograph in the session.
        date_start -> Nullable<Text>,
        /// Capture date of the latest photograph in the session.
        date_end -> Nullable<Text>,
        /// Lifecycle status.
        status -> Text,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::table! {
    /// An imported photograph, copied into the library, with its metadata.
    image (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning flight session id.
        session_id -> Text,
        /// Path of the stored file.
        file_path -> Text,
        /// Latitude in decimal degrees (WGS84).
        location_lat -> Nullable<Double>,
        /// Longitude in decimal degrees (WGS84).
        location_lon -> Nullable<Double>,
        /// Capture time read from EXIF.
        captured_at -> Nullable<Text>,
        /// GPS altitude above sea level, in metres.
        gps_altitude_m -> Nullable<Double>,
        /// Width in pixels.
        width -> Nullable<BigInt>,
        /// Height in pixels.
        height -> Nullable<BigInt>,
        /// File format (for example JPEG or DNG).
        format -> Nullable<Text>,
        /// Camera manufacturer from EXIF.
        make -> Nullable<Text>,
        /// Camera model from EXIF.
        camera_model -> Nullable<Text>,
        /// Original path the file was imported from.
        source_path -> Nullable<Text>,
        /// Hash of the file content, used to detect duplicates.
        content_hash -> Nullable<Text>,
        /// File size in bytes.
        file_size -> Nullable<BigInt>,
        /// Id of the paired RAW (DNG) or JPEG sibling.
        raw_sibling_id -> Nullable<Text>,
        /// 1 when a plugin may analyse the image (a JPEG, or a DNG with a JPEG sibling).
        analysis_ready -> Nullable<Integer>,
        /// Sharpness score from blur detection.
        blur_score -> Nullable<Double>,
        /// 1 when the blur score marks the image as blurry.
        is_blurry -> Nullable<Integer>,
        /// Camera heading in degrees clockwise from north.
        heading_deg -> Nullable<Double>,
        /// Height above the take-off point, in metres.
        relative_altitude_m -> Nullable<Double>,
        /// Ground sample distance in metres per pixel.
        gsd_m -> Nullable<Double>,
        /// How the ground sample distance was obtained.
        gsd_source -> Nullable<Text>,
    }
}

diesel::table! {
    /// A saved area of interest drawn on the map.
    aoi (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning project id.
        project_id -> Nullable<Text>,
        /// Owning flight session id.
        session_id -> Nullable<Text>,
        /// Display name.
        name -> Text,
        /// Optional user-chosen category of the area.
        aoi_type -> Nullable<Text>,
        /// Geodesic area in square metres.
        calculated_area_sq_m -> Double,
        /// Geodesic perimeter in metres.
        perimeter_m -> Double,
        /// GeoJSON geometry as text.
        geometry -> Text,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::table! {
    /// A user annotation (text with a point, line or polygon) placed on the map.
    annotation (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning project id.
        project_id -> Nullable<Text>,
        /// Owning flight session id.
        session_id -> Nullable<Text>,
        /// Version of the stored record layout.
        schema_version -> Integer,
        /// Annotation text.
        text -> Text,
        /// GeoJSON geometry as text.
        geometry -> Text,
        /// Geodesic area in square metres.
        calculated_area_sq_m -> Nullable<Double>,
        /// Geodesic length in metres, for line annotations.
        calculated_length_m -> Nullable<Double>,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::table! {
    /// A map layer and its display state (visibility, opacity, order).
    layer (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning project id.
        project_id -> Nullable<Text>,
        /// Owning flight session id.
        session_id -> Nullable<Text>,
        /// Display name.
        name -> Text,
        /// Category of the item.
        category -> Text,
        /// 1 when the layer is shown.
        is_visible -> Integer,
        /// Opacity from 0 to 1.
        opacity -> Double,
        /// Drawing order; higher values are drawn on top.
        z_index -> BigInt,
        /// Kind of object the layer was created from.
        source_type -> Nullable<Text>,
        /// Id of the object the layer was created from.
        source_id -> Nullable<Text>,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::table! {
    /// A spatial result layer published from a plugin run.
    sp_result (layer_id) {
        /// Id of the layer.
        layer_id -> Text,
        /// Owning project id.
        project_id -> Nullable<Text>,
        /// Owning flight session id.
        session_id -> Nullable<Text>,
        /// Display name of the layer.
        layer_name -> Text,
        /// How the layer prefers to be drawn (JSON).
        display_preference -> Text,
        /// Number of features in the layer.
        feature_count -> BigInt,
        /// Token used to detect concurrent edits.
        concurrency_token -> Nullable<Text>,
        /// Additional fields kept as JSON.
        extra -> Text,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::table! {
    /// One feature (geometry and properties) of a spatial result layer.
    sp_result_feature (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Id of the layer.
        layer_id -> Text,
        /// Position of the feature within its layer.
        feature_index -> BigInt,
        /// Where the feature came from.
        source -> Text,
        /// GeoJSON geometry as text.
        geometry -> Text,
        /// Feature properties as JSON.
        properties -> Text,
        /// Optional image shown with the feature.
        image_url -> Nullable<Text>,
        /// Names of the properties a user edited (JSON).
        edited_fields -> Nullable<Text>,
        /// Additional fields kept as JSON.
        extra -> Text,
    }
}

diesel::table! {
    /// An imported orthomosaic or georeferenced raster image.
    ortho_image (id) {
        /// Primary key (UUID text).
        id -> Text,
        /// Owning project id.
        project_id -> Nullable<Text>,
        /// Owning flight session id.
        session_id -> Nullable<Text>,
        /// Version of the stored record layout.
        schema_version -> Integer,
        /// File name of the imported image.
        filename -> Text,
        /// Category of the item.
        category -> Text,
        /// File extension.
        extension -> Text,
        /// Path of the stored file.
        file_path -> Text,
        /// Path of the generated thumbnail.
        thumbnail_url -> Nullable<Text>,
        /// Size of the original file in bytes.
        size_bytes -> BigInt,
        /// Size of the display copy in bytes.
        display_size_bytes -> Nullable<BigInt>,
        /// Width in pixels.
        width -> Nullable<BigInt>,
        /// Height in pixels.
        height -> Nullable<BigInt>,
        /// Width of the display copy in pixels.
        display_width -> Nullable<BigInt>,
        /// Height of the display copy in pixels.
        display_height -> Nullable<BigInt>,
        /// Southern bound in degrees latitude.
        bounds_south -> Nullable<Double>,
        /// Western bound in degrees longitude.
        bounds_west -> Nullable<Double>,
        /// Northern bound in degrees latitude.
        bounds_north -> Nullable<Double>,
        /// Eastern bound in degrees longitude.
        bounds_east -> Nullable<Double>,
        /// Width divided by height.
        aspect_ratio -> Nullable<Double>,
        /// Warnings raised during import (JSON).
        warnings -> Nullable<Text>,
        /// Technical metadata read from the file (JSON).
        technical_metadata -> Nullable<Text>,
        /// Import time (RFC 3339 text).
        imported_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Nullable<Text>,
    }
}

diesel::table! {
    /// Progress record of a background orthomosaic import.
    import_job (job_id) {
        /// Primary key of the import job.
        job_id -> Text,
        /// Lifecycle status.
        status -> Text,
        /// Current import stage.
        stage -> Text,
        /// Progress from 0 to 100.
        progress_percent -> Double,
        /// Latest progress message.
        message -> Text,
        /// Error message when the job failed.
        error -> Nullable<Text>,
        /// Id of the imported image once the job has finished.
        result_image_id -> Nullable<Text>,
        /// Creation time (RFC 3339 text).
        created_at -> Text,
        /// Last update time (RFC 3339 text).
        updated_at -> Text,
    }
}

diesel::joinable!(image -> session (session_id));

diesel::allow_tables_to_appear_in_same_query!(image, session);
