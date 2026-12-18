//! Data model definitions for the Module 1 image import pipeline and
//! extracted image metadata.
//!
//! This file holds two related but distinct families of types:
//! - **Import pipeline types** ([`ContentHash`], [`SessionTarget`],
//!   [`ImportRequest`], [`ImportCandidate`], [`DuplicateFlag`],
//!   [`RejectedFile`], [`ImportReport`],
//!   [`ImportError`]) — describe an in-flight import operation, before any
//!   image has become a persisted record.
//! - **Format/metadata types** ([`ImageFormat`], [`ImageMetadata`]) — the
//!   EXIF/XMP-derived data extracted from a source file during import.
//!
//! Neither family is the canonical persisted image record; that's
//! [`crate::models::session::Image`]. Once an [`ImportCandidate`] is
//! successfully imported, its extracted [`ImageMetadata`] is folded into a
//! `models::session::Image` for storage.

use chrono::NaiveDateTime;
use serde::{Deserialize, Serialize};

/// SHA-256 of the raw file bytes, lowercase hex.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContentHash(pub String);

/// Which session an [`ImportRequest`] should import into.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionTarget {
    /// Import into a session that already exists.
    Existing {
        /// Id of the session.
        id: String,
    },
    /// Create a new session with `label` as part of this import.
    New {
        /// Id for the new session.
        id: String,
        /// Name of the new session.
        label: String,
    },
}

/// One import operation over a set of picked files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportRequest {
    /// `true` = user picked a folder (I/O scans jpeg/dng). `false` = user picked image files.
    pub from_folder: bool,
    /// Session this import will land in.
    pub session: SessionTarget,
    /// Files picked (or discovered, if `from_folder`) for this import.
    pub candidates: Vec<ImportCandidate>,
}

/// One file offered for import, with enough pre-read data to classify it
/// without further disk access.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportCandidate {
    /// Client-generated id used to correlate this candidate with its result.
    pub id: String,
    /// Absolute path to the source file on disk.
    pub source_path: String,
    /// File name as it will appear in the destination session folder.
    pub file_name: String,
    /// First ≥16 bytes of the file. Used only for JPEG/DNG magic sniff, not EXIF.
    pub header: Vec<u8>,
    /// SHA-256 of the full file, used for duplicate detection.
    pub content_hash: ContentHash,
}

/// A candidate whose content hash matches another image.
///
/// In [`ImportReport::duplicates`], `existing_image_id` is a persisted image
/// id or the id of an earlier candidate that is being imported.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DuplicateFlag {
    /// Original path the file was imported from.
    pub source_path: String,
    /// Id of the image already in the library with the same content.
    pub existing_image_id: String,
    /// Hash of the file content, used to detect duplicates.
    pub content_hash: ContentHash,
}

/// A candidate that could not be imported, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RejectedFile {
    /// Original path the file was imported from.
    pub source_path: String,
    /// Why the file was rejected.
    pub reason: ImportError,
}

/// An imported image whose extracted metadata lacks required fields.
///
/// The image stays imported (its id is still in
/// [`ImportReport::imported_image_ids`]); this flag tells the frontend and
/// Image Quality Checking to display it as "incomplete metadata".
/// `missing` holds required field names from
/// `crate::modules::module_01::metadata_extractor::REQUIRED_METADATA_FIELDS`. When extraction
/// was attempted but failed (corrupt or unreadable metadata), the I/O layer
/// records a default (all-`None`) metadata value, so the flag lists every
/// required field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncompleteMetadataFlag {
    /// `ImportCandidate.id` of the imported image.
    pub candidate_id: String,
    /// Absolute source path, for display and correlation.
    pub source_path: String,
    /// Required field names absent from the extracted metadata.
    pub missing: Vec<String>,
}

/// A recoverable problem encountered during scanning or metadata extraction.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportWarning {
    /// Original path the file was imported from.
    pub source_path: String,
    /// Why the warning was raised.
    pub reason: String,
}

