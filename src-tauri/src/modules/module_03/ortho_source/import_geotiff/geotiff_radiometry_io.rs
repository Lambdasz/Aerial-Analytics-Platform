//! GeoTIFF radiometry helpers: black-border NoData detection and 16-bit percentile analysis.

use std::io::{Read, Seek};
use std::ops::ControlFlow;
use std::time::{Duration, Instant};

use tiff::decoder::{ChunkType, Decoder, DecodingResult};
use tiff::ColorType;

use super::geotiff_struct::HistogramScanBudget;
use crate::modules::module_03::error::OrthoImportError;

/// Pure: Maps `tiff::ColorType` to the source pixel channel count.
pub(super) fn color_type_channels(color_type: ColorType) -> usize {
    match color_type {
        ColorType::Gray(_) => 1,
        ColorType::GrayA(_) => 2,
        ColorType::RGB(_) | ColorType::YCbCr(_) => 3,
        ColorType::RGBA(_) => 4,
        _ => 3,
    }
}

/// Pure: Checks if an 8-bit pixel slice is near-black (threshold <= 2).
fn is_black_pixel_u8(data: &[u8], channels: usize) -> bool {
    if channels >= 3 {
        data[0] <= 2 && data[1] <= 2 && data[2] <= 2
    } else {
        channels >= 1 && data[0] <= 2
    }
}

/// Pure: Checks if a 16-bit pixel slice is near-black (threshold <= 500).
fn is_black_pixel_u16(data: &[u16], channels: usize) -> bool {
    if channels >= 3 {
        data[0] <= 500 && data[1] <= 500 && data[2] <= 500
    } else {
        channels >= 1 && data[0] <= 500
    }
}

/// Pure: Checks whether a decoded chunk pixel at flat offset `idx` is black.
fn check_chunk_offset_black(
    chunk_res: &DecodingResult,
    idx: usize,
    channels: usize,
) -> Option<bool> {
    match chunk_res {
        DecodingResult::U8(bytes) if idx + channels <= bytes.len() => {
            Some(is_black_pixel_u8(&bytes[idx..idx + channels], channels))
        }
        DecodingResult::U16(words) if idx + channels <= words.len() => {
            Some(is_black_pixel_u16(&words[idx..idx + channels], channels))
        }
        _ => None,
    }
}

/// Pure: Counts `(checked, black)` samples across flat pixel offsets inside one chunk.
fn count_chunk_black_offsets(
    chunk_res: &DecodingResult,
    offsets: &[usize],
    channels: usize,
) -> (usize, usize) {
    offsets.iter().fold(
        (0, 0),
        |(checked, black), &idx| match check_chunk_offset_black(chunk_res, idx, channels) {
            Some(is_black) => (checked + 1, black + usize::from(is_black)),
            None => (checked, black),
        },
    )
}

/// Counts `(checked_corners, black_corners)` across the 4 image corners of a tiled TIFF.
fn count_tiled_black_corners<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
    channels: usize,
) -> (usize, usize) {
    let (tw, th) = decoder.chunk_dimensions();
    if tw == 0 || th == 0 {
        return (0, 0);
    }
    let tiles_across = width.div_ceil(tw);
    let corners = [
        (0u32, 0u32),
        (width.saturating_sub(1), 0u32),
        (0u32, height.saturating_sub(1)),
        (width.saturating_sub(1), height.saturating_sub(1)),
    ];

    corners
        .into_iter()
        .fold((0, 0), |(checked, black), (cx, cy)| {
            let chunk_idx = (cy / th) * tiles_across + (cx / tw);
            let (data_w, _) = decoder.chunk_data_dimensions(chunk_idx);
            let stride_w = if data_w > 0 {
                data_w as usize
            } else {
                tw as usize
            };
            let Ok(chunk_res) = decoder.read_chunk(chunk_idx) else {
                return (checked, black);
            };
            let idx = ((cy % th) as usize * stride_w + (cx % tw) as usize) * channels;
            let is_black = check_chunk_offset_black(&chunk_res, idx, channels).unwrap_or(false);
            (checked + 1, black + usize::from(is_black))
        })
}

