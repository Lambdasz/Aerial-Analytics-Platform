//! Berkas ini berisi operasi I/O pembukaan & dekoding berkas citra JPEG dan PNG dari disk.
//!
//! Daftar Fungsi:
//! - `detect_jpeg_progressive_and_dimensions`: Membaca 128 KB awal berkas JPEG dan memanggil `parse_jpeg_sof_from_bytes`.
//! - `decode_and_scale_jpeg_idct`: Mendecode JPEG dengan IDCT downscaling lalu meresampling secara paralel via Rayon.
//! - `decode_and_scale_png`: Membuka PNG dari disk dan melakukan resampling (paralel untuk interlaced, streaming O(1) RAM untuk non-interlaced).

use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::constants::MAX_IMAGE_DIMENSION_PX;
use crate::modules::module_03::ortho_source::jpeg_wrapper::decode_jpeg_with_idct_scale;
use crate::modules::module_03::ortho_source::pipeline::image_resampling_logic::{
    expand_grayscale_alpha_to_rgba_parallel, expand_grayscale_to_rgb_parallel,
    parse_jpeg_sof_from_bytes, resample_rgb_buffer_parallel, JpegHeaderProbe,
};
use crate::modules::module_03::ortho_source::streaming_resampler::{
    resample_buffer_parallel, ChannelCount, StreamingResampler,
};

/// Mendeteksi apakah berkas JPEG bertipe progressive (SOF2 marker) dan mengekstrak dimensi.
/// Menolak JPEG progressive > 40 MP secara instan tanpa mengalokasikan RAM buffer piksel.
pub fn detect_jpeg_progressive_and_dimensions(
    path: &Path,
) -> Result<(bool, u32, u32), OrthoImportError> {
    let mut file = File::open(path)
        .map_err(|e| OrthoImportError::FileKorup(format!("Gagal membuka berkas JPEG: {}", e)))?;
    let mut buf = Vec::new();
    Read::by_ref(&mut file)
        .take(131072)
        .read_to_end(&mut buf)
        .map_err(|e| OrthoImportError::FileKorup(format!("Gagal membaca header JPEG: {}", e)))?;

    match parse_jpeg_sof_from_bytes(&buf)? {
        JpegHeaderProbe::Found {
            is_progressive,
            width,
            height,
        } => Ok((is_progressive, width, height)),
        JpegHeaderProbe::NotFoundInPrefix => {
            let (w, h) = image::image_dimensions(path).map_err(|e| {
                OrthoImportError::FileKorup(format!("Gagal membaca dimensi berkas JPEG: {}", e))
            })?;
            Ok((false, w, h))
        }
    }
}

/// Mendecode baseline JPEG dengan IDCT Downscaling ke batas target (4.096 px)
/// lalu meresampling buffer hasil secara paralel menggunakan Rayon.
pub fn decode_and_scale_jpeg_idct(
    source_path: &Path,
    target_dim: u32,
) -> Result<image::RgbImage, OrthoImportError> {
    let decoded = decode_jpeg_with_idct_scale(source_path, target_dim)?;
    resample_rgb_buffer_parallel(decoded.pixels, decoded.width, decoded.height, target_dim)
}

