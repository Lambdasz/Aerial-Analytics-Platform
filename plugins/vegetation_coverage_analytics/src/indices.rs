//! Vegetation indices and canopy mask thresholding delegated to Module 4 (`rgb_vegetation`).
//!
//! Pure functional wrappers ensuring identical `"auto"` and `"file"` canopy masks.

use crate::types::{BinaryMask, PluginError, Result, RgbArray};

// Referensi: Anders et al. (2019), Drones 3(3), 61 (hal. 5, Pers. 2: threshold ExG > 0.1);
// Ye et al. (2025), ISPRS J. Photogramm. Remote Sens. 229, 170-187.
// Mendelegasikan nilai threshold default indeks RGB ke Modul 4 (rgb_vegetation).
/// Default detection threshold per index from Module 4. Pure.
pub fn default_threshold(method: &str) -> f64 {
    rgb_vegetation::default_threshold(method).unwrap_or(0.10)
}

// Referensi: Stroner et al. (2023), Remote Sensing 15(13), 3254 (hal. 4, Tabel 1: ExG, ExR, VARI);
// Anzar et al. (2025), ISPRS Archives XLVIII-G-2025 (hal. 5, Pers. 3: VARI);
// Peticila et al. (2025), AgriEngineering 7(12), 431 (Woebbecke 1995; Meyer 1999; Gitelson 2002).
// Mendelegasikan perhitungan indeks RGB per piksel ke Modul 4 (rgb_vegetation).
/// Maps every pixel to its index value using Module 4. Pure.
pub fn vegetation_index(rgb: &RgbArray, method: &str) -> Result<Vec<f64>> {
    rgb_vegetation::calculate_vegetation_index(rgb, method).map_err(PluginError::from_module4)
}

/// Thresholds index values into a 0/1 mask using Module 4. Pure.
pub fn apply_threshold(index: &[f64], method: &str, threshold_value: f64) -> Result<Vec<u8>> {
    rgb_vegetation::apply_threshold(index, method, threshold_value)
        .map_err(PluginError::from_module4)
}

/// Derives a mask straight from an RGB image using Module 4. Pure.
pub fn mask_from_rgb(rgb: &RgbArray, method: &str, threshold_value: f64) -> Result<BinaryMask> {
    let index = vegetation_index(rgb, method)?;
    let data = apply_threshold(&index, method, threshold_value)?;
    Ok(BinaryMask {
        width: rgb.width,
        height: rgb.height,
        data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn img(pixels: Vec<[f64; 3]>) -> RgbArray {
        RgbArray {
            width: pixels.len(),
            height: 1,
            pixels,
        }
    }

    #[test]
    fn default_thresholds_match_module4() {
        assert_eq!(default_threshold("ExG"), 0.10);
        assert_eq!(default_threshold("ExR"), 0.0);
        assert_eq!(default_threshold("VARI"), 0.08);
    }

    #[test]
    fn exg_exr_and_vari_delegate_to_module4() {
        let rgb = img(vec![
            [10.0, 200.0, 10.0],
            [100.0, 100.0, 100.0],
            [0.0, 0.0, 0.0],
        ]);
        assert_eq!(
            mask_from_rgb(&rgb, "ExG", 0.10).unwrap().data,
            vec![1, 0, 0]
        );
        assert_eq!(mask_from_rgb(&rgb, "ExR", 0.0).unwrap().data, vec![1, 0, 0]);
        assert_eq!(
            mask_from_rgb(&rgb, "VARI", 0.08).unwrap().data,
            vec![1, 0, 0]
        );
    }

    #[test]
    fn unknown_method_and_out_of_range_threshold_fail() {
        let rgb = img(vec![[10.0, 200.0, 10.0]]);
        assert!(vegetation_index(&rgb, "XYZ").is_err());
        assert!(apply_threshold(&[0.5], "ExG", 1.5).is_err());
        assert!(apply_threshold(&[0.5], "ExG", f64::NAN).is_err());
        assert!(apply_threshold(&[0.5], "ExG", f64::INFINITY).is_err());
        assert!(apply_threshold(&[0.5], "ExG", f64::NEG_INFINITY).is_err());
    }
}
