//! Diesel ORM table schema (`diesel::table!`) for Module 2's `plugin_image_result` table.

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
