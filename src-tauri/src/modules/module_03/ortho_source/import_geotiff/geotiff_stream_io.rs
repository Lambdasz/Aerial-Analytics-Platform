//! Streaming GeoTIFF tile-row and strip assembly into `StreamingResampler`.

use std::io::{Read, Seek};

use tiff::decoder::{ChunkType, Decoder, DecodingResult};
use tiff::ColorType;

use super::super::imaging::streaming_resampler_logic::StreamingResampler;
use super::super::runtime::job_lifecycle_io::CancellationToken;
use super::geotiff_radiometry_io::color_type_channels;
use super::geotiff_struct::{
    StreamOutputFormat, StreamPixelConfig, StripSliceSpec, TileBlitParams, TileRowGeometry,
};
use crate::modules::module_03::error::OrthoImportError;

/// Blits one decoded U16 tile into a full-width tile-row strip buffer.
fn blit_tile_into_strip_u16(tile_data: &[u16], p: TileBlitParams, strip_buf: &mut [u16]) {
    let src_row_len = p.data_w as usize * p.cfg.src_channels;
    if src_row_len == 0 || p.valid_w == 0 || p.valid_h == 0 {
        return;
    }
    let dst_channels = p.cfg.dst_format.channels();
    let dst_rows = strip_buf
        .chunks_exact_mut(p.width_usize * dst_channels)
        .take(p.valid_h);
    dst_rows
        .zip(tile_data.chunks_exact(src_row_len))
        .for_each(|(dst_row, src_row)| {
            let dst_pixels = dst_row[p.tile_x * dst_channels..]
                .chunks_exact_mut(dst_channels)
                .take(p.valid_w);
            dst_pixels
                .zip(src_row.chunks_exact(p.cfg.src_channels))
                .for_each(|(dst_px, src_px)| blit_pixel_u16(src_px, dst_px, p.cfg));
        });
}

/// Blits one decoded U8 tile into a full-width tile-row strip buffer.
fn blit_tile_into_strip_u8(tile_data: &[u8], p: TileBlitParams, strip_buf: &mut [u8]) {
    let src_row_len = p.data_w as usize * p.cfg.src_channels;
    if src_row_len == 0 || p.valid_w == 0 || p.valid_h == 0 {
        return;
    }
    let dst_channels = p.cfg.dst_format.channels();
    let dst_rows = strip_buf
        .chunks_exact_mut(p.width_usize * dst_channels)
        .take(p.valid_h);
    dst_rows
        .zip(tile_data.chunks_exact(src_row_len))
        .for_each(|(dst_row, src_row)| {
            let dst_pixels = dst_row[p.tile_x * dst_channels..]
                .chunks_exact_mut(dst_channels)
                .take(p.valid_w);
            dst_pixels
                .zip(src_row.chunks_exact(p.cfg.src_channels))
                .for_each(|(dst_px, src_px)| blit_pixel_u8(src_px, dst_px, p.cfg));
        });
}

/// Assembles and feeds one full tile-row of a 16-bit tiled GeoTIFF into `resampler`.
fn stream_tiled_row_u16<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    geom: TileRowGeometry,
    cfg: StreamPixelConfig,
    resampler: &mut StreamingResampler,
    cancel_token: Option<&CancellationToken>,
) -> Result<(), OrthoImportError> {
    let width_usize = geom.width as usize;
    let dst_channels = cfg.dst_format.channels();
    // Technical reason for `let mut strip_buf`: single tile-row strip buffer populated in-place from horizontal tiles.
    let mut strip_buf = vec![0u16; width_usize * geom.actual_h as usize * dst_channels];

    (0..geom.tiles_across).for_each(|tc| {
        let chunk_idx = geom.tr * geom.tiles_across + tc;
        if let Ok(DecodingResult::U16(tile_data)) = decoder.read_chunk(chunk_idx) {
            let (data_w, data_h) = decoder.chunk_data_dimensions(chunk_idx);
            let params = TileBlitParams {
                data_w,
                valid_w: data_w.min(geom.width.saturating_sub(tc * geom.tw)) as usize,
                valid_h: data_h.min(geom.actual_h) as usize,
                tile_x: (tc * geom.tw) as usize,
                width_usize,
                cfg,
            };
            blit_tile_into_strip_u16(&tile_data, params, &mut strip_buf);
        }
    });

    let (lo, hi) = cfg.u16_stretch;
    strip_buf
        .chunks_exact(width_usize * dst_channels)
        .enumerate()
        .try_for_each(|(y, row)| {
            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                return Err(OrthoImportError::Dibatalkan);
            }
            resampler.push_row_u16(geom.tr * geom.th + y as u32, row, lo, hi, cancel_token)
        })
}