/// Outcome of one [`ImportRequest`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ImportReport {
    /// Session the import landed in (created or existing, per [`SessionTarget`]).
    pub session_id: String,
    /// Ids of images successfully imported.
    pub imported_image_ids: Vec<String>,
    /// Candidates skipped because they duplicate an existing project image.
    pub duplicates: Vec<DuplicateFlag>,
    /// Candidates that failed to import, with reasons.
    pub rejected: Vec<RejectedFile>,
    /// Files imported with a warning.
    #[serde(default)]
    pub warnings: Vec<ImportWarning>,
    /// Ids of imported images that need a raw decode before analysis: DNG
    /// files with no same-stem JPEG to stand in for them.
    ///
    /// They are imported and listed in [`Self::imported_image_ids`] — this
    /// only tells the UI they cannot be sent to a plugin yet. A DNG with a
    /// same-stem JPEG is not listed: the JPEG is its analysis input.
    #[serde(default)]
    pub not_analysis_ready: Vec<String>,
}

/// Reasons an import operation or a single candidate within it can fail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportError {
    /// The request contained no candidates.
    NoImagesFound,
    /// `session_id` does not reference an existing session.
    SessionNotFound {
        /// The missing session id.
        session_id: String,
    },
    /// Legacy serialized error retained for readers of earlier import reports.
    NotImplemented {
        /// Path of the file.
        path: String,
    },
    /// File name cannot be used as a destination name: it is empty, `.`,
    /// `..`, or ends in a path separator, so no basename can be derived
    /// from it. This is a naming problem, not a format problem — kept
    /// separate from [`ImportError::UnsupportedFormat`] so the UI reports
    /// the real cause instead of misleading the user about the file format.
    InvalidFileName {
        /// Path of the file.
        path: String,
    },
    /// `content_hash` is empty, so the file's content was never hashed
    /// (for example the read failed). It cannot be deduplicated, and an
    /// empty value would make unrelated files look identical.
    MissingContentHash {
        /// Path of the file.
        path: String,
    },
    /// Extension is not jpeg/jpg/dng (or missing). `extension` has no leading dot.
    ///
    /// Also used as a defensive fallback by `module_01::image_importer::classify_file`
    /// when the format detector fails in a way its contract says can't happen;
    /// in that case `extension` isn't necessarily the actual cause.
    UnsupportedFormat {
        /// Path of the file.
        path: String,
        /// File extension without the leading dot.
        extension: String,
    },
    /// Extension is jpeg/dng but `header` magic does not match.
    MagicMismatch {
        /// Path of the file.
        path: String,
    },
    /// The file has a JPEG signature but its data stops before the
    /// end-of-image marker (an interrupted copy or download), so decoding it
    /// would analyse grey padding instead of the photo. `reason` says where
    /// the structure breaks.
    DamagedImage {
        /// Path of the file.
        path: String,
        /// What went wrong.
        reason: String,
    },
    /// The picked path is not a regular file: a folder, a FIFO, or a device
    /// node. Reported separately from [`ImportError::CopyFailed`] because
    /// nothing was copied — the user picked the wrong kind of path.
    NotAFile {
        /// Path of the file.
        path: String,
    },
    /// Copying the source into the project's library failed. `path` is the
    /// source path the user picked when it is known, and `reason` says what
    /// went wrong. The failed file leaves no row and no half-written copy
    /// behind.
    CopyFailed {
        /// Path of the file.
        path: String,
        /// What went wrong.
        reason: String,
    },
    /// The copy exists, but the database row could not be written. The copy
    /// is deleted again, so this is a database problem rather than a file
    /// problem — reported separately from [`ImportError::CopyFailed`] so the
    /// UI does not blame the image.
    RecordFailed {
        /// Path of the file.
        path: String,
        /// What went wrong.
        reason: String,
    },
    /// The destination name is already taken by a file that appeared after
    /// the plan was made. The import never overwrites: re-plan with the new
    /// folder contents to get a name-conflict prompt.
    DestinationExists {
        /// Path of the file.
        path: String,
    },
    /// The image cannot be handed to a plugin: it is a DNG with no
    /// same-stem JPEG, and Module 1 does not decode DNG pixels.
    NotAnalysisReady {
        /// Id of the image.
        image_id: String,
    },
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoImagesFound => f.write_str("no importable images were found"),
            Self::SessionNotFound { session_id } => {
                write!(f, "session '{session_id}' does not exist")
            }
            Self::NotImplemented { path } => {
                write!(f, "import is not implemented for '{path}' yet")
            }
            Self::InvalidFileName { path } => {
                write!(f, "'{path}' has no usable file name")
            }
            Self::MissingContentHash { path } => {
                write!(f, "'{path}' could not be read for hashing")
            }
            Self::UnsupportedFormat { path, extension } => {
                write!(
                    f,
                    "'{path}' is not a JPEG or DNG file (extension '.{extension}')"
                )
            }
            Self::MagicMismatch { path } => {
                write!(f, "'{path}' does not contain a valid JPEG or DNG signature")
            }
            Self::DamagedImage { path, reason } => {
                write!(f, "'{path}' is damaged: {reason}")
            }
            Self::NotAFile { path } => {
                write!(f, "'{path}' is not a file")
            }
            Self::CopyFailed { path, reason } => {
                write!(f, "could not copy '{path}': {reason}")
            }
            Self::RecordFailed { path, reason } => {
                write!(f, "could not record '{path}': {reason}")
            }
            Self::DestinationExists { path } => {
                write!(f, "'{path}' already exists in the library")
            }
            Self::NotAnalysisReady { image_id } => {
                write!(f, "image '{image_id}' cannot be analysed")
            }
        }
    }
}

