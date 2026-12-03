//! Berkas ini berisi logika murni resampling piksel dan parsing header JPEG dari buffer (zero I/O).
//!
//! Catatan fungsi bawaan Rust: memanfaatkan operasi slice (`chunks_exact`, `len`), iterator
//! (`map`, `zip`, `collect`), serta `Ord::max` (`u32::max`) untuk penskalaan dimensi target.
//!
//! Komponen dan fungsi yang didefinisikan dalam berkas ini:
//! - `parse_jpeg_sof_from_bytes`: Mem-parse marker SOF JPEG (Baseline/Progressive/Arithmetic/12-bit/CMYK) dari buffer header.
//! - `expand_grayscale_to_rgb_parallel`: Mengonversi baris/frame grayscale ke RGB secara paralel via Rayon.
//! - `expand_grayscale_alpha_to_rgba_parallel`: Mengonversi baris/frame grayscale+alpha ke RGBA secara paralel via Rayon.
//! - `resample_rgb_buffer_parallel`: Meresampling buffer RGB mentah secara paralel per baris output dengan Rayon.
//! - `resample_dynamic_image_box_filter`: Box-filter resampling `DynamicImage` secara paralel via Rayon.
//! - `resample_rgb_image_box_filter`: Box-filter resampling `RgbImage` secara paralel via Rayon.

use rayon::prelude::*;

use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::constants::MAX_PROGRESSIVE_JPEG_PIXELS;
use crate::modules::module_03::ortho_source::streaming_resampler::{
    resample_buffer_parallel, ChannelCount,
};

/// Hasil inspeksi marker SOF dari buffer header JPEG.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JpegHeaderProbe {
    /// Marker SOF ditemukan (`(is_progressive, width, height)`).
    Found {
        is_progressive: bool,
        width: u32,
        height: u32,
    },
    /// Buffer 128 KB awal belum memuat marker SOF (butuh fallback dimensi).
    NotFoundInPrefix,
}

/// Mem-parse header marker SOF JPEG murni dari irisan byte (`&[u8]`) tanpa akses disk.
pub fn parse_jpeg_sof_from_bytes(buf: &[u8]) -> Result<JpegHeaderProbe, OrthoImportError> {
    if buf.len() < 4 || buf[0] != 0xFF || buf[1] != 0xD8 {
        return Err(OrthoImportError::FormatTidakDidukung(
            "Berkas bukan berkas JPEG yang valid".to_string(),
        ));
    }

    let mut i = 2usize;
    while i + 8 < buf.len() {
        if buf[i] != 0xFF {
            i += 1;
            continue;
        }

        let marker = buf[i + 1];
        if marker == 0xFF || marker == 0x00 {
            i += 1;
            continue;
        }

        if (0xD0..=0xD9).contains(&marker) {
            i += 2;
            continue;
        }

        let segment_len = ((buf[i + 2] as usize) << 8) | (buf[i + 3] as usize);

        // Tolak Arithmetic Coding (SOF9/10/11/13..15)
        if marker == 0xC9 || marker == 0xCA || marker == 0xCB || (0xCD..=0xCF).contains(&marker) {
            return Err(OrthoImportError::FormatTidakDidukung(
                "JPEG dengan pengkodean arithmetic (SOF9/SOF10) tidak didukung. Harap simpan citra dengan Huffman coding standar."
                    .to_string(),
            ));
        }

        // Validasi precision & jumlah komponen pada marker SOF
        if (0xC0..=0xC7).contains(&marker) && marker != 0xC4 && i + 9 < buf.len() {
            let precision = buf[i + 4];
            if precision == 12 {
                return Err(OrthoImportError::FormatTidakDidukung(
                    "JPEG 12-bit tidak didukung. Hanya JPEG 8-bit yang didukung.".to_string(),
                ));
            }
            let components = buf[i + 9];
            if components == 4 {
                return Err(OrthoImportError::FormatTidakDidukung(
                    "JPEG dengan 4 komponen warna (CMYK/YCCK) tidak didukung. Harap konversi citra ke ruang warna RGB."
                        .to_string(),
                ));
            }
        }

        // SOF2: Progressive DCT
        if marker == 0xC2 {
            let height = ((buf[i + 5] as u32) << 8) | (buf[i + 6] as u32);
            let width = ((buf[i + 7] as u32) << 8) | (buf[i + 8] as u32);
            let total_pixels = width as u64 * height as u64;

            if total_pixels > MAX_PROGRESSIVE_JPEG_PIXELS {
                return Err(OrthoImportError::MelebihiBatas {
                    width,
                    height,
                    max_dimension: 6324,
                    message: format!(
                        "JPEG progressive dengan resolusi {}x{} (total {:.1} MP) melebihi batas aman 40 MP. Harap simpan citra sebagai baseline JPEG atau PNG.",
                        width, height, total_pixels as f64 / 1_000_000.0
                    ),
                });
            }

            return Ok(JpegHeaderProbe::Found {
                is_progressive: true,
                width,
                height,
            });
        }

        // SOF0 / SOF1: Baseline / Extended sequential
        if marker == 0xC0 || marker == 0xC1 {
            let height = ((buf[i + 5] as u32) << 8) | (buf[i + 6] as u32);
            let width = ((buf[i + 7] as u32) << 8) | (buf[i + 8] as u32);
            return Ok(JpegHeaderProbe::Found {
                is_progressive: false,
                width,
                height,
            });
        }

        i += 2 + segment_len;
    }

    Ok(JpegHeaderProbe::NotFoundInPrefix)
}

