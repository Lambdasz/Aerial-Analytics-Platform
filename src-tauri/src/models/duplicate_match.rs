use serde::Serialize;

/// A retained image and the session that currently owns it.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateMatch {
    pub image_id: String,
    pub file_name: String,
    pub session_id: String,
    pub session_name: String,
}
