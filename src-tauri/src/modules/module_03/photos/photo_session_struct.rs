//! Definisi struct DTO ringkasan sesi foto penerbangan untuk Session Selector Modul 03.

use serde::{Deserialize, Serialize};

/// Ringkasan satu sesi penerbangan aktif beserta jumlah foto ber-GPS siap analisis.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionPhotoSummary {
    pub session_id: String,
    pub project_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date_end: Option<String>,
    pub created_at: String,
    /// Jumlah foto di sesi ini yang memiliki koordinat GPS valid serta `analysis_ready != 0`.
    pub geotagged_photo_count: usize,
    /// Total seluruh foto pada sesi ini (termasuk yang tidak ber-GPS / belum analysis-ready).
    pub total_photo_count: usize,
}

/// Respons terpusat untuk Session Selector & Panel Layers Modul 03.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectPhotoSessionsSummary {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// Daftar sesi berstatus `active`, terurut terbaru dulu (`created_at DESC, session_id DESC`).
    pub active_sessions: Vec<SessionPhotoSummary>,
    /// Jumlah sesi berstatus `archived` pada proyek ini (disembunyikan secara default).
    pub archived_session_count: usize,
    /// ID sesi aktif terbaru yang memiliki `geotagged_photo_count > 0` (`None` jika semua kosong).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_session_id: Option<String>,
}

impl ProjectPhotoSessionsSummary {
    /// Membangun ringkasan kosong saat tidak ada proyek aktif atau proyek belum memiliki sesi.
    pub fn empty(project_id: Option<String>) -> Self {
        Self {
            project_id,
            active_sessions: Vec::new(),
            archived_session_count: 0,
            default_session_id: None,
        }
    }
}
