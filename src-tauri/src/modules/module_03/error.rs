//! Berkas ini mendefinisikan tipe error terpadu untuk Map Controller (Modul 3).
//!
//! Tipe Error yang Didefinisikan:
//! - `MapControllerError`: Enum error domain untuk operasi peta, geometri, dan persistensi I/O.
//! - `OrthoImportError`: Enum error terperinci untuk alur impor citra orthomosaic dan GeoTIFF.

use thiserror::Error;

/// Domain error for map controller operations.
///
/// Maps to `CommandError` for transmission to the frontend via Tauri IPC.
#[derive(Error, Debug)]
pub enum MapControllerError {
    /// The provided geometry failed validation (e.g. self-intersecting ring,
    /// invalid coordinate bounds).
    #[error("invalid geometry: {0}")]
    InvalidGeometry(String),

    /// An I/O operation failed while reading or writing map data.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// A JSON serialization or deserialization failed.
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// A storage or transaction operation failed.
    #[error("Storage error: {0}")]
    StorageError(String),

    /// Requested resource was not found.
    #[error("Not found: {0}")]
    NotFound(String),

    /// Kesalahan khusus alur impor citra orthomosaic.
    #[error(transparent)]
    OrthoImport(#[from] OrthoImportError),
}

impl MapControllerError {
    /// Returns a short error code for client-side programmatic matching.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidGeometry(_) => "INVALID_GEOMETRY",
            Self::Io(_) => "IO_ERROR",
            Self::Serialization(_) => "SERIALIZATION_ERROR",
            Self::StorageError(_) => "STORAGE_ERROR",
            Self::NotFound(_) => "NOT_FOUND",
            Self::OrthoImport(err) => err.code(),
        }
    }
}

impl From<MapControllerError> for crate::plugin_manager::error::CommandError {
    /// Converts a [`MapControllerError`] into a Tauri `CommandError`.
    fn from(err: MapControllerError) -> Self {
        crate::plugin_manager::error::CommandError {
            code: err.code().to_string(),
            message: err.to_string(),
        }
    }
}

impl From<diesel::result::Error> for MapControllerError {
    /// Converts a Diesel ORM error into a [`MapControllerError::StorageError`].
    fn from(err: diesel::result::Error) -> Self {
        MapControllerError::StorageError(format!("SQLite ORM error: {err}"))
    }
}

/// Kesalahan spesifik pada alur impor citra orthomosaic dual-mode (Opsi A dan Opsi B).
#[derive(Error, Debug, Clone, PartialEq)]
pub enum OrthoImportError {
    /// Format berkas tidak dikenali atau tidak didukung.
    #[error("Unrecognized or unsupported file format: {0}")]
    FormatTidakDidukung(String),

    /// Kompresi TIFF tidak didukung (mis. JPEG-in-TIFF kompleks atau WebP).
    #[error("Unsupported TIFF compression '{0}'")]
    KompresiTidakDidukung(String),

    /// Berkas terpotong atau korup.
    #[error("Image file is corrupted or incomplete: {0}")]
    FileKorup(String),

    /// Dimensi, resolusi, atau ukuran berkas melampaui batas aman.
    #[error("Exceeds safety limit: {message}")]
    MelebihiBatas {
        width: u32,
        height: u32,
        max_dimension: u32,
        message: String,
    },

    /// Koordinat WGS84 tidak valid (mis. south >= north atau west >= east).
    #[error("Invalid coordinate bounds: {0}")]
    KoordinatTidakValid(String),

    /// Kode CRS belum didukung oleh converter murni.
    #[error("Image coordinate reference system ({0}) is not automatically supported")]
    CrsTidakDidukung(String),

    /// Berkas memuat nilai rotasi/shear affine non-nol.
    #[error("Image contains rotation/shear ({0} rad). The map only supports north-up imagery")]
    RotasiTidakDidukung(f64),

    /// Ruang hard disk tidak mencukupi.
    #[error("Insufficient disk space: {0}")]
    DiskPenuh(String),

    /// Ada job impor lain yang sedang aktif.
    #[error("Another import process is already running (Job ID: {0})")]
    JobSedangBerjalan(String),

    /// Proses dibatalkan oleh pengguna via tombol Batalkan.
    #[error("Image import process was cancelled by the user")]
    Dibatalkan,

    /// Instansi aplikasi lain sedang berjalan dan memegang kunci eksklusif.
    #[error("Another application instance is already running: {0}")]
    AplikasiSudahBerjalan(String),

    /// Kesalahan internal tak terduga.
    #[error("An internal error occurred: {0}")]
    InternalError(String),
}

