//! Berkas ini berisi definisi struct DTO (Data Transfer Object) untuk komunikasi IPC Area of Interest (AOI).
//!
//! Seluruh DTO disesuaikan dengan penyimpanan relasional SQLite (`aoi` table).

use serde::{Deserialize, Serialize};

use super::aoi_entity_struct::{AoiFeature, Polygon};

/// Parameter permintaan pembuatan fitur poligon AOI baru (di memori / validasi draft).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CreateAoiRequest {
    /// Pengidentifikasi unik AOI (misal: `aoi_1729000000`).
    pub aoi_id: String,
    /// ID proyek opsional pada tabel SQLite `project`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// ID sesi terbang opsional pada tabel SQLite `session`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Nama deskriptif area yang ditentukan oleh pengguna.
    pub name: String,
    /// Kategori atau klasifikasi AOI opsional (misal: `inspection`, `crop_damage`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aoi_type: Option<String>,
    /// Koordinat batas poligon GeoJSON dalam derajat desimal WGS84.
    pub polygon: Polygon,
    /// Stempel waktu pembuatan format ISO 8601 (RFC 3339).
    pub created_at: String,
}

/// Parameter permintaan pembuatan dan penyimpanan AOI baru secara atomik langsung ke database SQLite.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveNewAoiRequest {
    /// Pengidentifikasi unik AOI.
    pub aoi_id: String,
    /// ID proyek opsional pada tabel SQLite `project`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// ID sesi terbang opsional pada tabel SQLite `session`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Nama deskriptif area.
    pub name: String,
    /// Kategori atau tipe AOI opsional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aoi_type: Option<String>,
    /// Koordinat batas poligon GeoJSON dalam derajat desimal WGS84.
    pub polygon: Polygon,
    /// Stempel waktu pembuatan opsional (jika kosong, backend akan mengisi waktu saat ini).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

/// Parameter permintaan penyimpanan atau pembaruan entitas AOI pada database SQLite (`aoi` table).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SaveAoiRequest {
    /// Pengidentifikasi unik AOI pada tabel SQLite `aoi`.
    pub aoi_id: String,
    /// ID proyek opsional pada tabel SQLite `project`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// ID sesi terbang opsional pada tabel SQLite `session`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// Nama deskriptif area.
    pub name: String,
    /// Kategori atau tipe AOI opsional.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub aoi_type: Option<String>,
    /// Koordinat batas poligon WGS84.
    pub polygon: Polygon,
    /// Stempel waktu pembuatan format ISO 8601 (opsional, diisi waktu saat ini bila kosong).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
}

/// Tanggapan yang membungkus objek fitur AOI tunggal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AoiFeatureResponse {
    /// Data lengkap GeoJSON Feature AOI beserta properti kalkulasi luas dan keliling.
    pub aoi: AoiFeature,
}

/// Tanggapan daftar seluruh AOI yang tersimpan pada database SQLite.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GetSavedAoisResponse {
    /// Kumpulan fitur AOI yang berhasil dimuat dari SQLite.
    pub aois: Vec<AoiFeature>,
    /// Jumlah total AOI yang tersimpan.
    pub total: usize,
}

/// Parameter permintaan penghapusan entitas AOI dari SQLite berdasarkan ID.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAoiRequest {
    /// Pengidentifikasi unik AOI yang akan dihapus dari SQLite.
    pub aoi_id: String,
}

/// Tanggapan status hasil eksekusi penghapusan AOI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAoiResponse {
    /// Status apakah operasi penghapusan berhasil dijalankan (`true` jika berhasil).
    pub success: bool,
    /// ID AOI yang telah dihapus.
    pub aoi_id: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_save_aoi_request_deserializes_flat_camel_case_dto() {
        let json = r#"{
            "aoiId": "aoi_001",
            "projectId": "proj_1",
            "sessionId": "sess_1",
            "name": "Blok A",
            "aoiType": "Sawit",
            "polygon": [[[116.833, -1.270], [116.834, -1.270], [116.834, -1.271], [116.833, -1.270]]],
            "createdAt": "2026-11-29T00:00:00Z"
        }"#;
        let req: SaveAoiRequest = serde_json::from_str(json).expect("valid flat SaveAoiRequest");
        assert_eq!(req.aoi_id, "aoi_001");
        assert_eq!(req.project_id.as_deref(), Some("proj_1"));
        assert_eq!(req.session_id.as_deref(), Some("sess_1"));
        assert_eq!(req.name, "Blok A");
    }
}
