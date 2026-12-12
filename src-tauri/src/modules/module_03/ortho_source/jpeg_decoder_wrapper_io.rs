//! Berkas ini berisi wrapper terisolasi untuk crate `jpeg-decoder` guna mendukung dekuantisasi DCT-domain scaling (`scale(w, h)`).
//!
//! Daftar Struktur & Fungsi:
//! - `JpegIdctDecoded`: Struktur penyimpan dimensi dan buffer piksel hasil decode IDCT.
//! - `decode_jpeg_with_idct_scale`: Mendecode berkas JPEG langsung ke skala 1/2, 1/4, atau 1/8 untuk menghemat memori (dengan penanganan khusus Progressive JPEG).

use std::fs::File;
use std::io::BufReader;
use std::path::Path;

pub use super::jpeg_decoder_struct::JpegIdctDecoded;
use crate::modules::module_03::error::OrthoImportError;

/// Mendecode berkas JPEG dengan IDCT scaling faktor 1/2, 1/4, atau 1/8
/// berdasarkan rasio terhadap `max_target_dim`.
///
/// Catatan Penting:
/// Jika citra berformat Progressive JPEG (SOF2), `decoder.scale()` sengaja TIDAK dipanggil
/// karena `jpeg-decoder` menolak scaling pada progressive scan (`ProgressiveWithScale`).
/// Citra progressive akan didekode penuh, lalu dialirkan ke `StreamingResampler` untuk downscaling.
pub fn decode_jpeg_with_idct_scale(
    source_path: &Path,
    max_target_dim: u32,
) -> Result<JpegIdctDecoded, OrthoImportError> {
    let file = File::open(source_path)
        .map_err(|e| OrthoImportError::FileKorup(format!("Gagal membuka berkas JPEG: {}", e)))?;
    let buf_reader = BufReader::new(file);

    let mut decoder = jpeg_decoder::Decoder::new(buf_reader);
    decoder.read_info().map_err(|e| {
        OrthoImportError::FileKorup(format!("Gagal membaca info header JPEG: {}", e))
    })?;

    let info = decoder
        .info()
        .ok_or_else(|| OrthoImportError::FileKorup("Header JPEG tidak memuat info".to_string()))?;
    let (orig_w, orig_h) = (info.width as u32, info.height as u32);

    let is_progressive = info.coding_process == jpeg_decoder::CodingProcess::DctProgressive;

    // Untuk Progressive JPEG: jangan panggil decoder.scale() karena crate jpeg-decoder
    // secara eksplisit menolak scaling pada progressive scan (ProgressiveWithScale error).
    // Sebagai gantinya, biarkan didecode penuh, kemudian downscaling dilakukan oleh StreamingResampler.
    let (actual_w, actual_h) =
        if !is_progressive && orig_w.max(orig_h) > max_target_dim && max_target_dim > 0 {
            let longest = orig_w.max(orig_h);
            let scale = max_target_dim as f32 / longest as f32;
            let tw = ((orig_w as f32 * scale).round() as u16).max(1);
            let th = ((orig_h as f32 * scale).round() as u16).max(1);
            decoder.scale(tw, th).map_err(|e| {
                OrthoImportError::InternalError(format!("Gagal mengatur IDCT scale: {}", e))
            })?
        } else {
            (orig_w as u16, orig_h as u16)
        };

    let mut pixels = decoder
        .decode()
        .map_err(|e| OrthoImportError::FileKorup(format!("Gagal mendecode JPEG: {}", e)))?;

    // Normalisasi format piksel: jika Grayscale (L8), ekspansi ke RGB 8-bit (3 byte per piksel)
    if info.pixel_format == jpeg_decoder::PixelFormat::L8 {
        let mut rgb = Vec::with_capacity(pixels.len() * 3);
        for p in pixels {
            rgb.extend_from_slice(&[p, p, p]);
        }
        pixels = rgb;
    }

    Ok(JpegIdctDecoded {
        width: actual_w as u32,
        height: actual_h as u32,
        pixels,
    })
}
