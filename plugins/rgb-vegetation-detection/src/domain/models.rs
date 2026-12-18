//! Tipe data citra, statistik, dan error analisis.

use std::fmt;

/// Citra RGB: piksel disimpan row-major, tiap piksel `[r, g, b]` bertipe f64.
#[derive(Debug, Clone, PartialEq)]
pub struct RgbArray {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// RGB values per pixel, row by row.
    pub pixels: Vec<[f64; 3]>,
}

/// Errors the analysis can return.
#[derive(Debug)]
pub enum AnalysisError {
    /// The input file does not exist.
    FileNotFound(String),
    /// The input file type is not supported.
    UnsupportedFormat(String),
    /// A value is invalid.
    Value(String),
    /// A file operation failed.
    Io(String),
}

impl fmt::Display for AnalysisError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FileNotFound(m) => write!(f, "FileNotFoundError: {m}"),
            Self::UnsupportedFormat(m) | Self::Value(m) => write!(f, "ValueError: {m}"),
            Self::Io(m) => write!(f, "OSError: {m}"),
        }
    }
}

impl std::error::Error for AnalysisError {}

/// Result type of the analysis.
pub type Result<T> = std::result::Result<T, AnalysisError>;

/// Statistics of the green channel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GreenStats {
    /// Mean green value.
    pub mean_green: f64,
    /// Standard deviation of the green values.
    pub std_green: f64,
    /// Largest green value.
    pub max_green: f64,
}
