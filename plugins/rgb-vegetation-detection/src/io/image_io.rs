//! Membaca citra sumber dan menyimpan artefak PNG.

use std::path::Path;

use rayon::prelude::*;

use crate::domain::models::{AnalysisError, Result, RgbArray};

/// Membaca file gambar, konversi jadi array RGB.
pub fn load_image(image_path: &str) -> Result<RgbArray> {
    if !Path::new(image_path).is_file() {
        return Err(AnalysisError::FileNotFound(format!(
            "Image file not found: {image_path}"
        )));
    }
    let bytes = std::fs::read(image_path).map_err(|e| AnalysisError::Io(e.to_string()))?;
    crate::contract_check::check_image_integrity(&bytes).map_err(AnalysisError::Value)?;
    let rgb = image::load_from_memory(&bytes)
        .map_err(|err| match err {
            image::ImageError::Unsupported(_) | image::ImageError::Decoding(_) => {
                AnalysisError::UnsupportedFormat(format!("Unsupported image format: {image_path}"))
            }
            other => AnalysisError::Io(other.to_string()),
        })?
        .to_rgb8();

    Ok(RgbArray {
        width: rgb.width() as usize,
        height: rgb.height() as usize,
        pixels: rgb
            .as_raw()
            .par_chunks_exact(3)
            .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])
            .collect(),
    })
}

/// Simpan mask sebagai PNG (nilai piksel 0/255). Dengan AOI, piksel di luarnya
/// transparan.
pub fn generate_mask_artifact(
    mask: &[u8],
    width: usize,
    height: usize,
    keep: Option<&[bool]>,
    output_path: &str,
) -> Result<String> {
    let visual: Vec<u8> = mask.par_iter().map(|&m| m * 255).collect();
    match keep {
        Some(keep) => {
            let gray_rgb = visual.par_iter().flat_map_iter(|&v| [v; 3]).collect();
            save_rgb_artifact(gray_rgb, width, height, Some(keep), output_path)
        }
        None => save_png(
            image::GrayImage::from_raw(width as u32, height as u32, visual),
            output_path,
        ),
    }
}

/// Simpan bytes RGB sebagai PNG: RGB biasa, atau RGBA dengan piksel di luar AOI
/// kosong dan transparan.
pub fn save_rgb_artifact(
    bytes: Vec<u8>,
    width: usize,
    height: usize,
    keep: Option<&[bool]>,
    output_path: &str,
) -> Result<String> {
    let (width, height) = (width as u32, height as u32);
    match keep {
        Some(keep) => {
            let rgba = bytes
                .par_chunks_exact(3)
                .zip(keep.par_iter())
                .flat_map_iter(|(p, &inside)| {
                    if inside {
                        [p[0], p[1], p[2], 255]
                    } else {
                        [0; 4]
                    }
                })
                .collect();
            save_png(image::RgbaImage::from_raw(width, height, rgba), output_path)
        }
        None => save_png(image::RgbImage::from_raw(width, height, bytes), output_path),
    }
}

fn save_png<P>(image: Option<image::ImageBuffer<P, Vec<u8>>>, output_path: &str) -> Result<String>
where
    P: image::PixelWithColorType<Subpixel = u8>,
{
    image
        .ok_or_else(|| AnalysisError::Value("Buffer size does not match image size".into()))?
        .save(output_path)
        .map_err(|e| AnalysisError::Io(e.to_string()))?;
    Ok(output_path.to_string())
}
