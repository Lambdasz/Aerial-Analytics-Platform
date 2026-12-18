//! Struct and enum definitions for the `StreamingResampler` engine.

use std::collections::VecDeque;

/// Image format channel configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelCount {
    /// One channel.
    Gray = 1,
    /// Three channels.
    Rgb = 3,
    /// Four channels.
    Rgba = 4,
}

impl ChannelCount {
    /// Returns the integer number of channels.
    pub fn channels(self) -> usize {
        self as usize
    }
}

/// Horizontal contribution of an input pixel to a given output pixel.
#[derive(Debug, Clone, Copy)]
pub struct HorizContribution {
    /// Source column.
    pub in_x: usize,
    /// Weight of that column.
    pub weight: f64,
}

/// Horizontal mapping for a single output column.
#[derive(Debug, Clone)]
pub struct ColMapping {
    /// Source columns that make up one output column.
    pub contributions: Vec<HorizContribution>,
}

/// Accumulator for a single output row currently being collected.
#[derive(Debug, Clone)]
pub(crate) struct ActiveRowAccumulator {
    pub(crate) y_out: u32,
    /// Channel value accumulator: length = `dst_width * channels`
    pub(crate) channel_sums: Vec<f64>,
    /// Per-output-column weight accumulator: length = `dst_width`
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

/// Vertical source-row range intersecting one resampled output row.
#[derive(Debug, Clone, Copy)]
pub(super) struct VerticalRowWindow {
    pub(super) y_start: usize,
    pub(super) y_end: usize,
    pub(super) out_top: f64,
    pub(super) out_bottom: f64,
}

/// Final resampled image output.
#[derive(Debug, Clone)]
pub struct ResampledImage {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Pixel bytes, row by row.
    pub data: Vec<u8>,
}

/// Streaming resampler based on Area Averaging (Box Filter).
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
}
