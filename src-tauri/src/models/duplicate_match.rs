use serde::Serialize;

/// A retained image and the session that currently owns it.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateMatch {
    /// Id of the analysed image.
    pub image_id: String,
    /// File name.
    pub file_name: String,
    /// Owning flight session id.
    pub session_id: String,
    /// Session name.
    pub session_name: String,
}