/// Reads one strip and counts `(checked, black)` at its two horizontal corners on row `use_last_row`.
fn count_strip_row_corners<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    strip_idx: u32,
    fallback_width: u32,
    channels: usize,
    use_last_row: bool,
) -> (usize, usize) {
    let Ok(chunk_res) = decoder.read_chunk(strip_idx) else {
        return (0, 0);
    };
    let (data_w, data_h) = decoder.chunk_data_dimensions(strip_idx);
    let stride_w = if data_w > 0 {
        data_w as usize
    } else {
        fallback_width as usize
    };
    let row_y = if use_last_row && data_h > 0 {
        (data_h - 1) as usize
    } else {
        0
    };
    let offsets = [
        row_y * stride_w * channels,
        (row_y * stride_w + stride_w.saturating_sub(1)) * channels,
    ];
    count_chunk_black_offsets(&chunk_res, &offsets, channels)
}

/// Checks whether the GeoTIFF image corners are pure black, indicating drone NoData padding.
pub(super) fn detect_black_border_nodata<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
    channels: usize,
) -> bool {
    let (checked, black) = match decoder.get_chunk_type() {
        ChunkType::Tile => count_tiled_black_corners(decoder, width, height, channels),
        ChunkType::Strip => {
            let strip_count = decoder.strip_count().unwrap_or(1);
            if strip_count == 0 {
                return false;
            }
            let top = count_strip_row_corners(decoder, 0, width, channels, false);
            let bottom = if strip_count > 1 {
                count_strip_row_corners(decoder, strip_count - 1, width, channels, true)
            } else {
                (0, 0)
            };
            (top.0 + bottom.0, top.1 + bottom.1)
        }
    };
    checked >= 2 && black >= 2
}

/// Pure: Deduplicates chunk indices while preserving sample order.
fn dedup_preserve_order(indices: impl Iterator<Item = u32>) -> Vec<u32> {
    // Technical reason for `mut acc`: ordered deduplication accumulator in `Iterator::fold`.
    indices.fold(Vec::new(), |mut acc, idx| {
        if !acc.contains(&idx) {
            acc.push(idx);
        }
        acc
    })
}

/// Pure: Computes a deterministic evenly distributed index sample across a 2D tile grid.
fn sample_tile_grid_indices(tiles_across: u32, tiles_down: u32) -> Vec<u32> {
    let total_tiles = tiles_across * tiles_down;
    if total_tiles <= 64 {
        return (0..total_tiles).collect();
    }
    let nx = 8.min(tiles_across);
    let ny = 8.min(tiles_down);
    let grid = (0..ny).flat_map(|sy| {
        let r = if ny > 1 {
            (sy * (tiles_down - 1)) / (ny - 1)
        } else {
            0
        };
        (0..nx).map(move |sx| {
            let c = if nx > 1 {
                (sx * (tiles_across - 1)) / (nx - 1)
            } else {
                0
            };
            r * tiles_across + c
        })
    });
    dedup_preserve_order(grid)
}

/// Selects up to 64 evenly distributed tile or strip chunk indices for 16-bit histogram sampling.
fn select_sample_chunk_indices<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
) -> Vec<u32> {
    match decoder.get_chunk_type() {
        ChunkType::Tile => {
            let (tw, th) = decoder.chunk_dimensions();
            sample_tile_grid_indices(width.div_ceil(tw), height.div_ceil(th))
        }
        ChunkType::Strip => {
            let count = decoder.strip_count().unwrap_or(1);
            if count <= 64 {
                (0..count).collect()
            } else {
                dedup_preserve_order((0..64).map(|step| (step * (count - 1)) / 63))
            }
        }
    }
}

/// Pure: Checks whether a 16-bit pixel is non-nodata for histogram sampling.
fn is_valid_u16_sample(
    px: &[u16],
    channels: usize,
    has_alpha: bool,
    nodata_u16: Option<u16>,
) -> bool {
    if has_alpha && channels >= 4 && px[3] == 0 {
        return false;
    }
    let Some(nd) = nodata_u16 else {
        return true;
    };
    if channels >= 3 {
        !(px[0] == nd && px[1] == nd && px[2] == nd)
    } else {
        px[0] != nd
    }
}

/// Accumulates valid pixels from a single U16 chunk into a 65,536-bin histogram.
fn accumulate_u16_chunk_histogram(
    data: &[u16],
    channels: usize,
    has_alpha: bool,
    nodata_u16: Option<u16>,
    histogram: &mut [u64],
) -> u64 {
    let color_chans = if channels >= 3 { 3 } else { 1 };
    data.chunks_exact(channels)
        .filter(|px| is_valid_u16_sample(px, channels, has_alpha, nodata_u16))
        .fold(0u64, |added, px| {
            px[..color_chans]
                .iter()
                .for_each(|&val| histogram[val as usize] += 1);
            added + color_chans as u64
        })
}

