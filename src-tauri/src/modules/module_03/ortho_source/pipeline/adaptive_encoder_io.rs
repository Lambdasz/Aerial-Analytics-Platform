//! Berkas ini berisi logika kompresi adaptif dan penulisan berkas display (JPEG & PNG banded).
//!
//! Daftar Struktur & Fungsi:
//! - `AdaptiveEncodeResult`: Struktur penyimpan metadata hasil encoding display (path, ukuran, dimensi, format, warning).
//! - `CancellableWriter`: Wrapper I/O writer yang memeriksa `CancellationToken` pada setiap blok penulisan.
//! - `encode_display_adaptive`: Dispatcher kompresi display adaptif berdasarkan tipe format citra.
//! - `encode_display_jpeg_adaptive`: Loop adaptif multi-pass JPEG (penurunan kualitas lalu tangga resolusi).
//! - `encode_display_png_alpha_adaptive`: Loop adaptif multi-pass PNG dengan transparansi Alpha.
//! - `encode_single_jpeg_pass`: Eksekusi penulisan berkas JPEG satu putaran dengan rasio kualitas tertentu.
//! - `encode_single_png_pass`: Eksekusi penulisan berkas PNG satu putaran dengan dimensi target.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::ops::ControlFlow;
use std::path::Path;

pub use super::adaptive_encoder_struct::{
    AdaptiveEncodeResult, CancellableWriter, PngEncodeSettings,
};
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::ortho_source::constants::{
    DISPLAY_MAX_BYTES_JPEG, DISPLAY_MAX_BYTES_PNG_ALPHA, DISPLAY_MIN_DIMENSION_PX,
    DISPLAY_TARGET_DIMENSION_PX, PNG_DIMENSION_LADDER,
};
use crate::modules::module_03::ortho_source::job_manager::CancellationToken;
use crate::modules::module_03::ortho_source::pipeline::image_resampling_logic::{
    resample_dynamic_image_box_filter, resample_rgb_image_box_filter,
};

/// Batas ukuran berkas display dalam bytes (MiB, basis 1024): JPEG 5 MiB, PNG ber-alpha 10 MiB.
fn display_limit_bytes(has_alpha: bool) -> u64 {
    if has_alpha {
        DISPLAY_MAX_BYTES_PNG_ALPHA
    } else {
        DISPLAY_MAX_BYTES_JPEG
    }
}

/// Anak tangga awal: dimensi tangga terbesar yang tidak melebihi sisi terpanjang sumber;
/// jika sumber lebih kecil dari lantai, kembalikan lantai (1.024 px).
fn png_initial_dimension(max_orig_dim: u32) -> u32 {
    PNG_DIMENSION_LADDER
        .iter()
        .copied()
        .find(|&d| d <= max_orig_dim)
        .unwrap_or(DISPLAY_MIN_DIMENSION_PX)
}

/// Anak tangga berikutnya setelah encode berukuran `size` pada dimensi `cur_dim`.
/// Estimasi kuadratik (ukuran ~ dimensi^2) dengan margin 5%, melompat ke anak tangga terdekat
/// yang diperkirakan muat; minimal turun satu anak tangga; tidak pernah di bawah lantai 1.024 px.
fn png_next_dimension(cur_dim: u32, size: u64, limit_bytes: u64) -> u32 {
    if cur_dim <= DISPLAY_MIN_DIMENSION_PX {
        return DISPLAY_MIN_DIMENSION_PX;
    }
    let ratio = (limit_bytes as f64 * 0.95 / size.max(1) as f64).sqrt();
    let est_dim = (cur_dim as f64 * ratio) as u32;
    PNG_DIMENSION_LADDER
        .iter()
        .copied()
        .filter(|&d| d < cur_dim)
        .find(|&d| d <= est_dim)
        .unwrap_or_else(|| {
            PNG_DIMENSION_LADDER
                .iter()
                .copied()
                .find(|&d| d < cur_dim)
                .unwrap_or(DISPLAY_MIN_DIMENSION_PX)
        })
}

