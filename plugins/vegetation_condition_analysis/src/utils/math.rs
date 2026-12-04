//! Primitif matematika murni, pembulatan presisi desimal, persentase aman, dan kunci pengurutan total.

use crate::models::BinaryMask;

/// Membulatkan bilangan titik kambang `f64` ke sejumlah angka desimal tertentu apabila berhingga.
///
/// # Arguments
/// * `value` - Nilai `f64` masukan.
/// * `decimals` - Jumlah angka di belakang koma (basis 10).
///
/// # Returns
/// Nilai terbulatkan atau nilai asli apabila `NaN` / tak berhingga.
///
/// # Examples
/// ```
/// use vegetation_condition::utils::round_decimals;
///
/// assert_eq!(round_decimals(12.3456, 2), 12.35);
/// ```
pub fn round_decimals(value: f64, decimals: i32) -> f64 {
    if value.is_finite() {
        let factor = 10.0_f64.powi(decimals);
        (value * factor).round() / factor
    } else {
        value
    }
}

/// Membulatkan bilangan `f64` hingga 6 angka desimal sesuai presisi keluaran Modul 6.
///
/// # Arguments
/// * `value` - Nilai `f64` yang hendak dibulatkan.
///
/// # Returns
/// Nilai terbulatkan enam desimal.
///
/// # Examples
/// ```
/// use vegetation_condition::utils::round6;
///
/// assert_eq!(round6(0.123456789), 0.123457);
/// ```
pub fn round6(value: f64) -> f64 {
    round_decimals(value, 6)
}

/// Menghitung persentase aman `(numerator / denominator) * 100.0` tanpa pembagian nol.
///
/// # Arguments
/// * `numerator` - Cacah pembilang bertipe `usize`.
/// * `denominator` - Cacah penyebut bertipe `usize`.
///
/// # Returns
/// Persentase `f64` dalam `[0.0, 100.0]` atau `0.0` apabila `denominator == 0`.
///
/// # Examples
/// ```
/// use vegetation_condition::utils::safe_percentage;
///
/// assert!((safe_percentage(1, 4) - 25.0).abs() < 1e-12);
/// assert_eq!(safe_percentage(5, 0), 0.0);
/// ```
pub fn safe_percentage(numerator: usize, denominator: usize) -> f64 {
    if denominator == 0 {
        0.0
    } else {
        (numerator as f64 / denominator as f64) * 100.0
    }
}

/// Menghitung persentase pembagian aman yang dibulatkan hingga 6 angka desimal.
///
/// # Arguments
/// * `numerator` - Nilai pembilang `usize`.
/// * `denominator` - Nilai penyebut `usize`.
///
/// # Returns
/// Persentase `f64` terbulatkan enam desimal.
///
/// # Examples
/// ```
/// use vegetation_condition::utils::safe_pct_round6;
///
/// assert_eq!(safe_pct_round6(1, 3), 33.333333);
/// ```
pub fn safe_pct_round6(numerator: usize, denominator: usize) -> f64 {
    round6(safe_percentage(numerator, denominator))
}

/// Menghitung persentase piksel gejala aktif (`hits`) terhadap total piksel kanopi (`canopy`).
///
/// # Arguments
/// * `hits` - Referensi masker biner piksel gejala yang terdeteksi.
/// * `canopy` - Referensi masker kanopi vegetasi aktif.
///
/// # Returns
/// Persentase luasan gejala pada kanopi dalam rentang `[0.0, 100.0]`.
///
/// # Examples
/// ```
/// use vegetation_condition::models::BinaryMask;
/// use vegetation_condition::utils::canopy_hit_percentage;
///
/// let hits = BinaryMask { width: 4, height: 1, data: vec![1, 0, 0, 0] };
/// let canopy = BinaryMask { width: 4, height: 1, data: vec![1, 1, 0, 0] };
/// assert!((canopy_hit_percentage(&hits, &canopy) - 50.0).abs() < 1e-9);
/// ```
pub fn canopy_hit_percentage(hits: &BinaryMask, canopy: &BinaryMask) -> f64 {
    safe_percentage(hits.count_active(), canopy.count_active())
}

/// Mengonversi nilai `f64` menjadi kunci `u64` terurut total sesuai semantik IEEE-754 total order.
///
/// Digunakan pada [`std::collections::BTreeMap`] agar pemeringkatan berjalan deterministik
/// tanpa pengurutan *in-place*.
///
/// # Arguments
/// * `value` - Nilai titik kambang `f64`.
///
/// # Returns
/// Kunci `u64` yang melestarikan urutan total bilangan `f64`.
///
/// # Examples
/// ```
/// use vegetation_condition::utils::sortable_f64_key;
///
/// assert!(sortable_f64_key(-1.5) < sortable_f64_key(0.0));
/// assert!(sortable_f64_key(0.0) < sortable_f64_key(0.25));
/// ```
pub fn sortable_f64_key(value: f64) -> u64 {
    let bits = value.to_bits();
    let mask = if (bits >> 63) != 0 {
        u64::MAX
    } else {
        1_u64 << 63
    };
    bits ^ mask
}