/// Mengonversi buffer grayscale 8-bit menjadi RGB 3-channel secara paralel menggunakan Rayon.
pub fn expand_grayscale_to_rgb_parallel(gray: &[u8]) -> Vec<u8> {
    let mut rgb = vec![0u8; gray.len() * 3];
    rgb.par_chunks_exact_mut(3)
        .zip(gray.par_iter())
        .for_each(|(dst, &g)| {
            dst[0] = g;
            dst[1] = g;
            dst[2] = g;
        });
    rgb
}

/// Mengonversi buffer grayscale+alpha 8-bit menjadi RGBA 4-channel secara paralel menggunakan Rayon.
pub fn expand_grayscale_alpha_to_rgba_parallel(gray_alpha: &[u8]) -> Vec<u8> {
    let px_count = gray_alpha.len() / 2;
    let mut rgba = vec![0u8; px_count * 4];
    rgba.par_chunks_exact_mut(4)
        .zip(gray_alpha.par_chunks_exact(2))
        .for_each(|(dst, src)| {
            dst[0] = src[0];
            dst[1] = src[0];
            dst[2] = src[0];
            dst[3] = src[1];
        });
    rgba
}

/// Meresampling buffer piksel RGB mentah ke batas `target_dim` secara paralel dengan Rayon (`par_chunks_mut`).
pub fn resample_rgb_buffer_parallel(
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    target_dim: u32,
) -> Result<image::RgbImage, OrthoImportError> {
    let cur_longest = width.max(height);
    if cur_longest > target_dim && target_dim > 0 {
        let resampled =
            resample_buffer_parallel(&pixels, width, height, target_dim, ChannelCount::Rgb)?;
        image::RgbImage::from_raw(resampled.width, resampled.height, resampled.data).ok_or_else(
            || {
                OrthoImportError::InternalError(
                    "Ukuran buffer hasil resampling JPEG tidak sesuai".to_string(),
                )
            },
        )
    } else {
        image::RgbImage::from_raw(width, height, pixels).ok_or_else(|| {
            OrthoImportError::InternalError("Ukuran buffer piksel JPEG tidak sesuai".to_string())
        })
    }
}

/// Resample sebuah `DynamicImage` ke batas target secara paralel per baris output dengan Rayon.
pub fn resample_dynamic_image_box_filter(
    image: &image::DynamicImage,
    target_dim: u32,
) -> Result<image::DynamicImage, OrthoImportError> {
    let (orig_w, orig_h) = (image.width(), image.height());
    let longest = orig_w.max(orig_h);
    if longest <= target_dim || target_dim == 0 {
        return Ok(image.clone());
    }

    if image.color().has_alpha() {
        let rgba = image.to_rgba8();
        let resampled = resample_buffer_parallel(
            rgba.as_raw(),
            orig_w,
            orig_h,
            target_dim,
            ChannelCount::Rgba,
        )?;
        let out_img = image::RgbaImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError("Buffer RGBA resample gagal".to_string())
            })?;
        Ok(image::DynamicImage::ImageRgba8(out_img))
    } else {
        let rgb = image.to_rgb8();
        let resampled =
            resample_buffer_parallel(rgb.as_raw(), orig_w, orig_h, target_dim, ChannelCount::Rgb)?;
        let out_img = image::RgbImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError("Buffer RGB resample gagal".to_string())
            })?;
        Ok(image::DynamicImage::ImageRgb8(out_img))
    }
}

/// Resample sebuah `RgbImage` ke batas target secara paralel per baris output dengan Rayon.
pub fn resample_rgb_image_box_filter(
    rgb: &image::RgbImage,
    target_dim: u32,
) -> Result<image::RgbImage, OrthoImportError> {
    let (orig_w, orig_h) = (rgb.width(), rgb.height());
    let longest = orig_w.max(orig_h);
    if longest <= target_dim || target_dim == 0 {
        return Ok(rgb.clone());
    }

    let resampled =
        resample_buffer_parallel(rgb.as_raw(), orig_w, orig_h, target_dim, ChannelCount::Rgb)?;
    image::RgbImage::from_raw(resampled.width, resampled.height, resampled.data)
        .ok_or_else(|| OrthoImportError::InternalError("Buffer RGB resample gagal".to_string()))
}
