//! Akumulator *fold* yang *immutable* bagi seluruh lintasan agregasi statistik Modul 6.
//!
//! Seluruh akumulator menggunakan konstanta awal `ZERO` dan transisi nilai balik murni `.next(...)`
//! tanpa mutasi tempat serta bebas atribut derive makro berulang. [`PlotAccumulator`]
//! mengomposisikan [`VariAccumulator`] dan [`ConditionAccumulator`] untuk menghapus duplikasi logika.

use crate::models::domain::HslPixel;

/// Akumulator *immutable* operasi `.fold()` untuk menghitung rata-rata nilai VARI kanopi (M6.1).
pub struct VariAccumulator {
    /// Akumulasi jumlah nilai VARI kanopi.
    pub sum: f64,
    /// Jumlah piksel kanopi yang terakumulasi.
    pub count: usize,
}

impl VariAccumulator {
    /// Nilai awal nol bagi operasi `.fold()`.
    pub const ZERO: Self = Self { sum: 0.0, count: 0 };

    /// Menghasilkan akumulator baru dengan tambahan satu sampel `(vari_value, mask_flag)`.
    pub fn next(self, item: (f64, u8)) -> Self {
        let (value, mask) = item;
        if mask == 0 {
            self
        } else {
            Self {
                sum: self.sum + value,
                count: self.count + 1,
            }
        }
    }
}

/// Akumulator *immutable* lintasan pertama (mean RGB & HSL) pada Submodul M6.2.
pub struct SpectralMeanAccumulator {
    /// Jumlah piksel kanopi aktif.
    pub count: usize,
    /// Akumulasi kanal Merah.
    pub sum_r: f64,
    /// Akumulasi kanal Hijau.
    pub sum_g: f64,
    /// Akumulasi kanal Biru.
    pub sum_b: f64,
    /// Akumulasi sudut *Hue* (derajat).
    pub sum_hue: f64,
    /// Akumulasi saturasi HSL.
    pub sum_sat: f64,
}

impl SpectralMeanAccumulator {
    /// Nilai awal nol bagi lintasan pertama `.fold()`.
    pub const ZERO: Self = Self {
        count: 0,
        sum_r: 0.0,
        sum_g: 0.0,
        sum_b: 0.0,
        sum_hue: 0.0,
        sum_sat: 0.0,
    };

    /// Menghasilkan akumulator baru dari satu pasangan piksel RGB dan HSL kanopi.
    pub fn next(self, sample: ([f64; 3], HslPixel)) -> Self {
        let ([r, g, b], hsl) = sample;
        Self {
            count: self.count + 1,
            sum_r: self.sum_r + r,
            sum_g: self.sum_g + g,
            sum_b: self.sum_b + b,
            sum_hue: self.sum_hue + hsl.hue_deg,
            sum_sat: self.sum_sat + hsl.saturation,
        }
    }
}

/// Akumulator *immutable* lintasan kedua (jumlah kuadrat deviasi terhadap mean RGB) pada M6.2.
pub struct SpectralVarianceAccumulator {
    /// Akumulasi kuadrat deviasi kanal Merah.
    pub sq_r: f64,
    /// Akumulasi kuadrat deviasi kanal Hijau.
    pub sq_g: f64,
    /// Akumulasi kuadrat deviasi kanal Biru.
    pub sq_b: f64,
}

impl SpectralVarianceAccumulator {
    /// Nilai awal nol bagi lintasan kedua `.fold()`.
    pub const ZERO: Self = Self {
        sq_r: 0.0,
        sq_g: 0.0,
        sq_b: 0.0,
    };

    /// Menghasilkan akumulator variansi baru dari selisih kuadrat satu piksel terhadap nilai rata-rata.
    pub fn next(self, pair: ([f64; 3], [f64; 3])) -> Self {
        let ([r, g, b], [mr, mg, mb]) = pair;
        Self {
            sq_r: self.sq_r + (r - mr).powi(2),
            sq_g: self.sq_g + (g - mg).powi(2),
            sq_b: self.sq_b + (b - mb).powi(2),
        }
    }
}

/// Akumulator *immutable* pencacah distribusi tiga kelas kondisi kanopi (dipakai bersama di M6.3, M6.6, dan M6.7).
pub struct ConditionAccumulator {
    /// Jumlah total piksel kanopi aktif.
    pub canopy: usize,
    /// Jumlah piksel *Vigorous*.
    pub vigorous: usize,
    /// Jumlah piksel *Moderate Stress*.
    pub moderate: usize,
    /// Jumlah piksel *Severe Stress*.
    pub severe: usize,
}

impl ConditionAccumulator {
    /// Nilai awal nol bagi pencacahan kondisi tiga tingkat.
    pub const ZERO: Self = Self {
        canopy: 0,
        vigorous: 0,
        moderate: 0,
        severe: 0,
    };

    /// Memperbarui pencacah kelas kondisi secara *immutable* berdasarkan `(mask_flag, class_code)`.
    pub fn next(self, item: (u8, u8)) -> Self {
        let (mask, class_code) = item;
        if mask == 0 {
            self
        } else {
            Self {
                canopy: self.canopy + 1,
                vigorous: self.vigorous + usize::from(class_code == 3),
                moderate: self.moderate + usize::from(class_code == 2),
                severe: self.severe + usize::from(class_code != 3 && class_code != 2),
            }
        }
    }
}

/// Akumulator *immutable* agregasi per-plot poligon pada Submodul M6.7.
///
/// Mengomposisikan [`VariAccumulator`] dan [`ConditionAccumulator`] guna menghilangkan
/// duplikasi field dan cabang klasifikasi tiga tingkat.
pub struct PlotAccumulator {
    /// Total piksel yang tercakup di dalam poligon plot.
    pub total_pixels: usize,
    /// Akumulator komposisi rata-rata VARI di dalam plot.
    pub vari: VariAccumulator,
    /// Akumulator komposisi distribusi kelas kondisi di dalam plot.
    pub condition: ConditionAccumulator,
}

impl PlotAccumulator {
    /// Nilai awal nol bagi agregasi satu plot poligon.
    pub const ZERO: Self = Self {
        total_pixels: 0,
        vari: VariAccumulator::ZERO,
        condition: ConditionAccumulator::ZERO,
    };

    /// Mengakumulasikan status satu piksel ke dalam ringkasan plot secara *immutable*.
    pub fn next(self, sample: (bool, (u8, u8, f64))) -> Self {
        let (selected, (mask, class_code, vari_val)) = sample;
        if !selected {
            self
        } else {
            Self {
                total_pixels: self.total_pixels + 1,
                vari: self.vari.next((vari_val, mask)),
                condition: self.condition.next((mask, class_code)),
            }
        }
    }
}
