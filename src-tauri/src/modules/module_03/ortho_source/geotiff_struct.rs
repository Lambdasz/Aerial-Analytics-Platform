//! Berkas ini mendefinisikan struktur data header dan georeferensi GeoTIFF.
//!
//! Komponen yang didefinisikan dalam berkas ini:
//! - `GeoTiffHeaderSummary`: Ringkasan header berkas GeoTIFF setelah validasi fast-fail.
//! - `GeoTiffGeoreference`: Informasi proyeksi CRS dan bounding box WGS84 hasil ekstraksi tag GeoTIFF.

use tiff::decoder::ChunkType;
use tiff::ColorType;

/// Ringkasan header berkas GeoTIFF setelah validasi awal.
#[derive(Debug, Clone)]
pub struct GeoTiffHeaderSummary {
    pub width: u32,
    pub height: u32,
    pub bit_depth: u32,
    pub samples_per_pixel: u32,
    pub color_type: ColorType,
    pub chunk_type: ChunkType,
    pub tile_dimensions: Option<(u32, u32)>,
    pub compression_name: String,
    pub has_alpha: bool,
    pub nodata_value: Option<f64>,
    pub is_min_is_white: bool,
}

/// Informasi georeferensi yang diekstrak dari tag GeoTIFF.
#[derive(Debug, Clone)]
pub struct GeoTiffGeoreference {
    pub crs_code: u32,
    pub crs_string: String,
    pub bounds: [[f64; 2]; 2],
    pub pixel_scale: (f64, f64),
    pub tiepoint: (f64, f64),
    pub is_point_raster: bool,
}
