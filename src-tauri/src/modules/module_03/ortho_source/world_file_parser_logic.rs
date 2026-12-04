//! Berkas ini berisi logika murni parsing affine 6-baris ESRI World File (.jgw, .pgw, .wld, .tfw) dan definisi .prj (zero I/O).
//!
//! Daftar Struktur & Fungsi:
//! - `WorldFileParameters`: Representasi struct dari 6 baris matriks transformasi affine World File.
//! - `WorldFileResult`: Hasil parsing lengkap berisi bounding box WGS84, kode EPSG terdeteksi, dan path berkas.
//! - `parse_world_file_content`: Mem-parse 6 baris string float matriks affine world file.
//! - `parse_prj_crs`: Mendeteksi EPSG CRS dari teks definisi WKT .prj.
//! - `compute_world_file_envelope`: Menghitung WGS84 envelope dari konten teks world file dan `.prj`.

use std::path::PathBuf;

pub use super::world_file_struct::{WorldFileParameters, WorldFileResult};
use crate::modules::module_03::error::OrthoImportError;
use crate::modules::module_03::geometry::geospatial_projection_logic::compute_wgs84_envelope_from_corners;

/// Mengurai isi teks world file 6 baris.
pub fn parse_world_file_content(content: &str) -> Result<WorldFileParameters, OrthoImportError> {
    let lines: Vec<&str> = content
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty())
        .collect();

    if lines.len() < 6 {
        return Err(OrthoImportError::FileKorup(format!(
            "World file tidak valid: membutuhkan 6 baris numerik, hanya ditemukan {}",
            lines.len()
        )));
    }

    let a = lines[0].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Gagal membaca baris 1 (A) world file: {}", e))
    })?;
    let d = lines[1].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Gagal membaca baris 2 (D) world file: {}", e))
    })?;
    let b = lines[2].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Gagal membaca baris 3 (B) world file: {}", e))
    })?;
    let e = lines[3].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Gagal membaca baris 4 (E) world file: {}", e))
    })?;
    let c = lines[4].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Gagal membaca baris 5 (C) world file: {}", e))
    })?;
    let f = lines[5].parse::<f64>().map_err(|e| {
        OrthoImportError::FileKorup(format!("Gagal membaca baris 6 (F) world file: {}", e))
    })?;

    Ok(WorldFileParameters { a, d, b, e, c, f })
}

/// Mengurai kode EPSG dari teks .prj (WKT CRS).
pub fn parse_prj_crs(prj_content: &str) -> Result<u32, OrthoImportError> {
    let upper = prj_content.to_uppercase();

    // Deteksi UTM 50S (Balikpapan / IKN)
    if upper.contains("32750")
        || upper.contains("UTM ZONE 50S")
        || upper.contains("UTM ZONE 50, SOUTHERN")
        || upper.contains("WGS_1984_UTM_ZONE_50S")
        || upper.contains("WGS 84 / UTM ZONE 50S")
    {
        return Ok(32750);
    }

    // Deteksi UTM 50N
    if upper.contains("32650")
        || upper.contains("UTM ZONE 50N")
        || upper.contains("WGS_1984_UTM_ZONE_50N")
    {
        return Ok(32650);
    }

    // Deteksi Web Mercator (EPSG:3857)
    if upper.contains("3857")
        || upper.contains("PSEUDO-MERCATOR")
        || upper.contains("POPULAR VISUALISATION CRS")
        || upper.contains("WGS 84 / PSEUDO-MERCATOR")
    {
        return Ok(3857);
    }

    // Deteksi Geografis WGS84 (EPSG:4326)
    if upper.contains("4326")
        || upper.contains("GCS_WGS_1984")
        || upper.contains("WGS_1984") && !upper.contains("UTM")
    {
        return Ok(4326);
    }

    // Pencarian tag AUTHORITY["EPSG","<code>"]
    if let Some(pos) = upper.rfind(r#"AUTHORITY["EPSG","#) {
        let remainder = &upper[pos + 18..];
        if let Some(end_quote) = remainder.find('"') {
            if let Ok(code) = remainder[..end_quote].trim().parse::<u32>() {
                return Ok(code);
            }
        }
    }

    Err(OrthoImportError::CrsTidakDidukung(format!(
        "Sistem koordinat pada file .prj belum didukung otomatis: {}",
        &prj_content[..prj_content.len().min(80)]
    )))
}

