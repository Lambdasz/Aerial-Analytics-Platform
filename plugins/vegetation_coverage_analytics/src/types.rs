//! Domain types, data structures, and constants for Module 5.
//!
//! Pure data modeling without side-effects or external dependencies beyond serde.

use std::fmt;

/// Result type of the plugin.
pub type Result<T> = std::result::Result<T, PluginError>;

/// Errors the plugin can return.
#[derive(Debug)]
pub enum PluginError {
    /// A file operation failed.
    Io(String),
    /// A value is invalid.
    Value(String),
    /// The input file does not exist.
    FileNotFound(String),
}

impl fmt::Display for PluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PluginError::Io(m) => write!(f, "IO error: {m}"),
            PluginError::Value(m) => write!(f, "Invalid value: {m}"),
            PluginError::FileNotFound(m) => write!(f, "File not found: {m}"),
        }
    }
}

impl std::error::Error for PluginError {}

impl PluginError {
    /// Maps a Module 4 `AnalysisError` into a Module 5 `PluginError`. Pure.
    pub fn from_module4(err: rgb_vegetation::AnalysisError) -> Self {
        match err {
            rgb_vegetation::AnalysisError::FileNotFound(m) => Self::FileNotFound(m),
            rgb_vegetation::AnalysisError::Io(m) => Self::Io(m),
            rgb_vegetation::AnalysisError::UnsupportedFormat(m)
            | rgb_vegetation::AnalysisError::Value(m) => Self::Value(m),
        }
    }
}

/// Suggestion table from Module 4 — used when the payload omits a threshold.
pub const VALID_METHODS: [&str; 3] = ["ExG", "ExR", "VARI"];

pub use rgb_vegetation::RgbArray;

/// Binary vegetation mask: one byte per pixel, 0 or 1.
#[derive(Debug, Clone)]
pub struct BinaryMask {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// 1 for vegetation, 0 otherwise, row by row.
    pub data: Vec<u8>,
}

impl BinaryMask {
    /// Number of pixels.
    pub fn len(&self) -> usize {
        self.data.len()
    }

    /// Whether the mask has no pixels.
    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// Pixel index of a row/column pair, bounds-checked by the caller.
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.width + x]
    }
}

/// One NxN zonation cell: pixel window plus its coverage figures.
#[derive(Debug, Clone)]
pub struct GridCell {
    /// Row of the cell.
    pub row: usize,
    /// Column of the cell.
    pub col: usize,
    /// Left edge in pixels.
    pub x0: usize,
    /// Top edge in pixels.
    pub y0: usize,
    /// Right edge in pixels (exclusive).
    pub x1: usize,
    /// Bottom edge in pixels (exclusive).
    pub y1: usize,
    /// Coverage of the cell.
    pub coverage: Coverage,
}

/// Coverage figures for a pixel set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coverage {
    /// Number of pixels counted.
    pub total_pixels: usize,
    /// Number of vegetation pixels.
    pub vegetation_pixels: usize,
    /// Share of vegetation pixels in percent.
    pub coverage_percentage: f64,
}

/// Per-plot coverage result (Module 5 §5).
#[derive(Debug, Clone, PartialEq)]
pub struct PlotResult {
    /// Plot id.
    pub plot_id: String,
    /// Coverage of the plot.
    pub coverage: Coverage,
    /// Vegetation area in square metres, if the ground resolution is known.
    pub vegetation_area_sqm: Option<f64>,
    /// Coverage class of the plot.
    pub classification: String,
}

/// Aggregate comparison across plots (Module 5 §6).
#[derive(Debug, Clone, PartialEq)]
pub struct PlotComparison {
    /// Mean coverage across plots, if any.
    pub average_coverage: Option<f64>,
    /// Plot with the highest coverage, if any.
    pub highest_plot_id: Option<String>,
    /// Plot with the lowest coverage, if any.
    pub lowest_plot_id: Option<String>,
    /// Plot ids ordered from highest to lowest coverage.
    pub ranking: Vec<String>,
}
