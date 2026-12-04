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

/// Simpan mask sebagai PNG (nilai piksel 0/255).
pub fn generate_mask_artifact(
    mask: &[u8],
    width: usize,
    height: usize,
    output_path: &str,
) -> Result<String> {
    let visual: Vec<u8> = mask.par_iter().map(|&m| m * 255).collect();
    image::GrayImage::from_raw(width as u32, height as u32, visual)
        .ok_or_else(|| AnalysisError::Value("Mask size does not match image size".into()))?
        .save(output_path)
        .map_err(|e| AnalysisError::Io(e.to_string()))?;
    Ok(output_path.to_string())
}

/// Simpan bytes RGB sebagai PNG.
pub fn save_rgb_artifact(
    bytes: Vec<u8>,
    width: usize,
    height: usize,
    output_path: &str,
) -> Result<String> {
    image::RgbImage::from_raw(width as u32, height as u32, bytes)
        .ok_or_else(|| AnalysisError::Value("Buffer size does not match image size".into()))?
        .save(output_path)
        .map_err(|e| AnalysisError::Io(e.to_string()))?;
    Ok(output_path.to_string())
}
