//! Skema tabel Diesel ORM (`diesel::table!`) untuk Modul 03 (Map Explorer).
//!
//! Mendefinisikan delapan tabel milik Modul 03 (`aoi`, `annotation`, `layer`, `photo`,
//! `sp_result`, `sp_result_feature`, `ortho_image`, `import_job`) serta tiga tabel
//! baca-saja milik Modul 01 (`project`, `session`, `image`) untuk kebutuhan relasi.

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
        analysis_ready -> Nullable<Integer>,
        blur_score -> Nullable<Double>,
        is_blurry -> Nullable<Integer>,
        heading_deg -> Nullable<Double>,
        relative_altitude_m -> Nullable<Double>,
        gsd_m -> Nullable<Double>,
    }
}

diesel::table! {
    aoi (id) {
        id -> Text,
        project_id -> Nullable<Text>,
        session_id -> Nullable<Text>,
        name -> Text,
        aoi_type -> Nullable<Text>,
        calculated_area_sq_m -> Double,
        perimeter_m -> Double,
        geometry -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    annotation (id) {
        id -> Text,
        project_id -> Nullable<Text>,
        session_id -> Nullable<Text>,
        image_id -> Nullable<Text>,
        schema_version -> Integer,
        text -> Text,
        geometry -> Text,
        calculated_area_sq_m -> Nullable<Double>,
        calculated_length_m -> Nullable<Double>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    layer (id) {
        id -> Text,
        project_id -> Nullable<Text>,
        session_id -> Nullable<Text>,
        name -> Text,
        category -> Text,
        is_visible -> Integer,
        opacity -> Double,
        z_index -> BigInt,
        source_type -> Nullable<Text>,
        source_id -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    photo (id) {
        id -> Text,
        session_id -> Nullable<Text>,
        image_id -> Nullable<Text>,
        schema_version -> Integer,
        file_name -> Text,
        latitude -> Double,
        longitude -> Double,
        altitude_agl -> Double,
        heading_deg -> Double,
        thumbnail_path -> Text,
        created_at -> Text,
    }
}

diesel::table! {
    sp_result (layer_id) {
        layer_id -> Text,
        project_id -> Nullable<Text>,
        session_id -> Nullable<Text>,
        layer_name -> Text,
        display_preference -> Text,
        feature_count -> BigInt,
        concurrency_token -> Nullable<Text>,
        extra -> Text,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::table! {
    sp_result_feature (id) {
        id -> Text,
        layer_id -> Text,
        feature_index -> BigInt,
        source -> Text,
        geometry -> Text,
        properties -> Text,
        image_url -> Nullable<Text>,
        edited_fields -> Nullable<Text>,
        extra -> Text,
    }
}

diesel::table! {
    ortho_image (id) {
        id -> Text,
        project_id -> Nullable<Text>,
        session_id -> Nullable<Text>,
        schema_version -> Integer,
        filename -> Text,
        category -> Text,
        extension -> Text,
        file_path -> Text,
        thumbnail_url -> Nullable<Text>,
        size_bytes -> BigInt,
        display_size_bytes -> Nullable<BigInt>,
        width -> Nullable<BigInt>,
        height -> Nullable<BigInt>,
        display_width -> Nullable<BigInt>,
        display_height -> Nullable<BigInt>,
        bounds_south -> Nullable<Double>,
        bounds_west -> Nullable<Double>,
        bounds_north -> Nullable<Double>,
        bounds_east -> Nullable<Double>,
        aspect_ratio -> Nullable<Double>,
        warnings -> Nullable<Text>,
        technical_metadata -> Nullable<Text>,
        imported_at -> Text,
        updated_at -> Nullable<Text>,
    }
}

diesel::table! {
    import_job (job_id) {
        job_id -> Text,
        status -> Text,
        stage -> Text,
        progress_percent -> Double,
        message -> Text,
        error -> Nullable<Text>,
        result_image_id -> Nullable<Text>,
        created_at -> Text,
        updated_at -> Text,
    }
}

diesel::joinable!(session -> project (project_id));
diesel::joinable!(image -> session (session_id));
diesel::joinable!(aoi -> project (project_id));
diesel::joinable!(aoi -> session (session_id));
diesel::joinable!(annotation -> project (project_id));
diesel::joinable!(annotation -> session (session_id));
diesel::joinable!(annotation -> image (image_id));
diesel::joinable!(layer -> project (project_id));
diesel::joinable!(layer -> session (session_id));
diesel::joinable!(photo -> session (session_id));
diesel::joinable!(photo -> image (image_id));
diesel::joinable!(sp_result -> project (project_id));
diesel::joinable!(sp_result -> session (session_id));
diesel::joinable!(sp_result_feature -> sp_result (layer_id));
diesel::joinable!(ortho_image -> project (project_id));
diesel::joinable!(ortho_image -> session (session_id));
diesel::joinable!(import_job -> ortho_image (result_image_id));

diesel::allow_tables_to_appear_in_same_query!(
    project,
    session,
    image,
    aoi,
    annotation,
    layer,
    photo,
    sp_result,
    sp_result_feature,
    ortho_image,
    import_job,
);