/// Mendecode PNG dan memeriksa channel alpha.
/// - PNG non-interlaced diproses baris-demi-baris via `StreamingResampler` (RAM O(1) < 50 KB).
/// - PNG interlaced (Adam7 <= 25 MP) didecode penuh lalu di-resample secara paralel menggunakan Rayon.
pub fn decode_and_scale_png(
    source_path: &Path,
    target_dim: u32,
) -> Result<(image::DynamicImage, bool), OrthoImportError> {
    let file = File::open(source_path)
        .map_err(|e| OrthoImportError::FileKorup(format!("Gagal membuka berkas PNG: {}", e)))?;
    let buf_reader = BufReader::new(file);

    let mut decoder = png::Decoder::new(buf_reader);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder
        .read_info()
        .map_err(|e| OrthoImportError::FileKorup(format!("Gagal membaca info PNG: {}", e)))?;

    let info = reader.info();
    let (orig_w, orig_h) = (info.width, info.height);
    let (color_type, _bit_depth) = reader.output_color_type();
    let is_interlaced = info.interlaced;

    if color_type != png::ColorType::Rgba
        && color_type != png::ColorType::Rgb
        && color_type != png::ColorType::Grayscale
        && color_type != png::ColorType::GrayscaleAlpha
    {
        return Err(OrthoImportError::FormatTidakDidukung(
            "Format warna PNG tidak didukung.".to_string(),
        ));
    }

    let has_alpha =
        color_type == png::ColorType::Rgba || color_type == png::ColorType::GrayscaleAlpha;

    let total_pixels = orig_w as u64 * orig_h as u64;

    if orig_w > MAX_IMAGE_DIMENSION_PX
        || orig_h > MAX_IMAGE_DIMENSION_PX
        || total_pixels > 144_000_000
    {
        return Err(OrthoImportError::MelebihiBatas {
            width: orig_w,
            height: orig_h,
            max_dimension: MAX_IMAGE_DIMENSION_PX,
            message: format!(
                "Dimensi PNG {}x{} melebihi batas aman 144 MP.",
                orig_w, orig_h
            ),
        });
    }

    if is_interlaced && total_pixels > 25_000_000 {
        return Err(OrthoImportError::MelebihiBatas {
            width: orig_w,
            height: orig_h,
            max_dimension: 5000,
            message: format!(
                "PNG interlaced (Adam7) dengan resolusi {}x{} ({:.1} MP) melebihi batas aman 25 MP karena memerlukan alokasi frame penuh di memori. Harap simpan citra sebagai PNG non-interlaced atau JPEG.",
                orig_w, orig_h, total_pixels as f64 / 1_000_000.0
            ),
        });
    }

    let channel_count = if has_alpha {
        ChannelCount::Rgba
    } else {
        ChannelCount::Rgb
    };

    let resampled = if is_interlaced {
        // Interlaced (Adam7) <= 25 MP: seluruh frame di memori -> ekspan kanal + resample paralel Rayon
        let mut buf = vec![0; reader.output_buffer_size()];
        let output_info = reader.next_frame(&mut buf).map_err(|e| {
            OrthoImportError::FileKorup(format!("Gagal mendecode frame PNG interlaced: {}", e))
        })?;
        buf.truncate(output_info.buffer_size());

        let normalized_buf = match color_type {
            png::ColorType::Grayscale => expand_grayscale_to_rgb_parallel(&buf),
            png::ColorType::GrayscaleAlpha => expand_grayscale_alpha_to_rgba_parallel(&buf),
            _ => buf,
        };
        resample_buffer_parallel(&normalized_buf, orig_w, orig_h, target_dim, channel_count)?
    } else {
        // Non-interlaced: streaming langsung per baris via reader.next_row() agar RAM O(1)
        let mut resampler = StreamingResampler::new(orig_w, orig_h, target_dim, channel_count)?;
        let mut y_in = 0u32;
        while let Some(row) = reader
            .next_row()
            .map_err(|e| OrthoImportError::FileKorup(format!("Gagal membaca baris PNG: {}", e)))?
        {
            let row_slice = row.data();
            match color_type {
                png::ColorType::Rgba | png::ColorType::Rgb => {
                    resampler.push_row_u8(y_in, row_slice, None)?;
                }
                png::ColorType::Grayscale => {
                    let rgb_row = expand_grayscale_to_rgb_parallel(row_slice);
                    resampler.push_row_u8(y_in, &rgb_row, None)?;
                }
                png::ColorType::GrayscaleAlpha => {
                    let rgba_row = expand_grayscale_alpha_to_rgba_parallel(row_slice);
                    resampler.push_row_u8(y_in, &rgba_row, None)?;
                }
                _ => {}
            }
            y_in += 1;
        }
        resampler.finish()?
    };

    if has_alpha {
        let rgba = image::RgbaImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError(
                    "Buffer RGBA hasil resampling tidak sesuai".to_string(),
                )
            })?;
        Ok((image::DynamicImage::ImageRgba8(rgba), true))
    } else {
        let rgb = image::RgbImage::from_raw(resampled.width, resampled.height, resampled.data)
            .ok_or_else(|| {
                OrthoImportError::InternalError(
                    "Buffer RGB hasil resampling tidak sesuai".to_string(),
                )
            })?;
        Ok((image::DynamicImage::ImageRgb8(rgb), false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_decode_png_indexed_palette_normalized() {
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 4, 4);
            encoder.set_color(png::ColorType::Indexed);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_palette(&[
                255, 0, 0, // 0: Merah
                0, 255, 0, // 1: Hijau
                0, 0, 255, // 2: Biru
                255, 255, 0, // 3: Kuning
            ]);
            let mut writer = encoder.write_header().expect("Gagal menulis header PNG");
            let data = [
                0, 1, 2, 3, // row 0
                3, 2, 1, 0, // row 1
                1, 0, 3, 2, // row 2
                2, 3, 0, 1, // row 3
            ];
            writer
                .write_image_data(&data)
                .expect("Gagal menulis piksel PNG");
        }

        let temp_dir =
            std::env::temp_dir().join(format!("test_png_indexed_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let test_file = temp_dir.join("test_indexed.png");
        {
            let mut f = File::create(&test_file).expect("Gagal membuat test file");
            f.write_all(&png_bytes).expect("Gagal menulis bytes PNG");
        }

        let res = decode_and_scale_png(&test_file, 4);
        assert!(
            res.is_ok(),
            "PNG Indexed harus berhasil didecode dengan normalisasi: {:?}",
            res.err()
        );
        let (dynamic_img, has_alpha) = res.unwrap();
        assert!(!has_alpha);
        assert_eq!(dynamic_img.width(), 4);
        assert_eq!(dynamic_img.height(), 4);

        let _ = std::fs::remove_file(test_file);
        let _ = std::fs::remove_dir(temp_dir);
    }

    #[test]
    fn test_decode_png_16bit_grayscale_normalized() {
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 4, 4);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Sixteen);
            let mut writer = encoder.write_header().expect("Gagal menulis header PNG");
            let data = vec![128u8; 32];
            writer
                .write_image_data(&data)
                .expect("Gagal menulis piksel 16-bit");
        }

        let temp_dir = std::env::temp_dir().join(format!("test_png_16bit_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&temp_dir);
        let test_file = temp_dir.join("test_16bit.png");
        {
            let mut f = File::create(&test_file).expect("Gagal membuat test file");
            f.write_all(&png_bytes).expect("Gagal menulis bytes PNG");
        }

        let res = decode_and_scale_png(&test_file, 4);
        assert!(
            res.is_ok(),
            "PNG 16-bit harus berhasil didecode dengan normalisasi: {:?}",
            res.err()
        );
        let (dynamic_img, has_alpha) = res.unwrap();
        assert!(!has_alpha);
        assert_eq!(dynamic_img.width(), 4);
        assert_eq!(dynamic_img.height(), 4);

        let _ = std::fs::remove_file(test_file);
        let _ = std::fs::remove_dir(temp_dir);
    }
}
