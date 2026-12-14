//! Native TIFF chunk-level cropping and general raster region decoding I/O.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use image::{DynamicImage, ImageBuffer, Rgb, Rgba};
use tiff::decoder::{ChunkType, Decoder, DecodingResult, Limits};
use tiff::tags::Tag;
use tiff::ColorType;

use super::clipper_struct::{
    ChunkBlitSpec, ClipperError, PixelBlitLayout, SliceWindow, ValidatedTiffCrop,
};

/// Pure: Checks whether a path has a TIFF file extension (`.tif` or `.tiff`).
fn is_tiff_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("tif") || ext.eq_ignore_ascii_case("tiff"))
}

/// Pure: Maps supported 8-bit TIFF color types to an exhaustive [`PixelBlitLayout`].
fn tiff_direct_crop_layout(
    color_type: ColorType,
    compression: Option<u64>,
) -> Result<PixelBlitLayout, ClipperError> {
    match color_type {
        ColorType::Gray(8) => Ok(PixelBlitLayout::Gray8ToRgb),
        ColorType::GrayA(8) => Ok(PixelBlitLayout::GrayA8ToRgba),
        ColorType::RGB(8) => Ok(PixelBlitLayout::Rgb8),
        ColorType::RGBA(8) => Ok(PixelBlitLayout::Rgba8),
        ColorType::YCbCr(8) if compression == Some(7) => Ok(PixelBlitLayout::Rgb8),
        ColorType::YCbCr(8) => Err(ClipperError::ImageError(
            "Unsupported non-JPEG YCbCr(8) TIFF compression for direct clipping".to_string(),
        )),
        other => Err(ClipperError::ImageError(format!(
            "Unsupported TIFF color type for direct clipping: {other:?}"
        ))),
    }
}

/// Pure: Copies one 8-bit pixel from `src_px` into `dst_px`, expanding Gray/GrayA to RGB/RGBA.
#[inline]
fn blit_pixel_u8(src_px: &[u8], dst_px: &mut [u8], layout: PixelBlitLayout) {
    match layout {
        PixelBlitLayout::Rgb8 | PixelBlitLayout::Rgba8 => dst_px.copy_from_slice(src_px),
        PixelBlitLayout::Gray8ToRgb => dst_px.fill(src_px[0]),
        PixelBlitLayout::GrayA8ToRgba => {
            dst_px[0..3].fill(src_px[0]);
            dst_px[3] = src_px[1];
        }
    }
}

/// Pure: Copies the overlapping pixels between a decoded 8-bit TIFF chunk and `window`.
fn blit_chunk_overlap_u8(spec: &ChunkBlitSpec<'_>, dst: &mut [u8], window: &SliceWindow) {
    let win_x1 = window.col_offset.saturating_add(window.width);
    let win_y1 = window.row_offset.saturating_add(window.height);
    let chunk_x1 = spec.chunk_origin.0.saturating_add(spec.chunk_valid_dims.0);
    let chunk_y1 = spec.chunk_origin.1.saturating_add(spec.chunk_valid_dims.1);

    let ix0 = window.col_offset.max(spec.chunk_origin.0);
    let iy0 = window.row_offset.max(spec.chunk_origin.1);
    let ix1 = win_x1.min(chunk_x1);
    let iy1 = win_y1.min(chunk_y1);
    if ix0 >= ix1 || iy0 >= iy1 || spec.src_stride_px == 0 {
        return;
    }

    let src_channels = spec.layout.src_channels();
    let dst_channels = spec.layout.dst_channels();
    let copy_w = (ix1 - ix0) as usize;
    let copy_h = (iy1 - iy0) as usize;
    let src_x0 = (ix0 - spec.chunk_origin.0) as usize;
    let src_y0 = (iy0 - spec.chunk_origin.1) as usize;
    let dst_x0 = (ix0 - window.col_offset) as usize;
    let dst_y0 = (iy0 - window.row_offset) as usize;

    let src_row_bytes = spec.src_stride_px * src_channels;
    let dst_row_bytes = window.width as usize * dst_channels;
    let dst_rows = dst
        .chunks_exact_mut(dst_row_bytes)
        .skip(dst_y0)
        .take(copy_h);
    let src_rows = spec
        .src
        .chunks_exact(src_row_bytes)
        .skip(src_y0)
        .take(copy_h);

    dst_rows.zip(src_rows).for_each(|(dst_row, src_row)| {
        let dst_pixels = dst_row[dst_x0 * dst_channels..]
            .chunks_exact_mut(dst_channels)
            .take(copy_w);
        let src_pixels = src_row[src_x0 * src_channels..]
            .chunks_exact(src_channels)
            .take(copy_w);
        dst_pixels
            .zip(src_pixels)
            .for_each(|(dst_px, src_px)| blit_pixel_u8(src_px, dst_px, spec.layout));
    });
}

