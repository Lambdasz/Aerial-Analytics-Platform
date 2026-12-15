//! Typed projections over the Module 1 SQLite tables.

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

diesel::table! {
    schema_migration (name) {
        name -> Text,
    }
}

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

diesel::table! {
    drone_profile (id) {
        id -> Text,
        make_key -> Text,
        model_key -> Text,
        firmware_key -> Text,
        make -> Text,
        model -> Text,
        firmware -> Nullable<Text>,
        recipe_yaml -> Text,
        source -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    drone_contribution (id) {
        id -> Text,
        profile_id -> Text,
        payload_yaml -> Text,
        contributor_kind -> Text,
        contributor_name -> Nullable<Text>,
        status -> Text,
        created_at -> Text,
    }
}

diesel::joinable!(image -> session (session_id));
diesel::joinable!(blur_queue -> image (image_id));
diesel::allow_tables_to_appear_in_same_query!(
    image,
    session,
    blur_queue,
    blur_finalize_queue,
    schema_migration,
    drone_profile,
    drone_contribution
);
