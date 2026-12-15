//! Jembatan integrasi murni dengan Modul 4 (`rgb_vegetation`) dan isolasi kanopi multi-mode.

use crate::models::{
    BinaryMask, CanopyFilterConfig, Module4Metrics, NormalizedRgb, PluginError, Result,
    RGB_BYTE_SCALE,
};
use crate::utils::{pixel_brightness, pixel_chromatic_exg};

/// Spesifikasi parameter pemanggilan langsung mesin indeks Modul 4 (`rgb_vegetation`).
pub struct Module4MaskSpec {
    /// Nama metode indeks vegetasi Modul 4 (`"ExG"`, `"ExR"`, atau `"VARI"`).
    pub method: String,
    /// Ambang batas biner dalam rentang `[0.0, 1.0]`.
    pub threshold: f64,
}

/// Menormalisasi satu piksel RGB mentah `[0.0, 255.0]` ke rentang `[0.0, 1.0]`.
fn normalize_pixel(pixel: &[f64; 3]) -> [f64; 3] {
    let [r, g, b] = *pixel;
    [
        (r / RGB_BYTE_SCALE).clamp(0.0, 1.0),
        (g / RGB_BYTE_SCALE).clamp(0.0, 1.0),
        (b / RGB_BYTE_SCALE).clamp(0.0, 1.0),
    ]
}

/// Mengembalikan skala satu piksel RGB ternormalisasi `[0.0, 1.0]` ke rentang `[0.0, 255.0]`.
fn denormalize_pixel(pixel: &[f64; 3]) -> [f64; 3] {
    let [r, g, b] = *pixel;
    [
        (r * RGB_BYTE_SCALE).clamp(0.0, RGB_BYTE_SCALE),
        (g * RGB_BYTE_SCALE).clamp(0.0, RGB_BYTE_SCALE),
        (b * RGB_BYTE_SCALE).clamp(0.0, RGB_BYTE_SCALE),
    ]
}

/// Mengonversi [`rgb_vegetation::RgbArray`] (`[0.0, 255.0]`) ke [`NormalizedRgb`] (`[0.0, 1.0]`).
///
/// # Arguments
/// * `raw` - Referensi citra RGB mentah Modul 4.
///
/// # Returns
/// Instans [`NormalizedRgb`] ternormalisasi.
///
/// # Examples
/// ```
/// use rgb_vegetation::RgbArray;
/// use vegetation_condition::domain::normalize_rgb;
///
/// let raw = RgbArray { width: 1, height: 1, pixels: vec![[255.0, 127.5, 0.0]] };
/// let norm = normalize_rgb(&raw);
/// assert!((norm.pixels[0][1] - 0.5).abs() < 1e-6);
/// ```
pub fn normalize_rgb(raw: &rgb_vegetation::RgbArray) -> NormalizedRgb {
    let pixels = raw.pixels.iter().map(normalize_pixel).collect();
    NormalizedRgb {
        width: raw.width,
        height: raw.height,
        pixels,
    }
}

/// Mengonversi [`NormalizedRgb`] (`[0.0, 1.0]`) kembali ke [`rgb_vegetation::RgbArray`] (`[0.0, 255.0]`).
///
/// # Arguments
/// * `norm` - Referensi citra RGB ternormalisasi.
///
/// # Returns
/// Instans [`rgb_vegetation::RgbArray`] yang kompatibel dengan API Modul 4.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::denormalize_rgb;
/// use vegetation_condition::models::NormalizedRgb;
///
/// let norm = NormalizedRgb { width: 1, height: 1, pixels: vec![[1.0, 0.0, 0.5]] };
/// let raw = denormalize_rgb(&norm);
/// assert!((raw.pixels[0][0] - 255.0).abs() < 1e-6);
/// ```
pub fn denormalize_rgb(norm: &NormalizedRgb) -> rgb_vegetation::RgbArray {
    let pixels = norm.pixels.iter().map(denormalize_pixel).collect();
    rgb_vegetation::RgbArray {
        width: norm.width,
        height: norm.height,
        pixels,
    }
}