/// Jumlah baris per band saat menulis PNG; token pembatalan diperiksa di antara band.
const PNG_ENCODE_BAND_ROWS: usize = 64;

/// Encode RGBA8 ke PNG per band baris lewat `png::StreamWriter` sehingga pembatalan dapat
/// terjadi di antara band (bukan satu panggilan monolitik). Mengembalikan ukuran berkas (bytes).
fn encode_png_banded(
    image: &image::DynamicImage,
    path: &Path,
    settings: PngEncodeSettings,
    cancel_token: Option<&CancellationToken>,
) -> Result<u64, OrthoImportError> {
    let is_cancelled = || cancel_token.map(|t| t.is_cancelled()).unwrap_or(false);
    let owned;
    let rgba: &image::RgbaImage = match image.as_rgba8() {
        Some(r) => r,
        None => {
            owned = image.to_rgba8();
            &owned
        }
    };
    let (w, h) = rgba.dimensions();
    let file = File::create(path).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to create display.png file: {}", e))
    })?;
    let writer = CancellableWriter::new(BufWriter::new(file), cancel_token);
    // Alasan teknis `let mut encoder`: method konfigurasi `png::Encoder::set_*` membutuhkan `&mut self`.
    let mut encoder = png::Encoder::new(writer, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(settings.compression);
    encoder.set_filter(settings.filter);
    encoder.set_adaptive_filter(settings.adaptive);

    let map_err = |what: &str, e: String| -> OrthoImportError {
        if is_cancelled() {
            OrthoImportError::Dibatalkan
        } else {
            OrthoImportError::InternalError(format!("{}: {}", what, e))
        }
    };

    // Alasan teknis `let mut png_writer`: `png::Writer::stream_writer` membutuhkan `&mut self`.
    let mut png_writer = encoder
        .write_header()
        .map_err(|e| map_err("Failed to write PNG header", e.to_string()))?;
    {
        // Alasan teknis `let mut stream`: `std::io::Write::write_all` pada `png::StreamWriter` membutuhkan `&mut self`.
        let mut stream = png_writer
            .stream_writer()
            .map_err(|e| map_err("Failed to open PNG stream", e.to_string()))?;
        let row_bytes = w as usize * 4;
        rgba.as_raw()
            .chunks(row_bytes * PNG_ENCODE_BAND_ROWS)
            .try_for_each(|band| {
                if is_cancelled() {
                    return Err(OrthoImportError::Dibatalkan);
                }
                stream
                    .write_all(band)
                    .map_err(|e| map_err("Failed to write PNG band", e.to_string()))
            })?;
        stream
            .finish()
            .map_err(|e| map_err("Failed to finalize PNG stream", e.to_string()))?;
    }
    png_writer
        .finish()
        .map_err(|e| map_err("Failed to finalize PNG", e.to_string()))?;

    Ok(fs::metadata(path).map(|m| m.len()).unwrap_or(0))
}