impl std::error::Error for ImportError {}

impl ImportError {
    /// Returns a short error code for client-side programmatic matching.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoImagesFound => "NO_IMAGES_FOUND",
            Self::SessionNotFound { .. } => "SESSION_NOT_FOUND",
            Self::NotImplemented { .. } => "NOT_IMPLEMENTED",
            Self::InvalidFileName { .. } => "INVALID_FILE_NAME",
            Self::MissingContentHash { .. } => "MISSING_CONTENT_HASH",
            Self::UnsupportedFormat { .. } => "UNSUPPORTED_FORMAT",
            Self::MagicMismatch { .. } => "MAGIC_MISMATCH",
            Self::DamagedImage { .. } => "DAMAGED_IMAGE",
            Self::NotAFile { .. } => "NOT_A_FILE",
            Self::CopyFailed { .. } => "COPY_FAILED",
            Self::RecordFailed { .. } => "RECORD_FAILED",
            Self::DestinationExists { .. } => "DESTINATION_EXISTS",
            Self::NotAnalysisReady { .. } => "IMAGE_NOT_READY",
        }
    }
}

/// Supported image file formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImageFormat {
    /// JPEG compressed image.
    Jpeg,
    /// DNG (Digital Negative) raw image.
    Dng,
}

impl ImageFormat {
    /// Recognizes the canonical database spellings. Legacy rows can lack a format.
    pub fn from_db(raw: &str) -> Option<Self> {
        match raw {
            "jpeg" => Some(Self::Jpeg),
            "dng" => Some(Self::Dng),
            _ => None,
        }
    }

    /// Lowercase name used in the database and plugin payloads.
    pub fn as_str(self) -> &'static str {
        match self {
            ImageFormat::Jpeg => "jpeg",
            ImageFormat::Dng => "dng",
        }
    }
}