/// Menghitung metrik pengayaan kanal hijau langsung memakai fungsi publik Modul 4 (`rgb_vegetation`).
///
/// # Arguments
/// * `raw` - Referensi citra RGB mentah Modul 4 (`[0.0, 255.0]`).
/// * `mask` - Referensi masker kanopi biner hasil isolasi.
///
/// # Returns
/// Struktur [`Module4Metrics`] berisi jumlah piksel aktif serta `mean_green`, `std_green`, `max_green`.
///
/// # Examples
/// ```
/// use rgb_vegetation::RgbArray;
/// use vegetation_condition::domain::summarize_module4_metrics;
/// use vegetation_condition::models::BinaryMask;
///
/// let raw = RgbArray { width: 2, height: 1, pixels: vec![[0.0, 100.0, 0.0], [0.0, 200.0, 0.0]] };
/// let mask = BinaryMask { width: 2, height: 1, data: vec![1, 1] };
/// let m4 = summarize_module4_metrics(&raw, &mask);
/// assert_eq!(m4.green_coverage_px, 2);
/// assert!((m4.mean_green - 150.0).abs() < 1e-6);
/// ```
pub fn summarize_module4_metrics(
    raw: &rgb_vegetation::RgbArray,
    mask: &BinaryMask,
) -> Module4Metrics {
    let stats = rgb_vegetation::analyze_green_pixels(raw);
    Module4Metrics {
        green_coverage_px: rgb_vegetation::count_green_pixels(&mask.data),
        mean_green: stats.mean_green,
        std_green: stats.std_green,
        max_green: stats.max_green,
    }
}

/// Memeriksa apakah satu piksel RGB memenuhi kriteria kanopi aktif mode `AutoChromatic`.
///
/// # Arguments
/// * `pixel` - Referensi piksel RGB ternormalisasi `[r, g, b]`.
/// * `config` - Referensi ambang batas [`CanopyFilterConfig`].
///
/// # Returns
/// `true` apabila piksel tergolong kanopi vegetasi aktif.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::is_active_canopy_pixel;
/// use vegetation_condition::models::CanopyFilterConfig;
///
/// let cfg = CanopyFilterConfig::canonical();
/// assert!(is_active_canopy_pixel(&[0.2, 0.6, 0.2], &cfg));
/// assert!(!is_active_canopy_pixel(&[0.5, 0.5, 0.5], &cfg));
/// ```
pub fn is_active_canopy_pixel(pixel: &[f64; 3], config: &CanopyFilterConfig) -> bool {
    let [r, g, _] = *pixel;
    let exg = pixel_chromatic_exg(pixel);
    let brightness = pixel_brightness(pixel);
    exg > config.exg_threshold
        && g > r
        && brightness > config.min_brightness
        && brightness < config.max_brightness
}

/// Mengisolasi area kanopi vegetasi otomatis berbasis ExG kromatik dan rentang luminansi.
///
/// # Arguments
/// * `rgb` - Referensi citra RGB ternormalisasi `[0.0, 1.0]`.
/// * `config` - Referensi konfigurasi filter [`CanopyFilterConfig`].
///
/// # Returns
/// [`BinaryMask`] biner (`0` / `1`) berdimensi sama dengan `rgb`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::detect_canopy_chromatic;
/// use vegetation_condition::models::{CanopyFilterConfig, NormalizedRgb};
///
/// let rgb = NormalizedRgb { width: 2, height: 1, pixels: vec![[0.2, 0.6, 0.2], [0.99, 0.99, 0.99]] };
/// let mask = detect_canopy_chromatic(&rgb, &CanopyFilterConfig::canonical());
/// assert_eq!(mask.data, vec![1, 0]);
/// ```
pub fn detect_canopy_chromatic(rgb: &NormalizedRgb, config: &CanopyFilterConfig) -> BinaryMask {
    let data = rgb
        .pixels
        .iter()
        .map(|px| u8::from(is_active_canopy_pixel(px, config)))
        .collect();
    BinaryMask {
        width: rgb.width,
        height: rgb.height,
        data,
    }
}

