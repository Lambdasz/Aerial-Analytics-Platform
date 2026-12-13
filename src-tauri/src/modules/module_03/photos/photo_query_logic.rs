//! Pure logic (zero I/O) untuk resolusi query foto drone, penyaringan status sesi,
//! agregasi jumlah foto per sesi, dan pengurutan deterministik Modul 03.

use std::collections::{HashMap, HashSet};

use super::drone_photo_struct::PhotoMetadata;
use super::photo_session_struct::{ProjectPhotoSessionsSummary, SessionPhotoSummary};

/// Scope sesi yang diminta oleh query `get_photos`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhotoSessionScope {
    /// Memuat foto untuk satu sesi spesifik.
    Single(String),
    /// Memuat foto untuk daftar sesi eksplisit (deduplikasi, tidak kosong).
    Multiple(Vec<String>),
    /// Memuat sesi aktif terbaru yang memiliki minimal satu foto geotagged siap analisis.
    LatestActivePopulated,
    /// Memuat foto dari seluruh sesi aktif dalam proyek (atau seluruh proyek bila tanpa `project_id`).
    AllActive,
}

/// Spesifikasi query foto tervalidasi dan ternormalisasi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhotoQuerySpec {
    pub project_id: Option<String>,
    pub scope: PhotoSessionScope,
    pub include_archived: bool,
}

/// Masukan mentah satu baris sesi dari database untuk diagregasi secara murni.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSessionRecord {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub status: String,
    pub date_start: Option<String>,
    pub date_end: Option<String>,
    pub created_at: String,
}

/// Masukan mentah satu baris gambar dari database untuk perhitungan count per sesi secara murni.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawImageCountRecord {
    pub session_id: String,
    pub has_gps: bool,
    pub analysis_ready: bool,
}

/// Pure: memangkas spasi dan mengubah string kosong menjadi `None`.
pub fn normalize_optional_id(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

/// Pure: membangun `PhotoQuerySpec` secara deterministik dari argumen IPC mentah.
///
/// Prioritas scope:
/// 1. `session_id` eksplisit → `Single`
/// 2. `session_ids` tidak kosong → `Multiple` (deduplikasi urutan stabil)
/// 3. `latest_populated_session_only == true` → `LatestActivePopulated`
/// 4. Selain itu → `AllActive`
pub fn build_photo_query_spec(
    project_id: Option<&str>,
    session_id: Option<&str>,
    session_ids: Option<&[String]>,
    latest_populated_session_only: bool,
    include_archived: bool,
) -> PhotoQuerySpec {
    let normalized_project = normalize_optional_id(project_id);
    let normalized_session = normalize_optional_id(session_id);

    let scope = if let Some(sid) = normalized_session {
        PhotoSessionScope::Single(sid)
    } else if let Some(ids) = session_ids {
        // Alasan teknis `let mut seen`: `HashSet::insert(&mut self)` untuk deduplikasi O(n) sambil menjaga urutan asli.
        let mut seen = HashSet::new();
        let deduped: Vec<String> = ids
            .iter()
            .filter_map(|raw| normalize_optional_id(Some(raw.as_str())))
            .filter(|id| seen.insert(id.clone()))
            .collect();

        if !deduped.is_empty() {
            PhotoSessionScope::Multiple(deduped)
        } else if latest_populated_session_only {
            PhotoSessionScope::LatestActivePopulated
        } else {
            PhotoSessionScope::AllActive
        }
    } else if latest_populated_session_only {
        PhotoSessionScope::LatestActivePopulated
    } else {
        PhotoSessionScope::AllActive
    };

    PhotoQuerySpec {
        project_id: normalized_project,
        scope,
        include_archived,
    }
}

/// Pure: memilih ID sesi aktif pertama (terbaru) yang memiliki minimal satu foto geotagged.
pub fn select_default_session_id(active_sessions: &[SessionPhotoSummary]) -> Option<String> {
    active_sessions
        .iter()
        .find(|session| session.geotagged_photo_count > 0)
        .map(|session| session.session_id.clone())
}

/// Pure: menyusun `ProjectPhotoSessionsSummary` dari baris sesi dan baris gambar mentah.
///
/// - Memisahkan sesi berstatus `active` dari `archived` (case-insensitive).
/// - Menghitung `total_photo_count` dan `geotagged_photo_count` per sesi.
/// - Mengurutkan `active_sessions` secara deterministik (`created_at DESC, session_id DESC`).
/// - Memilih `default_session_id` lewat [`select_default_session_id`].
pub fn summarize_project_sessions(
    project_id: Option<String>,
    raw_sessions: Vec<RawSessionRecord>,
    raw_images: &[RawImageCountRecord],
) -> ProjectPhotoSessionsSummary {
    let counts: HashMap<&str, (usize, usize)> = raw_images.iter().fold(
        HashMap::new(),
        // Alasan teknis `mut acc`: pola standar Rust `Iterator::fold` untuk memperbarui peta hitungan zero-copy.
        |mut acc, img| {
            let entry = acc.entry(img.session_id.as_str()).or_insert((0, 0));
            entry.0 += 1;
            if img.has_gps && img.analysis_ready {
                entry.1 += 1;
            }
            acc
        },
    );

    // Alasan teknis `mut active_sessions`: diperlukan untuk `.sort_by(...)` deterministik setelah fold selesai.
    let (mut active_sessions, archived_session_count) = raw_sessions.into_iter().fold(
        (Vec::new(), 0usize),
        // Alasan teknis `mut active`: pola standar Rust `Iterator::fold` untuk mendorong item ke vektor akumulator.
        |(mut active, archived), row| {
            if row.status.eq_ignore_ascii_case("archived") {
                return (active, archived + 1);
            }
            if !row.status.eq_ignore_ascii_case("active") {
                return (active, archived);
            }

            let (total_photo_count, geotagged_photo_count) =
                counts.get(row.id.as_str()).copied().unwrap_or((0, 0));

            active.push(SessionPhotoSummary {
                session_id: row.id,
                project_id: row.project_id,
                name: row.name,
                date_start: row.date_start,
                date_end: row.date_end,
                created_at: row.created_at,
                geotagged_photo_count,
                total_photo_count,
            });
            (active, archived)
        },
    );

    active_sessions.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.session_id.cmp(&a.session_id))
    });

    let default_session_id = select_default_session_id(&active_sessions);

    ProjectPhotoSessionsSummary {
        project_id,
        active_sessions,
        archived_session_count,
        default_session_id,
    }
}

/// Pure: mengurutkan daftar foto secara deterministik (`created_at DESC`, tie-breaker `id DESC`).
pub fn sort_photos_deterministic(mut photos: Vec<PhotoMetadata>) -> Vec<PhotoMetadata> {
    photos.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    photos
}
