#![allow(dead_code)]

//! Unified error types and `CommandError` conversions for Module 10.

use chrono::NaiveDateTime;
use thiserror::Error;

use crate::modules::module_01::error::SessionError;
use crate::plugin_manager::error::CommandError;

/// Errors produced by pure temporal change calculations.
#[derive(Debug, Error, PartialEq)]
pub enum TemporalChangeError {
    /// No image could be analysed.
    #[error("tidak ada citra yang dapat dianalisis")]
    EmptyObservations,

    /// Fewer than two observation periods were found.
    #[error("jumlah periode pengamatan kurang dari dua (ditemukan {found})")]
    InsufficientPeriods {
        /// Number of periods found.
        found: usize,
    },

    /// The "after" observation is not later than the "before" one.
    #[error("waktu 'after' ({after}) harus lebih akhir daripada 'before' ({before})")]
    NonChronologicalPeriods {
        /// Time of the earlier observation.
        before: NaiveDateTime,
        /// Time of the later observation.
        after: NaiveDateTime,
    },

    /// A value is NaN or infinite.
    #[error("nilai {value} bukan angka yang valid")]
    NonFiniteValue {
        /// The offending value.
        value: f64,
    },

    /// A coverage percentage lies outside 0 to 100.
    #[error("nilai tutupan vegetasi {value}% di luar rentang 0-100%")]
    CoverageOutOfRange {
        /// The offending percentage.
        value: f64,
    },

    /// The two periods do not cover the same locations.
    #[error(
        "lokasi pada kedua periode harus sama (hanya di before: {only_before:?}, hanya di after: {only_after:?})"
    )]
    MismatchedLocations {
        /// Locations present only in the "before" period.
        only_before: Vec<String>,
        /// Locations present only in the "after" period.
        only_after: Vec<String>,
    },

    /// An observed value is negative.
    #[error(
        "nilai pengamatan untuk lokasi '{location_id}' tidak boleh negatif (ditemukan {value})"
    )]
    NegativeObservationValue {
        /// Location with the negative value.
        location_id: String,
        /// The offending value.
        value: f64,
    },

    /// A magnitude is negative.
    #[error("magnitude tidak boleh negatif (ditemukan {value})")]
    NegativeMagnitude {
        /// The offending magnitude.
        value: f64,
    },

    /// A threshold is negative.
    #[error("threshold tidak boleh negatif (ditemukan {value})")]
    NegativeThreshold {
        /// The offending threshold.
        value: f64,
    },

    /// The medium and high magnitude bounds are not in order.
    #[error(
        "batas klasifikasi magnitude tidak valid (medium {medium} harus >= 0 dan <= high {high})"
    )]
    InvalidMagnitudeThresholds {
        /// Lower bound of the medium class.
        medium: f64,
        /// Lower bound of the high class.
        high: f64,
    },
}

/// Errors produced while validating and comparing Module 7 (`tree-detection-counting`) runs.
#[derive(Debug, Clone, Error, PartialEq)]
pub enum TreeComparisonError {
    /// No tree detection result is stored for one of the images.
    #[error(
        "no '{plugin_id}' result recorded for {side} image '{image_id}'",
        plugin_id = "tree-detection-counting"
    )]
    MissingResult {
        /// Which image: `before` or `after`.
        side: &'static str,
        /// Id of the image without a result.
        image_id: String,
    },

    /// The stored run did not finish successfully.
    #[error("{side} tree detection run has non-success execution_status '{status}' (ignored)")]
    NonSuccessStatus {
        /// Which image: `before` or `after`.
        side: &'static str,
        /// The stored execution status.
        status: String,
    },

    /// The run used the placeholder detector, whose output is not real.
    #[error(
        "{side} tree detection run used '{detector}' placeholder detector (ignored)",
        detector = "stub"
    )]
    StubDetectorRejected {
        /// Which image: `before` or `after`.
        side: &'static str,
    },

    /// A required metric is missing or not a valid number.
    #[error("{side} tree detection metric '{field}' is missing or invalid")]
    InvalidMetric {
        /// Which image: `before` or `after`.
        side: &'static str,
        /// Name of the missing or invalid metric.
        field: &'static str,
    },

    /// The two runs used different models.
    #[error("tree detection model mismatch between Before ('{before}') and After ('{after}')")]
    ModelMismatch {
        /// Model of the "before" run.
        before: String,
        /// Model of the "after" run.
        after: String,
    },

    /// The two runs used different confidence thresholds.
    #[error(
        "tree detection confidence_threshold mismatch between Before ({before:.2}) and After ({after:.2})"
    )]
    ConfidenceThresholdMismatch {
        /// Threshold of the "before" run.
        before: f64,
        /// Threshold of the "after" run.
        after: f64,
    },

    /// The density unit is neither `per_ha` nor `per_m2`.
    #[error("unsupported tree_density_unit '{unit}' (expected 'per_ha' or 'per_m2')")]
    UnsupportedDensityUnit {
        /// The stored unit.
        unit: String,
    },
}

