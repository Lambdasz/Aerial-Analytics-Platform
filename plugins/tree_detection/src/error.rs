//! Errors that end a run. The shell turns every one of them into a `failure`
//! result file, so a failing run never crashes the host.

use std::fmt;

pub type Result<T> = std::result::Result<T, PluginError>;

#[derive(Debug, Clone, PartialEq)]
pub enum PluginError {
    /// The payload or a parameter is missing or malformed.
    InvalidInput(String),
    /// The image extension is not one the plugin reads.
    UnsupportedFormat(String),
    /// A plot or AOI boundary is not a GeoJSON Polygon/MultiPolygon.
    InvalidGeometry(String),
    /// Density was requested for an area of 0 m² or less.
    ZeroArea(f64),
    /// A file could not be read or written.
    Io(String),
    /// The DeepForest bridge could not run or reported an error.
    Bridge(String),
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidInput(m) => write!(f, "Invalid input: {m}"),
            Self::UnsupportedFormat(m) => write!(f, "Unsupported format: {m}"),
            Self::InvalidGeometry(m) => write!(f, "Invalid geometry: {m}"),
            Self::ZeroArea(area) => write!(f, "Cannot compute density for an area of {area} m²"),
            Self::Io(m) => write!(f, "I/O error: {m}"),
            Self::Bridge(m) => write!(f, "DeepForest bridge: {m}"),
        }
    }
}

impl std::error::Error for PluginError {}