/// Menghitung batas koordinat WGS84 secara fungsional murni dari konten teks World File dan `.prj`.
///
/// # Syarat:
/// 1. Pergeseran setengah piksel: koordinat C dan F adalah pusat piksel kiri-atas,
///    sehingga tepi luar citra adalah (C - A/2, F - E/2).
/// 2. Tolak rotasi/skew: jika B != 0 atau D != 0, return `RotasiTidakDidukung`.
/// 3. Deteksi CRS: jika tanpa .prj dan koordinat tampak derajat desimal (antara -180..180 dan -90..90),
///    anggap EPSG:4326. Jika tidak, tolak dengan `CrsTidakDidukung`.
pub fn compute_world_file_envelope(
    world_content: &str,
    prj_content: Option<&str>,
    width_px: u32,
    height_px: u32,
    world_file_path: PathBuf,
    prj_file_path: Option<PathBuf>,
) -> Result<WorldFileResult, OrthoImportError> {
    if width_px == 0 || height_px == 0 {
        return Err(OrthoImportError::MelebihiBatas {
            width: width_px,
            height: height_px,
            max_dimension: 16384,
            message: "Dimensi citra tidak valid (0 piksel)".to_string(),
        });
    }

    let params = parse_world_file_content(world_content)?;

    // Periksa rotasi dan skew (toleransi 1e-5 untuk mengakomodasi roundoff error floating-point dari WebODM/Pix4D)
    if params.b.abs() > 1e-5 || params.d.abs() > 1e-5 {
        let angle_approx = params.b.abs().max(params.d.abs());
        return Err(OrthoImportError::RotasiTidakDidukung(angle_approx));
    }

    // Pergeseran setengah piksel (half-pixel shift) ke batas luar terluar citra
    let x_left = params.c - (params.a / 2.0);
    let y_top = params.f - (params.e / 2.0);

    let x_right = x_left + (width_px as f64 * params.a);
    let y_bottom = y_top + (height_px as f64 * params.e);

    let x_min = x_left.min(x_right);
    let x_max = x_left.max(x_right);
    let y_min = y_bottom.min(y_top);
    let y_max = y_bottom.max(y_top);

    // Tentukan CRS
    let detected_crs = match prj_content {
        Some(prj_text) if !prj_text.trim().is_empty() => parse_prj_crs(prj_text)?,
        _ => fallback_crs_detection(x_min, x_max, y_min, y_max)?,
    };

    let corners = vec![
        (x_min, y_max), // Top-left
        (x_max, y_max), // Top-right
        (x_max, y_min), // Bottom-right
        (x_min, y_min), // Bottom-left
    ];

    let wgs84_bounds = compute_wgs84_envelope_from_corners(&corners, detected_crs)?;

    Ok(WorldFileResult {
        bounds: wgs84_bounds,
        detected_crs,
        world_file_path,
        prj_file_path,
    })
}

/// Attempts fallback CRS detection by inspecting coordinate bounds magnitude (detects EPSG:4326 if in -180..180 / -90..90).
fn fallback_crs_detection(
    x_min: f64,
    x_max: f64,
    y_min: f64,
    y_max: f64,
) -> Result<u32, OrthoImportError> {
    // Jika koordinat tampak seperti derajat desimal geografis
    if x_min >= -180.0 && x_max <= 180.0 && y_min >= -90.0 && y_max <= 90.0 {
        Ok(4326)
    } else {
        Err(OrthoImportError::CrsTidakDidukung(
            "World file menggunakan koordinat terproyeksi tanpa berkas pendamping .prj. Silakan masukkan koordinat WGS84 secara manual."
                .to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_world_file_rotation_tolerance_accepts_small_roundoff() {
        let content = "0.00001\n0.0000005\n-0.0000003\n-0.00001\n106.8\n-6.2\n";
        let res =
            compute_world_file_envelope(content, None, 100, 100, PathBuf::from("test.jgw"), None);
        assert!(
            res.is_ok(),
            "Roundoff kecil (5e-7, -3e-7) harus ditoleransi: {:?}",
            res.err()
        );
    }

    #[test]
    fn test_world_file_rotation_tolerance_rejects_large_rotation() {
        let content = "0.00001\n0.05\n-0.05\n-0.00001\n106.8\n-6.2\n";
        let res =
            compute_world_file_envelope(content, None, 100, 100, PathBuf::from("test.jgw"), None);
        assert!(
            res.is_err(),
            "Rotasi besar (0.05) harus ditolak dengan RotasiTidakDidukung"
        );
        match res.unwrap_err() {
            OrthoImportError::RotasiTidakDidukung(_) => {}
            other => panic!(
                "Harus mengembalikan RotasiTidakDidukung, bukan: {:?}",
                other
            ),
        }
    }
}