/// Assembles and feeds one full tile-row of an 8-bit tiled GeoTIFF into `resampler`.
fn stream_tiled_row_u8<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    geom: TileRowGeometry,
    cfg: StreamPixelConfig,
    resampler: &mut StreamingResampler,
    cancel_token: Option<&CancellationToken>,
) -> Result<(), OrthoImportError> {
    let width_usize = geom.width as usize;
    let dst_channels = cfg.dst_format.channels();
    // Technical reason for `let mut strip_buf`: single tile-row strip buffer populated in-place from horizontal tiles.
    let mut strip_buf = vec![0u8; width_usize * geom.actual_h as usize * dst_channels];

    (0..geom.tiles_across).for_each(|tc| {
        let chunk_idx = geom.tr * geom.tiles_across + tc;
        if let Ok(DecodingResult::U8(tile_data)) = decoder.read_chunk(chunk_idx) {
            let (data_w, data_h) = decoder.chunk_data_dimensions(chunk_idx);
            let params = TileBlitParams {
                data_w,
                valid_w: data_w.min(geom.width.saturating_sub(tc * geom.tw)) as usize,
                valid_h: data_h.min(geom.actual_h) as usize,
                tile_x: (tc * geom.tw) as usize,
                width_usize,
                cfg,
            };
            blit_tile_into_strip_u8(&tile_data, params, &mut strip_buf);
        }
    });

    strip_buf
        .chunks_exact(width_usize * dst_channels)
        .enumerate()
        .try_for_each(|(y, row)| {
            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                return Err(OrthoImportError::Dibatalkan);
            }
            resampler.push_row_u8(geom.tr * geom.th + y as u32, row, cancel_token)
        })
}

/// Streams all tile rows of a tiled GeoTIFF into `resampler`.
fn stream_tiled_geotiff<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
    cfg: StreamPixelConfig,
    resampler: &mut StreamingResampler,
    cancel_token: Option<&CancellationToken>,
) -> Result<(), OrthoImportError> {
    let (tw, th) = decoder.chunk_dimensions();
    let tiles_across = width.div_ceil(tw);
    let tiles_down = height.div_ceil(th);

    (0..tiles_down).try_for_each(|tr| {
        let geom = TileRowGeometry {
            tr,
            tw,
            th,
            tiles_across,
            width,
            actual_h: (height - tr * th).min(th),
        };
        if cfg.is_16bit {
            stream_tiled_row_u16(decoder, geom, cfg, resampler, cancel_token)
        } else {
            stream_tiled_row_u8(decoder, geom, cfg, resampler, cancel_token)
        }
    })
}

/// Streams one 16-bit strip into `resampler`, returning the updated `current_y`.
fn stream_strip_u16(
    strip_data: &[u16],
    spec: StripSliceSpec,
    resampler: &mut StreamingResampler,
    cancel_token: Option<&CancellationToken>,
) -> Result<u32, OrthoImportError> {
    let (lo, hi) = spec.cfg.u16_stretch;
    let dst_channels = spec.cfg.dst_format.channels();
    // Technical reason for `let mut row_buf`: single reusable row buffer per strip row to keep RAM O(1).
    let mut row_buf = vec![0u16; spec.width_usize * dst_channels];

    strip_data
        .chunks_exact(spec.src_row_len)
        .take(spec.remaining_h)
        .try_fold(spec.current_y, |y_abs, src_row| {
            row_buf
                .chunks_exact_mut(dst_channels)
                .take(spec.valid_w)
                .zip(src_row.chunks_exact(spec.cfg.src_channels))
                .for_each(|(dst_px, src_px)| blit_pixel_u16(src_px, dst_px, spec.cfg));
            resampler.push_row_u16(y_abs, &row_buf, lo, hi, cancel_token)?;
            Ok(y_abs + 1)
        })
}