impl OrthoImportError {
    /// Mengembalikan kode error standar untuk matching programmatic di frontend.
    pub fn code(&self) -> &'static str {
        match self {
            Self::FormatTidakDidukung(_) => "FORMAT_TIDAK_DIDUKUNG",
            Self::KompresiTidakDidukung(_) => "KOMPRESI_TIDAK_DIDUKUNG",
            Self::FileKorup(_) => "FILE_KORUP",
            Self::MelebihiBatas { .. } => "MELEBIHI_BATAS",
            Self::KoordinatTidakValid(_) => "KOORDINAT_TIDAK_VALID",
            Self::CrsTidakDidukung(_) => "CRS_TIDAK_DIDUKUNG",
            Self::RotasiTidakDidukung(_) => "ROTASI_TIDAK_DIDUKUNG",
            Self::DiskPenuh(_) => "DISK_PENUH",
            Self::JobSedangBerjalan(_) => "JOB_SEDANG_BERJALAN",
            Self::AplikasiSudahBerjalan(_) => "APLIKASI_SUDAH_BERJALAN",
            Self::Dibatalkan => "DIBATALKAN",
            Self::InternalError(_) => "INTERNAL_ERROR",
        }
    }

    /// Mengembalikan pesan ramah pengguna (English fallback) sesuai matriks desain.
    pub fn user_friendly_message(&self) -> String {
        match self {
            Self::FormatTidakDidukung(_) => {
                "Unrecognized or unsupported file format. Please use TIFF, Baseline JPEG, or PNG in RGB/RGBA color format.".to_string()
            }
            Self::KompresiTidakDidukung(kompresi) => {
                format!(
                    "TIFF compression '{}' is not supported by the pure Rust decoder. Please re-export the file using Deflate, LZW, or Uncompressed (Tiled GeoTIFF).",
                    kompresi
                )
            }
            Self::FileKorup(_) => {
                "The image file is corrupted or incomplete and cannot be processed.".to_string()
            }
            Self::MelebihiBatas { message, .. } => message.clone(),
            Self::KoordinatTidakValid(_) => {
                "Invalid coordinate bounds: South latitude must be less than North latitude, and West longitude must be less than East longitude.".to_string()
            }
            Self::CrsTidakDidukung(crs) => {
                format!(
                    "Image coordinate reference system ({}) is not automatically supported. You can enter WGS84 bounding coordinates manually.",
                    crs
                )
            }
            Self::RotasiTidakDidukung(_) => {
                "The image contains rotation or shear. The map only supports north-up imagery."
                    .to_string()
            }
            Self::DiskPenuh(req) => {
                format!(
                    "Insufficient disk space. At least {} of free space is required.",
                    req
                )
            }
            Self::JobSedangBerjalan(_) => {
                "Another import process is already running. Please wait for it to finish or cancel the active job.".to_string()
            }
            Self::AplikasiSudahBerjalan(_) => {
                "Another application instance is already running. Save and import operations are restricted to prevent data conflicts.".to_string()
            }
            Self::Dibatalkan => "The image import process was cancelled by the user.".to_string(),
            Self::InternalError(d) => {
                format!("An internal error occurred while processing the image: {}", d)
            }
        }
    }
}

impl From<OrthoImportError> for crate::plugin_manager::error::CommandError {
    /// Converts an [`OrthoImportError`] into a user-friendly Tauri `CommandError`.
    fn from(err: OrthoImportError) -> Self {
        crate::plugin_manager::error::CommandError {
            code: err.code().to_string(),
            message: err.user_friendly_message(),
        }
    }
}

impl From<tiff::TiffError> for OrthoImportError {
    /// Converts a [`tiff::TiffError`] into an [`OrthoImportError`].
    fn from(err: tiff::TiffError) -> Self {
        match err {
            tiff::TiffError::FormatError(e) => {
                OrthoImportError::FileKorup(format!("Corrupted or invalid TIFF file: {}", e))
            }
            tiff::TiffError::UnsupportedError(e) => match e {
                tiff::TiffUnsupportedError::UnsupportedCompressionMethod(c) => {
                    OrthoImportError::KompresiTidakDidukung(format!("{:?}", c))
                }
                tiff::TiffUnsupportedError::UnsupportedColorType(c) => {
                    OrthoImportError::FormatTidakDidukung(format!("{:?}", c))
                }
                other => OrthoImportError::FormatTidakDidukung(format!(
                    "Unsupported TIFF feature: {}",
                    other
                )),
            },
            tiff::TiffError::LimitsExceeded => OrthoImportError::MelebihiBatas {
                width: 0,
                height: 0,
                max_dimension: 0,
                message: "TIFF data size or dimensions exceed internal decoding limits".to_string(),
            },
            tiff::TiffError::IoError(e) => {
                OrthoImportError::InternalError(format!("TIFF file I/O error: {}", e))
            }
            other => OrthoImportError::FileKorup(format!("Failed to read TIFF file: {}", other)),
        }
    }
}
