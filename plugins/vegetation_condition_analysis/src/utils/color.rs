//! Konversi ruang warna murni (`RGB <-> HSL`) dan rumus indeks spektral piksel tunggal.
//!
//! Seluruh fungsi bersifat deterministik, bebas efek samping, dan diregularisasi dengan [`EPSILON`].

use crate::models::{HslPixel, EPSILON};

/// Mengonversi satu piksel RGB ternormalisasi `[r, g, b]` menjadi komponen HSL.
///
/// # Arguments
/// * `pixel` - Referensi piksel RGB ternormalisasi `[r, g, b]` pada rentang `[0.0, 1.0]`.
///
/// # Returns
/// Struktur [`HslPixel`] (`hue_deg` dalam `[0.0, 360.0)`, `saturation`, `lightness`).
///
/// # Examples
/// ```
/// use vegetation_condition::utils::rgb_to_hsl;
///
/// let hsl = rgb_to_hsl(&[1.0, 1.0, 0.0]);
/// assert!((hsl.hue_deg - 60.0).abs() < 1e-6);
/// assert!((hsl.saturation - 1.0).abs() < 1e-6);
/// ```
pub fn rgb_to_hsl(pixel: &[f64; 3]) -> HslPixel {
    let [r, g, b] = *pixel;
    let cmax = r.max(g).max(b);
    let cmin = r.min(g).min(b);
    let delta = cmax - cmin;
    let lightness = (cmax + cmin) * 0.5;

    let denom_s = if lightness <= 0.5 {
        cmax + cmin + EPSILON
    } else {
        2.0 - cmax - cmin + EPSILON
    };
    let saturation = if delta < EPSILON {
        0.0
    } else {
        (delta / denom_s).clamp(0.0, 1.0)
    };

    let delta_safe = if delta < EPSILON { EPSILON } else { delta };
    let hue_raw = if delta < EPSILON {
        0.0
    } else if r >= g && r >= b {
        60.0 * (((g - b) / delta_safe) % 6.0)
    } else if g >= b {
        60.0 * (((b - r) / delta_safe) + 2.0)
    } else {
        60.0 * (((r - g) / delta_safe) + 4.0)
    };

    HslPixel {
        hue_deg: hue_raw.rem_euclid(360.0),
        saturation,
        lightness,
    }
}

/// Mengonversi komponen [`HslPixel`] kembali menjadi piksel RGB ternormalisasi `[r, g, b]`.
///
/// # Arguments
/// * `hsl` - Referensi nilai [`HslPixel`].
///
/// # Returns
/// Array `[r, g, b]` yang dijepit pada rentang `[0.0, 1.0]`.
///
/// # Examples
/// ```
/// use vegetation_condition::utils::{hsl_to_rgb, rgb_to_hsl};
///
/// let rgb = [0.2, 0.7, 0.3];
/// let rt = hsl_to_rgb(&rgb_to_hsl(&rgb));
/// assert!((rt[1] - rgb[1]).abs() < 1e-5);
/// ```
pub fn hsl_to_rgb(hsl: &HslPixel) -> [f64; 3] {
    let hue = hsl.hue_deg.rem_euclid(360.0);
    let sat = hsl.saturation.clamp(0.0, 1.0);
    let light = hsl.lightness.clamp(0.0, 1.0);

    let chroma = (1.0 - (2.0 * light - 1.0).abs()) * sat;
    let sector = hue / 60.0;
    let secondary = chroma * (1.0 - ((sector % 2.0) - 1.0).abs());
    let match_light = light - chroma * 0.5;

    let (r1, g1, b1) = if sector < 1.0 {
        (chroma, secondary, 0.0)
    } else if sector < 2.0 {
        (secondary, chroma, 0.0)
    } else if sector < 3.0 {
        (0.0, chroma, secondary)
    } else if sector < 4.0 {
        (0.0, secondary, chroma)
    } else if sector < 5.0 {
        (secondary, 0.0, chroma)
    } else {
        (chroma, 0.0, secondary)
    };

    [
        (r1 + match_light).clamp(0.0, 1.0),
        (g1 + match_light).clamp(0.0, 1.0),
        (b1 + match_light).clamp(0.0, 1.0),
    ]
}

/// Menghitung nilai *Visible Atmospherically Resistant Index* (`VARI`) pada satu piksel RGB.
///
/// # Arguments
/// * `pixel` - Referensi piksel RGB `[r, g, b]` ternormalisasi `[0.0, 1.0]`.
///
/// # Returns
/// Nilai `f64` kontinu terjepit pada rentang `[-1.0, 1.0]`.
///
/// # Examples
/// ```
/// use vegetation_condition::utils::pixel_vari;
///
/// assert!((pixel_vari(&[0.2, 0.6, 0.1]) - (0.4 / 0.7)).abs() < 1e-6);
/// ```
pub fn pixel_vari(pixel: &[f64; 3]) -> f64 {
    let [r, g, b] = *pixel;
    let denom = g + r - b;
    let safe_denom = if denom.abs() < EPSILON {
        EPSILON
    } else {
        denom
    };
    ((g - r) / safe_denom).clamp(-1.0, 1.0)
}

/// Menghitung nilai *Red-Blue Vegetation Index* (`RBVI`) pada satu piksel RGB.
///
/// # Arguments
/// * `pixel` - Referensi piksel RGB `[r, g, b]` ternormalisasi `[0.0, 1.0]`.
///
/// # Returns
/// Nilai indeks `f64` (`(R - B) / (R + B + eps)`).
///
/// # Examples
/// ```
/// use vegetation_condition::utils::pixel_rbvi;
///
/// assert!((pixel_rbvi(&[0.6, 0.4, 0.2]) - 0.5).abs() < 1e-5);
/// ```
pub fn pixel_rbvi(pixel: &[f64; 3]) -> f64 {
    let [r, _, b] = *pixel;
    (r - b) / (r + b + EPSILON)
}

/// Menghitung *Normalized Chromatic Excess Green* (`ExG`) pada satu piksel RGB.
///
/// # Arguments
/// * `pixel` - Referensi piksel RGB `[r, g, b]` ternormalisasi `[0.0, 1.0]`.
///
/// # Returns
/// Nilai indeks `f64` (`(2G - R - B) / (R + G + B + eps)`).
///
/// # Examples
/// ```
/// use vegetation_condition::utils::pixel_chromatic_exg;
///
/// assert!((pixel_chromatic_exg(&[0.2, 0.6, 0.2]) - 0.8).abs() < 1e-5);
/// ```
pub fn pixel_chromatic_exg(pixel: &[f64; 3]) -> f64 {
    let [r, g, b] = *pixel;
    let sum = r + g + b + EPSILON;
    (2.0 * g - r - b) / sum
}

/// Menghitung kecerahan rata-rata fotometrik (*brightness*) tiga kanal RGB.
///
/// # Arguments
/// * `pixel` - Referensi piksel RGB `[r, g, b]` ternormalisasi `[0.0, 1.0]`.
///
/// # Returns
/// Nilai luminansi rata-rata dalam `[0.0, 1.0]`.
///
/// # Examples
/// ```
/// use vegetation_condition::utils::pixel_brightness;
///
/// assert!((pixel_brightness(&[0.3, 0.6, 0.9]) - 0.6).abs() < 1e-6);
/// ```
pub fn pixel_brightness(pixel: &[f64; 3]) -> f64 {
    let [r, g, b] = *pixel;
    (r + g + b + EPSILON) / 3.0
}
