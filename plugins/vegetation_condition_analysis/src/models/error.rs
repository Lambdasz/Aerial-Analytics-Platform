//! Definisi tipe galat terstruktur berbasis `thiserror` dan pemetaan murni dari galat Modul 4.
//!
//! Mengikuti pola *Railway-Oriented Programming* tanpa `panic!`, tanpa `.unwrap()` di kode produksi,
//! dan tanpa blok implementasi manual yang memerlukan formatter berubah-ubah.

use thiserror::Error;

/// Alias tipe hasil standar di seluruh pustaka `vegetation_condition`.
pub type Result<T> = std::result::Result<T, PluginError>;

/// Alias nama tipe galat untuk kompatibilitas ekosistem Modul 4 dan Modul 6.
pub type AnalysisError = PluginError;

/// Representasi galat domain dan batas I/O pada analisis kondisi vegetasi Modul 6.
///
/// # Examples
/// ```
/// use vegetation_condition::models::PluginError;
///
/// let err = PluginError::Value("threshold out of bounds".into());
/// assert_eq!(err.to_string(), "Invalid value: threshold out of bounds");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PluginError {
    /// Galat baca/tulis berkas, dekode citra, atau serialisasi YAML/JSON/CSV.
    #[error("IO error: {0}")]
    Io(String),

    /// Galat validasi nilai parameter, dimensi citra/mask, atau struktur kontrak YAML.
    #[error("Invalid value: {0}")]
    Value(String),

    /// Berkas masukan citra, masker eksternal, atau payload YAML tidak ditemukan pada disk.
    #[error("File not found: {0}")]
    FileNotFound(String),
}

impl PluginError {
    /// Mengonversi galat [`rgb_vegetation::AnalysisError`] dari Modul 4 menjadi [`PluginError`].
    ///
    /// # Arguments
    /// * `err` - Instans galat asli dari fungsi publik Modul 4.
    ///
    /// # Returns
    /// Varian [`PluginError`] yang sepadan tanpa kehilangan pesan diagnostik.
    ///
    /// # Examples
    /// ```
    /// use rgb_vegetation::AnalysisError as M4Error;
    /// use vegetation_condition::models::PluginError;
    ///
    /// let mapped = PluginError::from_module4(M4Error::Value("Unknown method: XYZ".into()));
    /// assert_eq!(mapped, PluginError::Value("Unknown method: XYZ".into()));
    /// ```
    pub fn from_module4(err: rgb_vegetation::AnalysisError) -> Self {
        match err {
            rgb_vegetation::AnalysisError::FileNotFound(msg) => Self::FileNotFound(msg),
            rgb_vegetation::AnalysisError::UnsupportedFormat(msg)
            | rgb_vegetation::AnalysisError::Value(msg) => Self::Value(msg),
            rgb_vegetation::AnalysisError::Io(msg) => Self::Io(msg),
        }
    }
}