/// Loop adaptif PNG ber-alpha: encode, lalu lompat kuadratik ke anak tangga berikutnya
/// sampai ukuran <= `limit_bytes` atau mencapai lantai 1.024 px. Selalu mengubah ukuran
/// dari kanvas asli di memori.
fn adaptive_encode_png(
    image: &image::DynamicImage,
    target_dir: &Path,
    cancel_token: Option<&CancellationToken>,
    limit_bytes: u64,
    settings: PngEncodeSettings,
) -> Result<AdaptiveEncodeResult, OrthoImportError> {
    let display_png = target_dir.join("display.png");
    let (orig_w, orig_h) = (image.width(), image.height());
    let max_orig_dim = orig_w.max(orig_h);
    let limit_mib = limit_bytes as f64 / (1024 * 1024) as f64;

    let step = std::iter::repeat(()).try_fold(
        png_initial_dimension(max_orig_dim),
        |cur_dim, ()| -> ControlFlow<Result<AdaptiveEncodeResult, OrthoImportError>, u32> {
            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                return ControlFlow::Break(Err(OrthoImportError::Dibatalkan));
            }

            let resized = if cur_dim >= max_orig_dim {
                image.clone()
            } else {
                match resample_dynamic_image_box_filter(image, cur_dim) {
                    Ok(img) => img,
                    Err(err) => return ControlFlow::Break(Err(err)),
                }
            };
            let (tw, th) = (resized.width(), resized.height());
            let size = match encode_png_banded(&resized, &display_png, settings, cancel_token) {
                Ok(sz) => sz,
                Err(err) => return ControlFlow::Break(Err(err)),
            };

            if size <= limit_bytes || cur_dim <= DISPLAY_MIN_DIMENSION_PX {
                let warnings: Vec<String> = [
                    (tw < orig_w || th < orig_h).then(|| {
                        format!(
                            "PNG preview resolution was adjusted to {}x{} to fit within the {} MiB limit",
                            tw, th, limit_mib
                        )
                    }),
                    (tw.max(th) < 2048).then(|| {
                        format!(
                            "Warning: Final PNG preview resolution ({}x{}) is below 2,048 pixels",
                            tw, th
                        )
                    }),
                ]
                .into_iter()
                .flatten()
                .collect();

                return ControlFlow::Break(Ok(AdaptiveEncodeResult {
                    display_size_bytes: size,
                    final_dimensions: [tw, th],
                    format: "png".to_string(),
                    warnings,
                }));
            }

            ControlFlow::Continue(png_next_dimension(cur_dim, size, limit_bytes))
        },
    );

    match step {
        ControlFlow::Break(result) => result,
        ControlFlow::Continue(_) => unreachable!("PNG adaptive ladder terminates at floor"),
    }
}

/// Menulis satu percobaan berkas JPEG ke disk dengan pengawasan pembatalan.
fn encode_jpeg_attempt(
    resized: &image::RgbImage,
    display_jpg: &Path,
    quality: u8,
    cancel_token: Option<&CancellationToken>,
) -> Result<u64, OrthoImportError> {
    if cancel_token.is_some_and(CancellationToken::is_cancelled) {
        return Err(OrthoImportError::Dibatalkan);
    }

    let file = File::create(display_jpg).map_err(|e| {
        OrthoImportError::InternalError(format!("Failed to create display.jpg file: {}", e))
    })?;
    let buf_writer = BufWriter::new(file);
    // Alasan teknis `let mut writer`: trait `std::io::Write` dan `JpegEncoder` memerlukan referensi mutable.
    let mut writer = CancellableWriter::new(buf_writer, cancel_token);

    // Alasan teknis `let mut encoder`: `JpegEncoder::encode_image` memerlukan `&mut self`.
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, quality);
    encoder.encode_image(resized).map_err(|e| {
        if cancel_token.is_some_and(CancellationToken::is_cancelled) {
            return OrthoImportError::Dibatalkan;
        }
        OrthoImportError::InternalError(format!("Failed to encode JPEG: {}", e))
    })?;
    writer.flush().map_err(|e| {
        if cancel_token.is_some_and(CancellationToken::is_cancelled) {
            return OrthoImportError::Dibatalkan;
        }
        OrthoImportError::InternalError(format!("Failed to flush JPEG writer: {}", e))
    })?;

    Ok(fs::metadata(display_jpg).map(|m| m.len()).unwrap_or(0))
}