/// Menghasilkan [`BinaryMask`] kanopi langsung memakai mesin indeks Modul 4 (`rgb_vegetation`).
///
/// Memanggil `rgb_vegetation::calculate_vegetation_index` diikuti `rgb_vegetation::apply_threshold`
/// dalam alur *Railway-Oriented Programming*.
///
/// # Arguments
/// * `raw` - Referensi citra RGB mentah Modul 4 (`[0.0, 255.0]`).
/// * `spec` - Spesifikasi metode indeks dan nilai ambang batas [`Module4MaskSpec`].
///
/// # Returns
/// [`BinaryMask`] berdimensi sama dengan `raw`.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika `spec.method` tidak dikenal atau `spec.threshold` di luar `[0.0, 1.0]`.
///
/// # Examples
/// ```
/// use rgb_vegetation::RgbArray;
/// use vegetation_condition::domain::{detect_canopy_module4, Module4MaskSpec};
///
/// let raw = RgbArray { width: 2, height: 1, pixels: vec![[10.0, 200.0, 10.0], [100.0, 100.0, 100.0]] };
/// let spec = Module4MaskSpec { method: "ExG".into(), threshold: 0.10 };
/// let mask = detect_canopy_module4(&raw, &spec)?;
/// assert_eq!(mask.data, vec![1, 0]);
/// # Ok::<(), vegetation_condition::models::PluginError>(())
/// ```
pub fn detect_canopy_module4(
    raw: &rgb_vegetation::RgbArray,
    spec: &Module4MaskSpec,
) -> Result<BinaryMask> {
    rgb_vegetation::calculate_vegetation_index(raw, &spec.method)
        .and_then(|index| rgb_vegetation::apply_threshold(&index, &spec.method, spec.threshold))
        .map(|data| BinaryMask {
            width: raw.width,
            height: raw.height,
            data,
        })
        .map_err(PluginError::from_module4)
}

/// Memvalidasi kecocokan dimensi masker kanopi eksternal terhadap dimensi citra sasaran.
///
/// # Arguments
/// * `mask` - Masker biner yang hendak diperiksa.
/// * `expected` - Pasangan dimensi sasaran `(width, height)`.
///
/// # Returns
/// Masker yang tervalidasi bila dimensinya cocok.
///
/// # Errors
/// Mengembalikan [`PluginError::Value`] jika ukuran lebar atau tinggi tidak sesuai.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::validate_mask_dimensions;
/// use vegetation_condition::models::BinaryMask;
///
/// let mask = BinaryMask { width: 2, height: 2, data: vec![1; 4] };
/// assert!(validate_mask_dimensions(mask.clone(), (2, 2)).is_ok());
/// assert!(validate_mask_dimensions(mask, (3, 2)).is_err());
/// ```
pub fn validate_mask_dimensions(mask: BinaryMask, expected: (usize, usize)) -> Result<BinaryMask> {
    let (expected_w, expected_h) = expected;
    if mask.width == expected_w
        && mask.height == expected_h
        && mask.data.len() == expected_w * expected_h
    {
        Ok(mask)
    } else {
        Err(PluginError::Value(format!(
            "mask is {}x{} ({} px) but the image is {}x{}",
            mask.width,
            mask.height,
            mask.data.len(),
            expected_w,
            expected_h
        )))
    }
}

/// Memotong masker kanopi secara murni memakai selektor boolean AOI tanpa mutasi larik.
///
/// # Arguments
/// * `canopy` - Referensi masker kanopi penuh.
/// * `selector` - Irisan boolean sepanjang `width * height` penanda area di dalam AOI.
///
/// # Returns
/// [`BinaryMask`] baru yang hanya mempertahankan piksel kanopi di dalam batas AOI.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::apply_aoi_selector;
/// use vegetation_condition::models::BinaryMask;
///
/// let canopy = BinaryMask { width: 3, height: 1, data: vec![1, 1, 1] };
/// assert_eq!(apply_aoi_selector(&canopy, &[true, false, true]).data, vec![1, 0, 1]);
/// ```
pub fn apply_aoi_selector(canopy: &BinaryMask, selector: &[bool]) -> BinaryMask {
    let data = canopy
        .data
        .iter()
        .zip(selector.iter())
        .map(|(&c, &keep)| if keep { c } else { 0 })
        .collect();
    BinaryMask {
        width: canopy.width,
        height: canopy.height,
        data,
    }
}
