//! Layanan persistensi SQLite berbasis Diesel ORM untuk entitas foto drone
//! yang tersambung ke sumber foto Modul 1 (`image`) dan tabel mandiri `photo`.

use std::collections::HashSet;

use diesel::prelude::*;
use diesel::sqlite::SqliteConnection;

use super::drone_photo_orm_struct::{Module1ImageRow, PhotoRow};
use super::drone_photo_struct::PhotoMetadata;
use crate::modules::module_03::error::MapControllerError;
use crate::modules::module_03::orm_schema::{image, photo, session};

/// Menemukan ID sesi terbaru yang memiliki minimal satu citra geotagged siap analisis di Modul 1.
fn resolve_latest_populated_session(
    conn: &mut SqliteConnection,
    project_id: Option<&str>,
) -> Option<String> {
    let mut query = session::table
        .inner_join(image::table)
        .filter(image::location_lat.is_not_null())
        .filter(image::location_lon.is_not_null())
        .filter(
            image::analysis_ready
                .is_null()
                .or(image::analysis_ready.eq(1)),
        )
        .into_boxed();

    if let Some(pid) = project_id {
        query = query.filter(session::project_id.eq(pid));
    }

    query
        .order((session::created_at.desc(), session::id.desc()))
        .select(session::id)
        .first::<String>(conn)
        .optional()
        .ok()
        .flatten()
}

/// Memuat citra geotagged dari tabel `image` Modul 1 dengan filter opsional sesi/proyek.
fn load_module_01_images(
    conn: &mut SqliteConnection,
    effective_session_id: Option<&str>,
    project_id: Option<&str>,
    latest_populated_session_only: bool,
) -> Vec<PhotoMetadata> {
    if effective_session_id.is_none() && latest_populated_session_only {
        return Vec::new();
    }

    let mut query = image::table
        .inner_join(session::table)
        .filter(image::location_lat.is_not_null())
        .filter(image::location_lon.is_not_null())
        .filter(
            image::analysis_ready
                .is_null()
                .or(image::analysis_ready.eq(1)),
        )
        .into_boxed();

    if let Some(sid) = effective_session_id {
        query = query.filter(image::session_id.eq(sid));
    } else if let Some(pid) = project_id {
        query = query.filter(session::project_id.eq(pid));
    }

    query
        .order((image::captured_at.desc(), image::id.desc()))
        .select(Module1ImageRow::as_select())
        .load::<Module1ImageRow>(conn)
        .unwrap_or_default()
        .into_iter()
        .filter_map(Module1ImageRow::into_metadata)
        .collect()
}

/// Memuat entri foto mandiri dari tabel `photo` Modul 3 dengan filter opsional sesi/proyek.
fn load_standalone_photos(
    conn: &mut SqliteConnection,
    effective_session_id: Option<&str>,
    project_id: Option<&str>,
) -> Result<Vec<PhotoMetadata>, MapControllerError> {
    let rows: Vec<PhotoRow> = if let Some(sid) = effective_session_id {
        photo::table
            .filter(photo::session_id.eq(sid))
            .order(photo::created_at.desc())
            .select(PhotoRow::as_select())
            .load(conn)?
    } else if let Some(pid) = project_id {
        photo::table
            .inner_join(session::table)
            .filter(session::project_id.eq(pid))
            .order(photo::created_at.desc())
            .select(PhotoRow::as_select())
            .load(conn)?
    } else {
        photo::table
            .order(photo::created_at.desc())
            .select(PhotoRow::as_select())
            .load(conn)?
    };

    Ok(rows.into_iter().map(PhotoRow::into_metadata).collect())
}

/// Mengambil metadata foto geotagged dari sumber Modul 1 (`image`) dan tabel `photo`
/// dengan dukungan filter `project_id`, `session_id`, dan pemilihan sesi terbaru yang berisi foto.
pub fn get_photos_filtered(
    conn: &mut SqliteConnection,
    project_id: Option<&str>,
    session_id: Option<&str>,
    latest_populated_session_only: bool,
) -> Result<Vec<PhotoMetadata>, MapControllerError> {
    let project_id = project_id.map(str::trim).filter(|s| !s.is_empty());
    let session_id = session_id.map(str::trim).filter(|s| !s.is_empty());

    let effective_session_id = match session_id {
        Some(sid) => Some(sid.to_string()),
        None if latest_populated_session_only => resolve_latest_populated_session(conn, project_id),
        None => None,
    };

    let mut result = load_module_01_images(
        conn,
        effective_session_id.as_deref(),
        project_id,
        latest_populated_session_only,
    );
    let mut seen_ids: HashSet<String> = result.iter().map(|p| p.id.clone()).collect();

    for item in load_standalone_photos(conn, effective_session_id.as_deref(), project_id)? {
        let already_from_m1 = item
            .image_id
            .as_ref()
            .is_some_and(|img_id| seen_ids.contains(img_id));
        if !already_from_m1 && seen_ids.insert(item.id.clone()) {
            result.push(item);
        }
    }

    result.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(result)
}