/// Membangun hasil akhir adaptif JPEG beserta daftar peringatan resolusi secara murni.
fn build_jpeg_result(
    size: u64,
    tw: u32,
    th: u32,
    orig_w: u32,
    orig_h: u32,
    quality: u8,
) -> AdaptiveEncodeResult {
    let warnings: Vec<String> = [
        (tw < orig_w || th < orig_h).then(|| {
            format!(
                "Display resolution was adapted to {}x{} (quality {})",
                tw, th, quality
            )
        }),
        (tw.max(th) < 2048).then(|| {
            format!(
                "Warning: Final JPEG preview resolution ({}x{}) is below 2,048 pixels",
                tw, th
            )
        }),
    ]
    .into_iter()
    .flatten()
    .collect();

    AdaptiveEncodeResult {
        display_size_bytes: size,
        final_dimensions: [tw, th],
        format: "jpg".to_string(),
        warnings,
    }
}

/// Menghasilkan berkas display adaptif (display.jpg atau display.png) dengan kontrol ketat:
/// - JPEG: batas maksimal 5 MiB (`DISPLAY_MAX_BYTES_JPEG`).
/// - PNG (citra dengan transparansi alpha): batas maksimal 10 MiB (`DISPLAY_MAX_BYTES_PNG_ALPHA`).
///   Alasan: PNG lossless pada foto udara berentropi tinggi tidak dapat mencapai 2.048 px dalam 5 MiB,
///   sedangkan JPEG bisa.
/// - Tangga dimensi (sisi terpanjang): 4096, 3584, 3072, 2560, 2304, 2048, 1792, 1536, 1280, 1024.
/// - Estimasi kuadratik: lihat [`png_next_dimension`].
/// - Downscale selalu dilakukan langsung dari kanvas asli di memori (`image`).
pub fn adaptive_encode_display(
    image: &image::DynamicImage,
    target_dir: &Path,
    has_alpha: bool,
    cancel_token: Option<&CancellationToken>,
) -> Result<AdaptiveEncodeResult, OrthoImportError> {
    if has_alpha {
        adaptive_encode_png(
            image,
            target_dir,
            cancel_token,
            display_limit_bytes(true),
            PngEncodeSettings::default(),
        )
    } else {
        // Enkode JPEG: Kualitas dulu, baru dimensi (lazy short-circuit melalui ControlFlow::Break)
        let display_jpg = target_dir.join("display.jpg");
        let rgb_img = image.to_rgb8();
        let (orig_w, orig_h) = (rgb_img.width(), rgb_img.height());

        let quality_candidates = [85u8, 80u8, 75u8, 70u8];
        let dimension_candidates = [
            DISPLAY_TARGET_DIMENSION_PX.min(orig_w.max(orig_h)),
            3072,
            2048,
            1536,
            1024,
        ];

        let search = dimension_candidates.into_iter().try_for_each(|dim| {
            if cancel_token.is_some_and(CancellationToken::is_cancelled) {
                return ControlFlow::Break(Err(OrthoImportError::Dibatalkan));
            }

            let resized = if dim >= orig_w.max(orig_h) {
                rgb_img.clone()
            } else {
                match resample_rgb_image_box_filter(&rgb_img, dim) {
                    Ok(img) => img,
                    Err(err) => return ControlFlow::Break(Err(err)),
                }
            };
            let (tw, th) = (resized.width(), resized.height());

            quality_candidates.into_iter().try_for_each(|quality| {
                match encode_jpeg_attempt(&resized, &display_jpg, quality, cancel_token) {
                    Err(err) => ControlFlow::Break(Err(err)),
                    Ok(size) if size <= DISPLAY_MAX_BYTES_JPEG => ControlFlow::Break(Ok(
                        build_jpeg_result(size, tw, th, orig_w, orig_h, quality),
                    )),
                    Ok(_) => ControlFlow::Continue(()),
                }
            })
        });

        match search {
            ControlFlow::Break(result) => result,
            ControlFlow::Continue(()) => {
                let size = fs::metadata(&display_jpg).map(|m| m.len()).unwrap_or(0);
                Ok(AdaptiveEncodeResult {
                    display_size_bytes: size,
                    final_dimensions: [orig_w, orig_h],
                    format: "jpg".to_string(),
                    warnings: Vec::new(),
                })
            }
        }
    }
}
