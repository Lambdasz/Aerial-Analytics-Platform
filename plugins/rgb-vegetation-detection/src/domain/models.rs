//! Tipe data citra, statistik, dan error analisis.

use std::fmt;

/// Citra RGB: piksel disimpan row-major, tiap piksel `[r, g, b]` bertipe f64.
#[derive(Debug, Clone, PartialEq)]
pub struct RgbArray {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[f64; 3]>,
}

#[derive(Debug)]
pub enum AnalysisError {
    FileNotFound(String),
    UnsupportedFormat(String),
    Value(String),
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

pub type Result<T> = std::result::Result<T, AnalysisError>;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GreenStats {
    pub mean_green: f64,
    pub std_green: f64,
    pub max_green: f64,
}