/// Streams one 8-bit strip into `resampler`, returning the updated `current_y`.
fn stream_strip_u8(
    strip_data: &[u8],
    spec: StripSliceSpec,
    resampler: &mut StreamingResampler,
    cancel_token: Option<&CancellationToken>,
) -> Result<u32, OrthoImportError> {
    let dst_channels = spec.cfg.dst_format.channels();
    // Technical reason for `let mut row_buf`: single reusable row buffer per strip row to keep RAM O(1).
    let mut row_buf = vec![0u8; spec.width_usize * dst_channels];

    strip_data
        .chunks_exact(spec.src_row_len)
        .take(spec.remaining_h)
        .try_fold(spec.current_y, |y_abs, src_row| {
            row_buf
                .chunks_exact_mut(dst_channels)
                .take(spec.valid_w)
                .zip(src_row.chunks_exact(spec.cfg.src_channels))
                .for_each(|(dst_px, src_px)| blit_pixel_u8(src_px, dst_px, spec.cfg));
            resampler.push_row_u8(y_abs, &row_buf, cancel_token)?;
            Ok(y_abs + 1)
        })
}

/// Streams all strips of a stripped GeoTIFF into `resampler`.
fn stream_striped_geotiff<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
    cfg: StreamPixelConfig,
    resampler: &mut StreamingResampler,
    cancel_token: Option<&CancellationToken>,
) -> Result<(), OrthoImportError> {
    let strip_count = decoder.strip_count().unwrap_or(1);
    let width_usize = width as usize;

    let _ = (0..strip_count).try_fold(0u32, |current_y, si| {
        if cancel_token.is_some_and(CancellationToken::is_cancelled) {
            return Err(OrthoImportError::Dibatalkan);
        }
        let (data_w, data_h) = decoder.chunk_data_dimensions(si);
        let src_row_len = data_w as usize * cfg.src_channels;
        let remaining_h = (data_h as usize).min(height.saturating_sub(current_y) as usize);
        if src_row_len == 0 || remaining_h == 0 {
            return Ok(current_y);
        }
        let spec = StripSliceSpec {
            src_row_len,
            valid_w: data_w.min(width) as usize,
            remaining_h,
            width_usize,
            current_y,
            cfg,
        };
        if cfg.is_16bit {
            match decoder.read_chunk(si) {
                Ok(DecodingResult::U16(data)) => {
                    stream_strip_u16(&data, spec, resampler, cancel_token)
                }
                _ => Ok(current_y),
            }
        } else {
            match decoder.read_chunk(si) {
                Ok(DecodingResult::U8(data)) => {
                    stream_strip_u8(&data, spec, resampler, cancel_token)
                }
                _ => Ok(current_y),
            }
        }
    })?;
    Ok(())
}

/// Processes all GeoTIFF image data and streams it into `StreamingResampler`.
#[allow(clippy::too_many_arguments)]
pub fn stream_geotiff_to_resampler<R: Read + Seek>(
    decoder: &mut Decoder<R>,
    width: u32,
    height: u32,
    resampler: &mut StreamingResampler,
    u16_stretch: Option<(f64, f64)>,
    nodata_val: Option<f64>,
    is_min_is_white: bool,
    cancel_token: Option<&CancellationToken>,
) -> Result<(), OrthoImportError> {
    let color_type = decoder.colortype()?;
    let is_16bit = matches!(
        color_type,
        ColorType::Gray(16)
            | ColorType::GrayA(16)
            | ColorType::RGB(16)
            | ColorType::RGBA(16)
            | ColorType::YCbCr(16)
    );
    let dst_format = if resampler.channels() == 4 {
        StreamOutputFormat::Rgba
    } else {
        StreamOutputFormat::Rgb
    };
    let cfg = StreamPixelConfig {
        src_channels: color_type_channels(color_type),
        dst_format,
        nodata_val,
        is_min_is_white,
        is_16bit,
        u16_stretch: u16_stretch.unwrap_or((0.0, 65535.0)),
    };

    match decoder.get_chunk_type() {
        ChunkType::Tile => {
            stream_tiled_geotiff(decoder, width, height, cfg, resampler, cancel_token)
        }
        ChunkType::Strip => {
            stream_striped_geotiff(decoder, width, height, cfg, resampler, cancel_token)
        }
    }
}

