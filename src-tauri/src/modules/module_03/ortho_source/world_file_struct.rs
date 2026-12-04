//! Berkas ini berisi definisi struct parameter dan hasil parsing ESRI World File & `.prj`.

use std::path::PathBuf;

/// Struktur parameter affine 6-baris dari World File standard ESRI.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldFileParameters {
    /// Garis 1 (A): Ukuran piksel pada sumbu X (mis. Easting atau Longitude per piksel)
    pub a: f64,
    /// Garis 2 (D): Komponen rotasi sumbu Y
    pub d: f64,
    /// Garis 3 (B): Komponen rotasi sumbu X
    pub b: f64,
    /// Garis 4 (E): Ukuran piksel pada sumbu Y (biasanya bernilai negatif)
    pub e: f64,
    /// Garis 5 (C): Koordinat X pusat piksel kiri-atas
    pub c: f64,
    /// Garis 6 (F): Koordinat Y pusat piksel kiri-atas
    pub f: f64,
}

/// Hasil pembacaan World File lengkap dengan batas WGS84 dan deteksi CRS.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldFileResult {
    /// Bounding box WGS84: [[south, west], [north, east]]
    pub bounds: [[f64; 2]; 2],
    /// Kode EPSG terdeteksi (mis. 4326, 32750, 3857)
    pub detected_crs: u32,
    /// Nama file pendamping yang ditemukan (.jgw/.wld dan opsional .prj)
    pub world_file_path: PathBuf,
    pub prj_file_path: Option<PathBuf>,
}
