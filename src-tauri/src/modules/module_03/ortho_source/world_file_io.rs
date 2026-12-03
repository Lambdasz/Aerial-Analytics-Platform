//! Berkas ini berisi operasi I/O disk untuk pencarian dan pembacaan ESRI World File (.jgw, .pgw, .wld, .tfw) dan file proyeksi (.prj).
//!
//! Daftar Fungsi:
//! - `find_candidate_world_file`: Mencari kandidat berkas world file di samping berkas citra utama.
//! - `find_candidate_prj_file`: Mencari berkas pendamping .prj untuk deteksi CRS/EPSG.
//! - `read_world_file_envelope`: Membaca world file serta .prj dari disk lalu mendelegasikan perhitungan ke logika murni.

use std::fs;
use std::path::{Path, PathBuf};

use super::world_file_parser_logic::compute_world_file_envelope;
pub use super::world_file_struct::{WorldFileParameters, WorldFileResult};
use crate::modules::module_03::error::OrthoImportError;

/// Mencari kandidat world file yang bersesuaian dengan citra sumber.
/// Contoh: `DJI_0042.jpg` -> `DJI_0042.jgw`, `DJI_0042.wld`, `DJI_0042.jpgw`
pub fn find_candidate_world_file(image_path: &Path) -> Option<PathBuf> {
    let parent = image_path.parent()?;
    let stem = image_path.file_stem()?.to_str()?;
    let ext = image_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let specific_ext = match ext.as_str() {
        "jpg" | "jpeg" => ["jgw", "wld", "jpgw", "jpegw"].as_slice(),
        "png" => ["pgw", "wld", "pngw"].as_slice(),
        "tif" | "tiff" => ["tfw", "wld", "tiffw"].as_slice(),
        _ => ["wld"].as_slice(),
    };

    for candidate_ext in specific_ext {
        let candidate = parent.join(format!("{}.{}", stem, candidate_ext));
        if candidate.is_file() {
            return Some(candidate);
        }
        // Coba versi huruf besar
        let candidate_upper = parent.join(format!("{}.{}", stem, candidate_ext.to_uppercase()));
        if candidate_upper.is_file() {
            return Some(candidate_upper);
        }
    }

    None
}

/// Mencari file pendamping .prj untuk citra sumber.
pub fn find_candidate_prj_file(image_path: &Path) -> Option<PathBuf> {
    let parent = image_path.parent()?;
    let stem = image_path.file_stem()?.to_str()?;

    let prj_lower = parent.join(format!("{}.prj", stem));
    if prj_lower.is_file() {
        return Some(prj_lower);
    }
    let prj_upper = parent.join(format!("{}.PRJ", stem));
    if prj_upper.is_file() {
        return Some(prj_upper);
    }

    None
}

/// Membaca berkas world file dan berkas pendamping `.prj` dari disk lalu menghitung
/// batas koordinat WGS84 melalui `compute_world_file_envelope`.
pub fn read_world_file_envelope(
    world_file_path: &Path,
    prj_file_path: Option<&Path>,
    width_px: u32,
    height_px: u32,
) -> Result<WorldFileResult, OrthoImportError> {
    if width_px == 0 || height_px == 0 {
        return Err(OrthoImportError::MelebihiBatas {
            width: width_px,
            height: height_px,
            max_dimension: 16384,
            message: "Dimensi citra tidak valid (0 piksel)".to_string(),
        });
    }

    let content = fs::read_to_string(world_file_path).map_err(|e| {
        OrthoImportError::FileKorup(format!("Gagal membaca berkas world file: {}", e))
    })?;

    let prj_text = prj_file_path
        .filter(|p| p.is_file())
        .and_then(|p| fs::read_to_string(p).ok());

    compute_world_file_envelope(
        &content,
        prj_text.as_deref(),
        width_px,
        height_px,
        world_file_path.to_path_buf(),
        prj_file_path.map(|p| p.to_path_buf()),
    )
}
