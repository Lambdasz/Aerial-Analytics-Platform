//! Berkas ini berisi definisi struct dan enum untuk engine `StreamingResampler`.

use std::collections::VecDeque;

use crate::modules::module_03::error::OrthoImportError;

/// Konfigurasi kanal format citra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelCount {
    Gray = 1,
    Rgb = 3,
    Rgba = 4,
}

impl ChannelCount {
    /// Returns the integer number of channels.
    pub fn channels(self) -> usize {
        self as usize
    }

    /// Converts an integer channel count (1, 3, or 4) into a `ChannelCount` enum variant.
    pub fn from_usize(n: usize) -> Result<Self, OrthoImportError> {
        match n {
            1 => Ok(ChannelCount::Gray),
            3 => Ok(ChannelCount::Rgb),
            4 => Ok(ChannelCount::Rgba),
            other => Err(OrthoImportError::FormatTidakDidukung(format!(
                "Jumlah kanal {} tidak didukung oleh streaming resampler (hanya 1, 3, atau 4).",
                other
            ))),
        }
    }
}

/// Kontribusi horizontal sebuah piksel input terhadap piksel output tertentu.
#[derive(Debug, Clone, Copy)]
pub struct HorizContribution {
    pub in_x: usize,
    pub weight: f64,
}

/// Pemetaan horizontal untuk satu kolom output.
#[derive(Debug, Clone)]
pub struct ColMapping {
    pub contributions: Vec<HorizContribution>,
}

/// Akumulator untuk satu baris output yang sedang aktif dikumpulkan.
#[derive(Debug, Clone)]
pub(crate) struct ActiveRowAccumulator {
    pub(crate) y_out: u32,
    /// Akumulator nilai kanal: panjang = `dst_width * channels`
    pub(crate) channel_sums: Vec<f64>,
    /// Akumulator bobot per kolom output: panjang = `dst_width`
    pub(crate) weight_sums: Vec<f64>,
}

impl ActiveRowAccumulator {
    /// Constructs a new row accumulator for output row `y_out`.
    pub(crate) fn new(y_out: u32, dst_width: usize, channels: usize) -> Self {
        Self {
            y_out,
            channel_sums: vec![0.0; dst_width * channels],
            weight_sums: vec![0.0; dst_width],
        }
    }
}

/// Hasil akhir citra yang di-resample.
#[derive(Debug, Clone)]
pub struct ResampledImage {
    pub width: u32,
    pub height: u32,
    pub channels: usize,
    pub data: Vec<u8>,
}

/// Streaming resampler berbasis Area Averaging (Box Filter).
pub struct StreamingResampler {
    pub(crate) src_width: u32,
    pub(crate) src_height: u32,
    pub(crate) dst_width: u32,
    pub(crate) dst_height: u32,
    pub(crate) channel_type: ChannelCount,
    pub(crate) scale_y: f64,
    pub(crate) horiz_mappings: Vec<ColMapping>,
    pub(crate) active_rows: VecDeque<ActiveRowAccumulator>,
    pub(crate) final_output: Vec<u8>,
    pub(crate) next_expected_y_in: u32,
    pub(crate) u16_range_min: f64,
    pub(crate) u16_range_max: f64,
}