/// Opens a TIFF file and validates layout, bounds, and 8-bit channel compatibility for `window`.
fn open_validated_tiff_decoder(
    source_path: &Path,
    window: &SliceWindow,
) -> Result<ValidatedTiffCrop, ClipperError> {
    let file = File::open(source_path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to open TIFF source: {e}")))?;
    // Technical reason for `let mut decoder`: `tiff::decoder::Decoder` requires `&mut self` to read tags and chunks.
    let mut decoder = Decoder::new(BufReader::new(file))
        .map_err(|e| ClipperError::ImageError(format!("Failed to initialize TIFF decoder: {e}")))?
        .with_limits(Limits::unlimited());

    if decoder.get_tag_u64(Tag::PlanarConfiguration).ok() == Some(2) {
        return Err(ClipperError::ImageError(
            "Planar TIFF layout is not supported for direct clipping".to_string(),
        ));
    }

    let (img_w, img_h) = decoder
        .dimensions()
        .map_err(|e| ClipperError::ImageError(format!("Failed to read TIFF dimensions: {e}")))?;
    if window.col_offset.saturating_add(window.width) > img_w
        || window.row_offset.saturating_add(window.height) > img_h
    {
        return Err(ClipperError::OutOfBounds);
    }

    let color_type = decoder
        .colortype()
        .map_err(|e| ClipperError::ImageError(format!("Failed to read TIFF color type: {e}")))?;
    let compression = decoder.get_tag_u64(Tag::Compression).ok();
    let layout = tiff_direct_crop_layout(color_type, compression)?;

    Ok(ValidatedTiffCrop {
        decoder,
        img_w,
        img_h,
        layout,
    })
}

/// Reads a single TIFF tile or strip chunk and blits its overlapping region into `crop_buf`.
fn decode_and_blit_chunk(
    ctx: &mut ValidatedTiffCrop,
    chunk_idx: u32,
    chunk_origin: (u32, u32),
    kind_label: &str,
    crop_buf: &mut [u8],
    window: &SliceWindow,
) -> Result<(), ClipperError> {
    let (data_w, data_h) = ctx.decoder.chunk_data_dimensions(chunk_idx);
    let valid_w = data_w.min(ctx.img_w.saturating_sub(chunk_origin.0));
    let valid_h = data_h.min(ctx.img_h.saturating_sub(chunk_origin.1));

    let chunk_bytes = match ctx.decoder.read_chunk(chunk_idx) {
        Ok(DecodingResult::U8(data)) => data,
        Ok(_) => {
            return Err(ClipperError::ImageError(format!(
                "Unexpected non-8-bit TIFF {kind_label} payload"
            )));
        }
        Err(e) => {
            return Err(ClipperError::ImageError(format!(
                "Failed to decode TIFF {kind_label} {chunk_idx}: {e}"
            )));
        }
    };

    let spec = ChunkBlitSpec {
        src: &chunk_bytes,
        src_stride_px: data_w as usize,
        layout: ctx.layout,
        chunk_origin,
        chunk_valid_dims: (valid_w, valid_h),
    };
    blit_chunk_overlap_u8(&spec, crop_buf, window);
    Ok(())
}

/// Decodes all intersecting TIFF tiles into `crop_buf`.
fn decode_tiled_tiff_region(
    ctx: &mut ValidatedTiffCrop,
    crop_buf: &mut [u8],
    window: &SliceWindow,
) -> Result<(), ClipperError> {
    let (tw, th) = ctx.decoder.chunk_dimensions();
    if tw == 0 || th == 0 {
        return Err(ClipperError::ImageError(
            "Invalid TIFF tile dimensions (0)".to_string(),
        ));
    }

    let tiles_across = ctx.img_w.div_ceil(tw);
    let first_tc = window.col_offset / tw;
    let last_tc = (window.col_offset + window.width - 1) / tw;
    let first_tr = window.row_offset / th;
    let last_tr = (window.row_offset + window.height - 1) / th;

    (first_tr..=last_tr)
        .flat_map(|tr| (first_tc..=last_tc).map(move |tc| (tr, tc)))
        .try_for_each(|(tr, tc)| {
            let chunk_idx = tr * tiles_across + tc;
            decode_and_blit_chunk(ctx, chunk_idx, (tc * tw, tr * th), "tile", crop_buf, window)
        })
}

/// Decodes all intersecting TIFF strips into `crop_buf`.
fn decode_striped_tiff_region(
    ctx: &mut ValidatedTiffCrop,
    crop_buf: &mut [u8],
    window: &SliceWindow,
) -> Result<(), ClipperError> {
    let (_, sh) = ctx.decoder.chunk_dimensions();
    if sh == 0 {
        return Err(ClipperError::ImageError(
            "Invalid TIFF strip height (0)".to_string(),
        ));
    }
    let strip_count = ctx
        .decoder
        .strip_count()
        .map_err(|e| ClipperError::ImageError(format!("Failed to read TIFF strip count: {e}")))?;
    if strip_count == 0 {
        return Err(ClipperError::ImageError(
            "TIFF image contains zero strips".to_string(),
        ));
    }

    let first_si = (window.row_offset / sh).min(strip_count - 1);
    let last_si = ((window.row_offset + window.height - 1) / sh).min(strip_count - 1);
    (first_si..=last_si)
        .try_for_each(|si| decode_and_blit_chunk(ctx, si, (0, si * sh), "strip", crop_buf, window))
}

/// Pure: Wraps raw RGB8 or RGBA8 bytes into a [`DynamicImage`].
fn build_dynamic_image_from_buffer(
    width: u32,
    height: u32,
    layout: PixelBlitLayout,
    crop_buf: Vec<u8>,
) -> Result<DynamicImage, ClipperError> {
    match layout {
        PixelBlitLayout::Gray8ToRgb | PixelBlitLayout::Rgb8 => {
            ImageBuffer::<Rgb<u8>, Vec<u8>>::from_raw(width, height, crop_buf)
                .map(DynamicImage::ImageRgb8)
                .ok_or_else(|| {
                    ClipperError::ImageError("Failed to construct cropped RGB8 image".to_string())
                })
        }
        PixelBlitLayout::GrayA8ToRgba | PixelBlitLayout::Rgba8 => {
            ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width, height, crop_buf)
                .map(DynamicImage::ImageRgba8)
                .ok_or_else(|| {
                    ClipperError::ImageError("Failed to construct cropped RGBA8 image".to_string())
                })
        }
    }
}

