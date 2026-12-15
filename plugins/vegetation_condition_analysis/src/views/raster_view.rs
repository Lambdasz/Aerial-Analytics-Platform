//! Proyeksi murni buffer piksel RGBA overlay kondisi kanopi serta masker gejala klorosis/nekrosis.

use image::RgbaImage;

use crate::models::{BinaryMask, PluginError, Result, VegetationAnalysisOutput};

/// Mengubah kode kelas kondisi (`0..=3`) menjadi warna RGBA overlay peta Leaflet/Tauri.
///
/// # Arguments
/// * `class_code` - Kode kelas kondisi (`0`..=`3`).
///
/// # Returns
/// Array warna RGBA `[r, g, b, a]`.
///
/// # Examples
/// ```
/// use vegetation_condition::views::condition_class_rgba;
///
/// assert_eq!(condition_class_rgba(3), [46, 160, 67, 210]);
/// assert_eq!(condition_class_rgba(0), [0, 0, 0, 0]);
/// ```
pub const fn condition_class_rgba(class_code: u8) -> [u8; 4] {
    match class_code {
        3 => [46, 160, 67, 210],
        2 => [230, 180, 40, 210],
        1 => [200, 60, 40, 210],
        _ => [0, 0, 0, 0],
    }
}

/// Memproyeksikan hasil klasifikasi kondisi tiga tingkat ke dalam [`RgbaImage`] transparan.
///
/// # Arguments
/// * `output` - Referensi hasil analisis lengkap [`VegetationAnalysisOutput`].
///
/// # Returns
/// [`RgbaImage`] siap tulis oleh `controllers::io_adapter`.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika panjang buffer kelas tidak sesuai dimensi kanopi.
pub fn project_condition_rgba(output: &VegetationAnalysisOutput) -> Result<RgbaImage> {
    let rgba: Vec<u8> = output
        .classes
        .iter()
        .copied()
        .flat_map(condition_class_rgba)
        .collect();
    RgbaImage::from_raw(
        output.canopy.width as u32,
        output.canopy.height as u32,
        rgba,
    )
    .ok_or_else(|| PluginError::Value("class map size does not match image size".into()))
}

/// Mengonversi satu bendera piksel masker (`0`/`1`) menjadi warna RGBA bertint transparan.
const fn tinted_mask_rgba(hit: u8, tint: [u8; 3]) -> [u8; 4] {
    if hit == 0 {
        [0, 0, 0, 0]
    } else {
        [tint[0], tint[1], tint[2], 220]
    }
}

/// Memproyeksikan masker biner gejala (`0`/`1`) ke dalam [`RgbaImage`] berwarna transparan.
///
/// # Arguments
/// * `mask` - Referensi masker biner [`BinaryMask`].
/// * `tint` - Warna tint RGB `[r, g, b]` bagi piksel aktif (`hit != 0`).
///
/// # Returns
/// [`RgbaImage`] siap simpan ke disk.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] bila panjang data masker tidak cocok dengan dimensinya.
pub fn project_tinted_mask_rgba(mask: &BinaryMask, tint: [u8; 3]) -> Result<RgbaImage> {
    let rgba: Vec<u8> = mask
        .data
        .iter()
        .flat_map(|&hit| tinted_mask_rgba(hit, tint))
        .collect();
    RgbaImage::from_raw(mask.width as u32, mask.height as u32, rgba)
        .ok_or_else(|| PluginError::Value("mask size does not match image size".into()))
}
