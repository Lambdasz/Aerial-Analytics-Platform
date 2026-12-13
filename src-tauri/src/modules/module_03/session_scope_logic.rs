//! Logika fungsional murni (zero I/O, zero `for`, zero `let mut`) untuk isolasi
//! `project_id` dan `session_id` pada entitas AOI dan Anotasi Spasial Modul 03.
//!
//! Seluruh fungsi di sini deterministik dan tidak menyentuh SQLite maupun filesystem:
//! - [`normalize_scope_query`]: menormalkan argumen query IPC mentah.
//! - [`resolve_persisted_scope`]: menjaga kepemilikan `(project_id, session_id)` saat edit.
//! - [`should_include_scoped_entity`]: menentukan kelayakan satu baris entitas terhadap scope aktif.
//! - [`filter_scoped_entities`]: menyaring koleksi entitas secara lazy menggunakan iterator combinator.

use std::collections::HashSet;

use crate::modules::module_03::photos::photo_query_logic::normalize_optional_id;

/// Parameter query tervalidasi untuk memuat AOI atau Anotasi secara ter-scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EntityScopeQuery {
    /// ID proyek aktif. Bila `Some`, hanya baris milik proyek ini yang lolos (isolasi ketat).
    pub project_id: Option<String>,
    /// ID sesi terbang spesifik. Bila `Some`, hanya baris milik sesi ini yang lolos.
    pub session_id: Option<String>,
    /// Bila `true` (mode `None` pada pemilih sesi), hanya baris project-level (`session_id = None`) yang lolos.
    pub project_level_only: bool,
    /// Bila `false` (default), baris yang terikat ke sesi berstatus `archived` otomatis disembunyikan.
    pub include_archived: bool,
}

/// Menormalkan argumen query scope dari Tauri IPC (memangkas whitespace & mengubah string kosong menjadi `None`).
pub fn normalize_scope_query(
    project_id: Option<&str>,
    session_id: Option<&str>,
    project_level_only: bool,
    include_archived: bool,
) -> EntityScopeQuery {
    EntityScopeQuery {
        project_id: normalize_optional_id(project_id),
        session_id: normalize_optional_id(session_id),
        project_level_only,
        include_archived,
    }
}

/// Menentukan `(project_id, session_id)` efektif saat menyimpan atau memperbarui entitas.
///
/// Nilai `incoming` yang valid (non-kosong) selalu menang; bila `incoming` kosong/`None`
/// (misalnya saat user mengubah teks/nama/geometri), kepemilikan `existing` tetap dipertahankan.
pub fn resolve_persisted_scope(
    incoming_project_id: Option<&str>,
    incoming_session_id: Option<&str>,
    existing_project_id: Option<&str>,
    existing_session_id: Option<&str>,
) -> (Option<String>, Option<String>) {
    let project_id = normalize_optional_id(incoming_project_id)
        .or_else(|| normalize_optional_id(existing_project_id));
    let session_id = normalize_optional_id(incoming_session_id)
        .or_else(|| normalize_optional_id(existing_session_id));
    (project_id, session_id)
}

/// Menentukan apakah satu entitas (AOI atau Anotasi) boleh dikembalikan untuk `query` aktif.
///
/// Aturan bisnis:
/// 1. **Isolasi proyek ketat:** bila `query.project_id` adalah `Some(active)`, entitas wajib
///    memiliki `entity_project_id == Some(active)`. Data proyek lain maupun data legacy `None`
///    tidak bocor ke proyek baru.
/// 2. **Sesi arsip (`archived`):** bila `!query.include_archived` dan `entity_session_id`
///    terdaftar pada `archived_session_ids`, entitas disembunyikan.
/// 3. **Filter mode sesi:**
///    - `query.project_level_only == true` → hanya `entity_session_id.is_none()`.
///    - `query.session_id == Some(target)` → hanya `entity_session_id == Some(target)`.
///    - selain itu (All Active) → meloloskan seluruh sesi aktif + project-level (`None`).
fn should_include_scoped_entity(
    entity_project_id: Option<&str>,
    entity_session_id: Option<&str>,
    query: &EntityScopeQuery,
    archived_session_ids: &HashSet<String>,
) -> bool {
    let entity_pid = normalize_optional_id(entity_project_id);
    let entity_sid = normalize_optional_id(entity_session_id);

    if let Some(active_pid) = query.project_id.as_deref() {
        if entity_pid.as_deref() != Some(active_pid) {
            return false;
        }
    }

    if !query.include_archived {
        if let Some(sid) = entity_sid.as_deref() {
            if archived_session_ids.contains(sid) {
                return false;
            }
        }
    }

    if query.project_level_only {
        return entity_sid.is_none();
    }

    if let Some(target_sid) = query.session_id.as_deref() {
        return entity_sid.as_deref() == Some(target_sid);
    }

    true
}

/// Menyaring koleksi entitas secara lazy menggunakan iterator combinator berdasarkan `query`
/// dan daftar `archived_session_ids`.
pub fn filter_scoped_entities<T, F>(
    items: Vec<T>,
    query: &EntityScopeQuery,
    archived_session_ids: &HashSet<String>,
    extract_scope: F,
) -> Vec<T>
where
    F: Fn(&T) -> (Option<&str>, Option<&str>),
{
    items
        .into_iter()
        .filter(|item| {
            let (pid, sid) = extract_scope(item);
            should_include_scoped_entity(pid, sid, query, archived_session_ids)
        })
        .collect()
}