/// Decodes only the TIFF tiles/strips intersecting `window` via `tiff::Decoder`.
fn crop_tiff_region_to_dynamic_image(
    source_path: &Path,
    window: &SliceWindow,
) -> Result<DynamicImage, ClipperError> {
    if window.width == 0 || window.height == 0 {
        return Err(ClipperError::OutOfBounds);
    }

    // Technical reason for `let mut ctx`: owns `tiff::decoder::Decoder` which requires `&mut self` to read chunks.
    let mut ctx = open_validated_tiff_decoder(source_path, window)?;
    let total_bytes = (window.width as usize)
        .checked_mul(window.height as usize)
        .and_then(|px| px.checked_mul(ctx.layout.dst_channels()))
        .ok_or_else(|| ClipperError::ImageError("Crop buffer size overflow".to_string()))?;
    // Technical reason for `let mut crop_buf`: output crop pixel buffer filled in-place from intersecting TIFF chunks.
    let mut crop_buf = vec![0u8; total_bytes];

    match ctx.decoder.get_chunk_type() {
        ChunkType::Tile => decode_tiled_tiff_region(&mut ctx, &mut crop_buf, window)?,
        ChunkType::Strip => decode_striped_tiff_region(&mut ctx, &mut crop_buf, window)?,
    }

    build_dynamic_image_from_buffer(window.width, window.height, ctx.layout, crop_buf)
}

/// Decodes a cropped sub-image region from TIFF (chunk-level native decoder, supporting
/// `YCbCr(8)`) or PNG/JPEG (`image::open`).
pub(super) fn decode_cropped_region(
    source_img_path: &Path,
    window: &SliceWindow,
) -> Result<DynamicImage, ClipperError> {
    if is_tiff_path(source_img_path) {
        return match crop_tiff_region_to_dynamic_image(source_img_path, window) {
            Ok(img) => Ok(img),
            Err(tiff_err) => image::open(source_img_path)
                .map(|img| {
                    img.crop_imm(
                        window.col_offset,
                        window.row_offset,
                        window.width,
                        window.height,
                    )
                })
                .map_err(|_| tiff_err),
        };
    }

    let img = image::open(source_img_path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to open source image: {e}")))?;
    Ok(img.crop_imm(
        window.col_offset,
        window.row_offset,
        window.width,
        window.height,
    ))
}

/// Reads raster pixel dimensions without failing on `YCbCr(8)` TIFF headers.
pub(super) fn read_source_dimensions(path: &Path) -> Result<(u32, u32), ClipperError> {
    if is_tiff_path(path) {
        let file = File::open(path)
            .map_err(|e| ClipperError::ImageError(format!("Failed to open TIFF header: {e}")))?;
        // Technical reason for `let mut decoder`: `tiff::decoder::Decoder` requires `&mut self` to read IFD dimensions.
        let mut decoder = Decoder::new(BufReader::new(file))
            .map_err(|e| ClipperError::ImageError(format!("Failed to read TIFF header: {e}")))?;
        return decoder
            .dimensions()
            .map_err(|e| ClipperError::ImageError(format!("Failed to read TIFF dimensions: {e}")));
    }
    image::image_dimensions(path).map_err(|e| ClipperError::ImageError(e.to_string()))
}

/// Crops a sub-image region from the source image file and saves it as a PNG.
pub fn crop_raster_region(
    source_img_path: &Path,
    window: &SliceWindow,
    output_path: &Path,
) -> Result<(), ClipperError> {
    let cropped = decode_cropped_region(source_img_path, window)?;
    cropped
        .save(output_path)
        .map_err(|e| ClipperError::ImageError(format!("Failed to save clipped image: {e}")))
}
