//! Berkas ini mendefinisikan struktur data dan tipe error untuk engine pemotongan raster (`clipper`).
//!
//! Komponen yang didefinisikan dalam berkas ini:
//! - `ClipperError`: Enum kesalahan operasi pemotongan raster orthomosaic.
//! - `PixelBBox`: Bounding box pada koordinat piksel raster `[0..width, 0..height]`.
//! - `SliceWindow`: Jendela potongan sub-citra untuk pemrosesan ubin sekuensial.

use serde::{Deserialize, Serialize};

/// Kesalahan dalam operasi pemotongan raster orthomosaic.
#[derive(Debug, thiserror::Error)]
pub enum ClipperError {
    #[error("Koordinat plot berada di luar jangkauan citra orthomosaic")]
    OutOfBounds,
    #[error("Geometri poligon tidak valid: {0}")]
    InvalidGeometry(String),
    #[error("Citra orthomosaic '{0}' tidak ditemukan di storage")]
    OrthoNotFound(String),
    #[error("Metadata citra orthomosaic korup atau tidak memiliki bounds")]
    MissingBounds,
    #[error("Gagal membaca atau memproses citra: {0}")]
    ImageError(String),
    #[error("Kesalahan I/O: {0}")]
    Io(#[from] std::io::Error),
}

/// Bounding box pada sistem koordinat piksel raster `[0..width, 0..height]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelBBox {
    pub min_col: u32,
    pub min_row: u32,
    pub max_col: u32,
    pub max_row: u32,
}

impl PixelBBox {
    /// Lebar area dalam piksel.
    pub fn width(&self) -> u32 {
        self.max_col.saturating_sub(self.min_col)
    }

    /// Tinggi area dalam piksel.
    pub fn height(&self) -> u32 {
        self.max_row.saturating_sub(self.min_row)
    }

    /// Total jumlah piksel.
    pub fn area_pixels(&self) -> u64 {
        self.width() as u64 * self.height() as u64
    }
}

/// Jendela potongan sub-citra (slice) untuk pemrosesan sekuensial.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SliceWindow {
    pub slice_index: usize,
    pub total_slices: usize,
    pub col_offset: u32,
    pub row_offset: u32,
    pub width: u32,
    pub height: u32,
}

/// Hasil pemotongan tunggal sub-citra orthomosaic untuk eksekusi plugin berbasis AOI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AoiOrthoClipResult {
    pub clipped_image_path: String,
    pub mime_type: String,
    /// WGS84 `[min_lon, min_lat, max_lon, max_lat]` milik potongan citra.
    pub bounds: [f64; 4],
    pub width: u32,
    pub height: u32,
    pub gsd_m: f64,
    pub center_lat: f64,
    pub center_lon: f64,
    pub was_downscaled: bool,
}