/// Errors produced while measuring pixel-based vegetation coverage.
#[derive(Debug, Error)]
pub enum CoverageError {
    /// The image could not be read.
    #[error("gagal membaca citra '{path}': {source}")]
    ReadImage {
        /// Path of the image.
        path: String,
        /// The decoding error.
        #[source]
        source: image::ImageError,
    },

    /// The image has no RGB pixels.
    #[error("citra tidak memiliki piksel RGB")]
    EmptyImage,
}

/// Errors produced during spatial change detection.
#[derive(Debug, Error)]
pub enum SpatialChangeError {
    /// The image could not be read.
    #[error("gagal membaca citra '{path}': {source}")]
    ReadImage {
        /// Path of the image.
        path: String,
        /// The decoding error.
        #[source]
        source: image::ImageError,
    },
    /// The image has no pixels.
    #[error("citra tidak memiliki piksel")]
    EmptyImage,
    /// An observation lacks GPS or altitude, so it cannot be placed on the map.
    #[error("observasi tidak memiliki GPS dan/atau altitude, tidak bisa dipetakan")]
    MissingGeoreference,
    /// The two images do not overlap.
    #[error("kedua citra tidak saling bertampalan (bounds tidak beririsan)")]
    NoOverlap,
}

/// Combined error for single-session vegetation change analysis.
#[derive(Debug, Error)]
pub enum VegetationAnalysisError {
    /// A temporal calculation failed.
    #[error(transparent)]
    Temporal(#[from] TemporalChangeError),

    /// Coverage measurement failed.
    #[error(transparent)]
    Coverage(#[from] CoverageError),
}

impl VegetationAnalysisError {
    /// Stable error code sent to the frontend.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Temporal(_) => "TEMPORAL_ANALYSIS_ERROR",
            Self::Coverage(_) => "VEGETATION_COVERAGE_ERROR",
        }
    }

    /// Converts the error into the command error returned over IPC.
    pub fn into_command_error(self) -> CommandError {
        CommandError {
            code: self.code().to_string(),
            message: self.to_string(),
        }
    }
}

/// Maps a poisoned-lock error to a command error.
pub fn lock_err(error: impl std::fmt::Display) -> CommandError {
    SessionError::LockPoisoned(error.to_string()).into()
}

/// Maps a storage error to a `TEMPORAL_STORAGE_ERROR` command error.
pub fn storage_err(error: impl std::fmt::Display) -> CommandError {
    CommandError {
        code: "TEMPORAL_STORAGE_ERROR".to_string(),
        message: error.to_string(),
    }
}

impl From<TemporalChangeError> for CommandError {
    fn from(error: TemporalChangeError) -> Self {
        Self {
            code: "TEMPORAL_ANALYSIS_ERROR".to_string(),
            message: error.to_string(),
        }
    }
}

impl From<CoverageError> for CommandError {
    fn from(error: CoverageError) -> Self {
        Self {
            code: "VEGETATION_COVERAGE_ERROR".to_string(),
            message: error.to_string(),
        }
    }
}

impl From<SpatialChangeError> for CommandError {
    fn from(error: SpatialChangeError) -> Self {
        Self {
            code: "TEMPORAL_SPATIAL_ERROR".to_string(),
            message: error.to_string(),
        }
    }
}

impl From<TreeComparisonError> for CommandError {
    fn from(error: TreeComparisonError) -> Self {
        Self {
            code: "TEMPORAL_TREE_COMPARISON_ERROR".to_string(),
            message: error.to_string(),
        }
    }
}
