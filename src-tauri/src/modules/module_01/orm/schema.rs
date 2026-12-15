//! Typed projections over the existing Module 1 SQLite tables.

diesel::table! {
    project (id) {
        id -> Text,
        name -> Text,
        description -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    session (id) {
        id -> Text,
        project_id -> Text,
        name -> Text,
        date_start -> Nullable<Text>,
        date_end -> Nullable<Text>,
        status -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    image (id) {
        id -> Text,
        session_id -> Text,
        file_path -> Text,
        location_lat -> Nullable<Double>,
        location_lon -> Nullable<Double>,
        captured_at -> Nullable<Text>,
        gps_altitude_m -> Nullable<Double>,
        width -> Nullable<BigInt>,
        height -> Nullable<BigInt>,
        format -> Nullable<Text>,
        make -> Nullable<Text>,
        camera_model -> Nullable<Text>,
        source_path -> Nullable<Text>,
        content_hash -> Nullable<Text>,
        file_size -> Nullable<BigInt>,
        raw_sibling_id -> Nullable<Text>,
        analysis_ready -> Nullable<BigInt>,
        blur_score -> Nullable<Double>,
        is_blurry -> Nullable<BigInt>,
        heading_deg -> Nullable<Double>,
        exposure_status -> Nullable<Text>,
        focal_length_mm -> Nullable<Double>,
        focal_length_35mm -> Nullable<BigInt>,
        relative_altitude_m -> Nullable<Double>,
        gsd_m -> Nullable<Double>,
        gsd_source -> Nullable<Text>,
        heading_checked -> Nullable<BigInt>,
    }
}

diesel::joinable!(image -> session (session_id));
diesel::allow_tables_to_appear_in_same_query!(image, session);

diesel::table! {
    blur_queue (image_id) {
        image_id -> Text,
        session_id -> Text,
        queued_at -> Text,
    }
}

diesel::table! {
    blur_finalize_queue (session_id) {
        session_id -> Text,
        queued_at -> Text,
    }
}