/// Scans a sequence of chunk indices into `histogram` within the time budget.
fn scan_u16_chunks_into_histogram<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    mut indices: impl Iterator<Item = u32>,
    has_alpha: bool,
    nodata_u16: Option<u16>,
    budget: &HistogramScanBudget,
    histogram: &mut [u64],
) -> Result<u64, OrthoImportError> {
    let outcome = indices.try_fold(0u64, |samples, idx| {
        let timed_out = budget.start_time.elapsed() > budget.max_duration
            && (budget.stop_on_first_sample || samples >= 1000);
        if timed_out {
            return ControlFlow::Break(Ok(samples));
        }
        let Ok(DecodingResult::U16(data)) = decoder.read_chunk(idx) else {
            return ControlFlow::Continue(samples);
        };
        let color_type = match decoder.colortype() {
            Ok(ct) => ct,
            Err(err) => return ControlFlow::Break(Err(err.into())),
        };
        let added = accumulate_u16_chunk_histogram(
            &data,
            color_type_channels(color_type),
            has_alpha,
            nodata_u16,
            histogram,
        );
        let next_total = samples + added;
        if budget.stop_on_first_sample && next_total > 0 {
            ControlFlow::Break(Ok(next_total))
        } else {
            ControlFlow::Continue(next_total)
        }
    });

    match outcome {
        ControlFlow::Continue(samples) => Ok(samples),
        ControlFlow::Break(res) => res,
    }
}

/// Pure: Extracts `(p0.5, p99.5, is_full_range)` from a populated 65,536-bin histogram.
fn percentiles_from_histogram(histogram: &[u64], total_samples: u64) -> (f64, f64, bool) {
    if total_samples == 0 {
        return (0.0, 65535.0, true);
    }
    let p05_target = (total_samples as f64 * 0.005).round() as u64;
    let p995_target = (total_samples as f64 * 0.995).round() as u64;

    let pct_scan = histogram.iter().enumerate().try_fold(
        (0u64, 0.0f64, 65535.0f64, false),
        |(cumulative, lo, hi, found_lo), (bin, &count)| {
            let next_cum = cumulative + count;
            let (next_lo, next_found_lo) = if !found_lo && next_cum >= p05_target {
                (bin as f64, true)
            } else {
                (lo, found_lo)
            };
            if next_cum >= p995_target {
                ControlFlow::Break((next_lo, bin as f64))
            } else {
                ControlFlow::Continue((next_cum, next_lo, hi, next_found_lo))
            }
        },
    );

    let (lo, hi) = match pct_scan {
        ControlFlow::Break(bounds) => bounds,
        ControlFlow::Continue((_, lo, hi, _)) => (lo, hi),
    };
    (lo, hi, lo <= 50.0 && hi >= 65400.0)
}

/// Computes deterministic contrast percentiles `p0.5` (lo) and `p99.5` (hi) for 16-bit GeoTIFFs.
pub fn compute_16bit_percentiles<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
    has_alpha: bool,
    nodata_val: Option<f64>,
) -> Result<(f64, f64, bool), OrthoImportError> {
    // Technical reason for `let mut histogram`: heap-allocated 65,536-bin buffer updated in-place per valid pixel.
    let mut histogram = vec![0u64; 65536];
    let nodata_u16 = nodata_val.map(|nd| nd.round() as u16);
    let chunk_indices = select_sample_chunk_indices(decoder, width, height);

    let primary_budget = HistogramScanBudget {
        start_time: Instant::now(),
        max_duration: Duration::from_millis(1500),
        stop_on_first_sample: false,
    };
    let primary_samples = scan_u16_chunks_into_histogram(
        decoder,
        chunk_indices.iter().copied(),
        has_alpha,
        nodata_u16,
        &primary_budget,
        &mut histogram,
    )?;

    let total_samples = if primary_samples > 0 {
        primary_samples
    } else {
        let total_chunks = match decoder.get_chunk_type() {
            ChunkType::Tile => decoder.tile_count().unwrap_or(0),
            ChunkType::Strip => decoder.strip_count().unwrap_or(0),
        };
        let fallback_budget = HistogramScanBudget {
            start_time: primary_budget.start_time,
            max_duration: primary_budget.max_duration,
            stop_on_first_sample: true,
        };
        scan_u16_chunks_into_histogram(
            decoder,
            (0..total_chunks.min(64)).filter(|idx| !chunk_indices.contains(idx)),
            has_alpha,
            nodata_u16,
            &fallback_budget,
            &mut histogram,
        )?
    };

    Ok(percentiles_from_histogram(&histogram, total_samples))
}