/// Pure: Checks if an 8-bit pixel matches the configured nodata value.
#[inline]
fn is_nodata_u8(src: &[u8], src_g: u8, src_ch: usize, nodata_val: Option<f64>) -> bool {
    let Some(nd) = nodata_val else {
        return false;
    };
    let nd_u8 = nd.round() as u8;
    if src_ch >= 3 {
        if nd_u8 == 0 {
            src[0] <= 2 && src[1] <= 2 && src[2] <= 2
        } else {
            src[0] == nd_u8 && src[1] == nd_u8 && src[2] == nd_u8
        }
    } else if nd_u8 == 0 {
        src_g <= 2
    } else {
        src_g == nd_u8
    }
}

/// Pure: Blits and normalizes an 8-bit source pixel into the destination buffer.
#[inline]
fn blit_pixel_u8(src: &[u8], dst: &mut [u8], cfg: StreamPixelConfig) {
    let src_g = if cfg.is_min_is_white && cfg.src_channels == 1 {
        255 - src[0]
    } else {
        src[0]
    };

    match cfg.dst_format {
        StreamOutputFormat::Rgba => {
            if is_nodata_u8(src, src_g, cfg.src_channels, cfg.nodata_val) {
                dst[0..4].fill(0);
            } else if cfg.src_channels >= 4 {
                dst[0..4].copy_from_slice(&src[0..4]);
            } else if cfg.src_channels >= 3 {
                dst[0..3].copy_from_slice(&src[0..3]);
                dst[3] = 255;
            } else {
                dst[0..3].fill(src_g);
                dst[3] = 255;
            }
        }
        StreamOutputFormat::Rgb => {
            if cfg.src_channels >= 3 {
                dst[0..3].copy_from_slice(&src[0..3]);
            } else {
                dst[0..3].fill(src_g);
            }
        }
    }
}

/// Pure: Checks if a 16-bit pixel matches the configured nodata value.
#[inline]
fn is_nodata_u16(src: &[u16], src_g: u16, src_ch: usize, nodata_val: Option<f64>) -> bool {
    let Some(nd) = nodata_val else {
        return false;
    };
    let nd_u16 = nd.round() as u16;
    if src_ch >= 3 {
        if nd_u16 == 0 {
            src[0] <= 500 && src[1] <= 500 && src[2] <= 500
        } else {
            src[0] == nd_u16 && src[1] == nd_u16 && src[2] == nd_u16
        }
    } else if nd_u16 == 0 {
        src_g <= 500
    } else {
        src_g == nd_u16
    }
}

/// Pure: Blits and normalizes a 16-bit source pixel into the destination buffer.
#[inline]
fn blit_pixel_u16(src: &[u16], dst: &mut [u16], cfg: StreamPixelConfig) {
    let src_g = if cfg.is_min_is_white && cfg.src_channels == 1 {
        65535 - src[0]
    } else {
        src[0]
    };

    match cfg.dst_format {
        StreamOutputFormat::Rgba => {
            if is_nodata_u16(src, src_g, cfg.src_channels, cfg.nodata_val) {
                dst[0..4].fill(0);
            } else if cfg.src_channels >= 4 {
                dst[0..4].copy_from_slice(&src[0..4]);
            } else if cfg.src_channels >= 3 {
                dst[0..3].copy_from_slice(&src[0..3]);
                dst[3] = 65535;
            } else {
                dst[0..3].fill(src_g);
                dst[3] = 65535;
            }
        }
        StreamOutputFormat::Rgb => {
            if cfg.src_channels >= 3 {
                dst[0..3].copy_from_slice(&src[0..3]);
            } else {
                dst[0..3].fill(src_g);
            }
        }
    }
}
