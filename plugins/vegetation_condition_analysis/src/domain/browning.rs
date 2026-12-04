//! Submodul M6.5: Deteksi Nekrosis, Daun Terbakar, dan Pengeringan (*Browning*).

use crate::models::{BinaryMask, BrowningFilter, CanopyView};
use crate::utils::{canopy_hit_percentage, pixel_rbvi};

/// Membuat predikat murni deteksi nekrosis/pencokelatan daun melalui *currying*.
///
/// # Arguments
/// * `filter` - Konfigurasi ambang batas minimum RBVI dan rasio Merah/Hijau ([`BrowningFilter`]).
///
/// # Returns
/// *Closure* murni `impl Fn((u8, &[f64; 3])) -> u8` yang menghasilkan `1` bila piksel nekrotik.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::make_browning_predicate;
/// use vegetation_condition::models::BrowningFilter;
///
/// let pred = make_browning_predicate(BrowningFilter::canonical());
/// assert_eq!(pred((1, &[0.6, 0.4, 0.2])), 1);
/// assert_eq!(pred((1, &[0.2, 0.6, 0.2])), 0);
/// ```
pub fn make_browning_predicate(filter: BrowningFilter) -> impl Fn((u8, &[f64; 3])) -> u8 {
    move |(mask, pixel)| {
        if mask == 0 {
            return 0;
        }
        let [r, g, _] = *pixel;
        u8::from(pixel_rbvi(pixel) > filter.min_rbvi && r > filter.r_g_ratio * g)
    }
}

/// Mendeteksi jaringan daun kering/nekrosis pada kanopi aktif beserta persentase luasannya.
///
/// # Arguments
/// * `view` - Konteks gabungan citra RGB ternormalisasi dan masker kanopi ([`CanopyView`]).
/// * `filter` - Referensi ambang batas [`BrowningFilter`].
///
/// # Returns
/// Pasangan `(browning_mask, browning_pct)`.
///
/// # Examples
/// ```
/// use vegetation_condition::domain::detect_browning;
/// use vegetation_condition::models::{BinaryMask, BrowningFilter, CanopyView, NormalizedRgb};
///
/// let rgb = NormalizedRgb { width: 2, height: 1, pixels: vec![[0.6, 0.4, 0.2], [0.2, 0.6, 0.2]] };
/// let canopy = BinaryMask { width: 2, height: 1, data: vec![1, 1] };
/// let (mask, pct) = detect_browning(&CanopyView { rgb: &rgb, canopy: &canopy }, &BrowningFilter::canonical());
/// assert_eq!(mask.data, vec![1, 0]);
/// assert!((pct - 50.0).abs() < 1e-6);
/// ```
pub fn detect_browning(view: &CanopyView<'_>, filter: &BrowningFilter) -> (BinaryMask, f64) {
    let predicate = make_browning_predicate(*filter);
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