/// Complete metadata for a single aerial RGB image.
///
/// Fields are populated from EXIF and XMP DJI tags when available.
/// All fields are `Option<T>` because not every image contains every tag
/// (e.g. a non-DJI drone will lack XMP flight data).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageMetadata {
    // --- geolocation ---
    /// GPS latitude in decimal degrees (south is negative).
    pub gps_latitude: Option<f64>,

    /// GPS longitude in decimal degrees (west is negative).
    pub gps_longitude: Option<f64>,

    /// GPS altitude in metres above sea level from EXIF.
    /// Negative when `GPSAltitudeRef` indicates below sea level.
    pub gps_altitude_m: Option<f64>,

    /// Absolute altitude in metres from XMP DJI tag (barometer or
    /// ellipsoid RTK, depending on drone model).
    pub absolute_altitude_m: Option<f64>,

    /// Camera heading/yaw in degrees clockwise from true north
    /// (EXIF `GPSImgDirection`). Needed to rotate ground footprints.
    pub heading_deg: Option<f64>,

    // --- timestamp ---
    /// Date and time when the image was captured (EXIF `DateTimeOriginal`).
    pub date_time_original: Option<NaiveDateTime>,

    // --- dimensions ---
    /// Image width in pixels (from JPEG header or DNG IFD0).
    pub width: Option<u32>,

    /// Image height in pixels.
    pub height: Option<u32>,

    // --- imagery ---
    /// Detected image format.
    pub format: Option<ImageFormat>,

    /// Camera manufacturer (e.g. `"DJI"`, `"Sony"`).
    pub make: Option<String>,

    /// Camera model name (e.g. `"Mavic 3"`, `"ILCE-7RM4"`).
    pub camera_model_name: Option<String>,

    /// Exposure time in seconds (e.g. `0.001` for 1/1000 s).
    pub exposure_time_s: Option<f64>,

    /// F-number (aperture) of the lens (e.g. `2.8`).
    pub f_number: Option<f32>,

    /// ISO sensitivity value.
    pub iso: Option<u32>,

    /// Actual focal length in millimetres.
    pub focal_length_mm: Option<f32>,

    /// 35 mm equivalent focal length.
    pub focal_length_35mm: Option<u16>,

    /// Raw flash fire code (bitfield). Meaning is vendor-specific.
    pub flash: Option<u16>,

    /// Raw white balance code. Meaning is vendor-specific.
    pub white_balance: Option<u16>,

    /// Raw metering mode code. Meaning is vendor-specific.
    pub metering_mode: Option<u16>,

    /// Raw exposure mode code. Meaning is vendor-specific.
    pub exposure_mode: Option<u16>,

    /// Digital zoom ratio (1.0 = no zoom).
    pub digital_zoom_ratio: Option<f32>,

    /// Raw color space code (e.g. sRGB = 1).
    pub color_space: Option<u16>,

    /// ExifImageOrientation value (1–8).
    pub orientation: Option<u16>,

    // --- flight (XMP DJI) ---
    /// Relative altitude in metres above take-off point (XMP DJI `RelativeAltitude`).
    pub relative_altitude_m: Option<f64>,

    /// Gimbal roll angle in degrees (XMP DJI `GimbalRollDegree`).
    pub gimbal_roll_degree: Option<f32>,

    /// Gimbal yaw angle in degrees (XMP DJI `GimbalYawDegree`).
    pub gimbal_yaw_degree: Option<f32>,

    /// Gimbal pitch angle in degrees (XMP DJI `GimbalPitchDegree`).
    pub gimbal_pitch_degree: Option<f32>,

    /// Aircraft roll angle in degrees (XMP DJI `FlightRollDegree`).
    pub flight_roll_degree: Option<f32>,

    /// Aircraft yaw angle in degrees (XMP DJI `FlightYawDegree`).
    pub flight_yaw_degree: Option<f32>,

    /// Aircraft pitch angle in degrees (XMP DJI `FlightPitchDegree`).
    pub flight_pitch_degree: Option<f32>,

    /// Aircraft horizontal speed along X axis in m/s (XMP DJI `FlightXSpeed`).
    pub flight_x_speed: Option<f32>,

    /// Aircraft horizontal speed along Y axis in m/s (XMP DJI `FlightYSpeed`).
    pub flight_y_speed: Option<f32>,

    /// Aircraft vertical speed in m/s (XMP DJI `FlightZSpeed`).
    pub flight_z_speed: Option<f32>,
}
