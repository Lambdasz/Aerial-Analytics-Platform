//! Submodul M6.1: Kuantifikasi Intensitas Kehijauan Kanopi Kontinu (`VARI`).

use crate::models::{BinaryMask, CanopyView, NormalizedRgb, PluginError, Result, VariAccumulator};
use crate::utils::pixel_vari;

/// Menghitung grid nilai VARI kontinu `[-1.0, 1.0]` pada seluruh piksel citra.
///
/// Piksel non-kanopi (`canopy.data[i] == 0`) bernilai tepat `0.0`.
///
/// # Arguments
/// * `rgb` - Referensi citra RGB ternormalisasi `[0.0, 1.0]`.
/// * `canopy` - Referensi masker kanopi biner (`0` / `1`).
///
/// # Returns
/// Vektor `Vec<f64>` berurutan *row-major* berisi nilai VARI kanopi.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::calculate_vari_grid;
/// use vegetation_condition::models::{BinaryMask, NormalizedRgb};
///
/// let rgb = NormalizedRgb { width: 2, height: 1, pixels: vec![[0.2, 0.6, 0.1], [0.8, 0.2, 0.2]] };
/// let canopy = BinaryMask { width: 2, height: 1, data: vec![1, 0] };
/// let grid = calculate_vari_grid(&rgb, &canopy);
/// assert!((grid[0] - (0.4 / 0.7)).abs() < 1e-6);
/// assert_eq!(grid[1], 0.0);
/// ```
pub fn calculate_vari_grid(rgb: &NormalizedRgb, canopy: &BinaryMask) -> Vec<f64> {
    rgb.pixels
        .iter()
        .zip(canopy.data.iter())
        .map(|(pixel, &mask)| if mask == 0 { 0.0 } else { pixel_vari(pixel) })
        .collect()
}

/// Menghitung grid intensitas kehijauan kanopi dengan validasi nama metode secara fungsional.
///
/// # Arguments
/// * `view` - Konteks gabungan citra RGB dan masker kanopi ([`CanopyView`]).
/// * `method` - Nama formulasi indeks kehijauan (mendukung `"VARI"`).
///
/// # Returns
/// `Vec<f64>` berisi grid nilai VARI kontinu dalam rentang `[-1.0, 1.0]`.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika `method` bukan `"VARI"`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::calculate_green_intensity;
/// use vegetation_condition::models::{BinaryMask, CanopyView, NormalizedRgb};
///
/// let rgb = NormalizedRgb { width: 1, height: 1, pixels: vec![[0.2, 0.6, 0.1]] };
/// let canopy = BinaryMask { width: 1, height: 1, data: vec![1] };
/// let view = CanopyView { rgb: &rgb, canopy: &canopy };
/// assert!(calculate_green_intensity(&view, "VARI")?[0] > 0.5);
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn calculate_green_intensity(view: &CanopyView<'_>, method: &str) -> Result<Vec<f64>> {
    if method.eq_ignore_ascii_case("VARI") {
        Ok(calculate_vari_grid(view.rgb, view.canopy))
    } else {
        Err(PluginError::Value(format!(
            "Unsupported green intensity method: '{method}'. Supported: 'VARI'"
        )))
    }
}

/// Menghitung nilai rata-rata indeks VARI khusus di atas piksel kanopi aktif melalui *pure fold*.
///
/// # Arguments
/// * `vari_grid` - Irisan nilai VARI per piksel.
/// * `canopy` - Referensi masker kanopi biner (`0` / `1`).
///
/// # Returns
/// Rata-rata VARI kanopi, atau `0.0` apabila tidak terdapat satu pun piksel kanopi aktif.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::calculate_mean_canopy_vari;
/// use vegetation_condition::models::BinaryMask;
///
/// let grid = [0.4, 0.2, -0.5];
/// let canopy = BinaryMask { width: 3, height: 1, data: vec![1, 1, 0] };
/// assert!((calculate_mean_canopy_vari(&grid, &canopy) - 0.3).abs() < 1e-9);
/// ```
pub fn calculate_mean_canopy_vari(vari_grid: &[f64], canopy: &BinaryMask) -> f64 {
    let acc = vari_grid
        .iter()
        .copied()
        .zip(canopy.data.iter().copied())
        .fold(VariAccumulator::ZERO, VariAccumulator::next);
    if acc.count == 0 {
        0.0
    } else {
        acc.sum / acc.count as f64
    }
}
