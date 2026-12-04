//! Submodul M6.4: Deteksi Klorosis dan Penuaan Dini Daun (*Yellowing*).

use crate::models::{BinaryMask, CanopyView, YellowingFilter};
use crate::utils::{canopy_hit_percentage, rgb_to_hsl};

/// Membuat predikat murni deteksi klorosis/penguningan daun melalui *currying*.
///
/// # Arguments
/// * `filter` - Konfigurasi jendela *Hue* (`[50.0, 75.0]`) dan saturasi minimum ([`YellowingFilter`]).
///
/// # Returns
/// *Closure* murni `impl Fn((u8, &[f64; 3])) -> u8` yang menghasilkan `1` bila piksel klorotik.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::make_yellowing_predicate;
/// use vegetation_condition::models::YellowingFilter;
///
/// let pred = make_yellowing_predicate(YellowingFilter::canonical());
/// assert_eq!(pred((1, &[0.8, 0.8, 0.2])), 1);
/// assert_eq!(pred((1, &[0.2, 0.8, 0.2])), 0);
/// ```
pub fn make_yellowing_predicate(filter: YellowingFilter) -> impl Fn((u8, &[f64; 3])) -> u8 {
    move |(mask, pixel)| {
        if mask == 0 {
            return 0;
        }
        let hsl = rgb_to_hsl(pixel);
        u8::from(
            hsl.hue_deg >= filter.hue_min
                && hsl.hue_deg <= filter.hue_max
                && hsl.saturation > filter.sat_min,
        )
    }
}

/// Mendeteksi piksel klorosis pada kanopi aktif beserta persentase luasannya.
///
/// # Arguments
/// * `view` - Konteks gabungan citra RGB ternormalisasi dan masker kanopi ([`CanopyView`]).
/// * `filter` - Referensi ambang batas jendela *Hue* dan saturasi ([`YellowingFilter`]).
///
/// # Returns
/// Pasangan `(yellowing_mask, yellowing_pct)`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::detect_yellowing;
/// use vegetation_condition::models::{BinaryMask, CanopyView, NormalizedRgb, YellowingFilter};
///
/// let rgb = NormalizedRgb { width: 2, height: 1, pixels: vec![[0.8, 0.8, 0.2], [0.2, 0.8, 0.2]] };
/// let canopy = BinaryMask { width: 2, height: 1, data: vec![1, 1] };
/// let (mask, pct) = detect_yellowing(&CanopyView { rgb: &rgb, canopy: &canopy }, &YellowingFilter::canonical());
/// assert_eq!(mask.data, vec![1, 0]);
/// assert!((pct - 50.0).abs() < 1e-6);
/// ```
pub fn detect_yellowing(view: &CanopyView<'_>, filter: &YellowingFilter) -> (BinaryMask, f64) {
    let predicate = make_yellowing_predicate(*filter);
    let data = view
        .canopy
        .data
        .iter()
        .copied()
        .zip(view.rgb.pixels.iter())
        .map(predicate)
        .collect();
    let mask = BinaryMask {
        width: view.rgb.width,
        height: view.rgb.height,
        data,
    };
    let pct = canopy_hit_percentage(&mask, view.canopy);
    (mask, pct)
}
