//! Pending-blur-score queue (Module 1).
//!
//! Importing an image no longer scores its blur inline: the row is inserted
//! with `blur_score = NULL` and its id is queued here. A background task
//! ([`super::blur_task`]) drains the queue.
//!
//! A queue table is used instead of "`blur_score IS NULL`" because NULL is
//! ambiguous in the `image` table — it also means *too small to score*,
//! *undecodable*, or *imported before scoring existed*. Only an id in this
//! table is still waiting for a score, so a restart can resume exactly the
//! unfinished work and never re-decodes images that can never be scored.
//!
//! The table is a side table (not an `image` column) so no `image`-table
//! rebuild migration is involved. Every query matches a queue row to its
//! image by id and takes the session from the **image row**, so an image
//! moved to another session carries its pending state along. Rows whose
//! image no longer exists are ignored by reads and explicitly removed by
//! `prune_orphaned`.
//!
//! Only JPEGs are ever queued (see
//! `flight_session::insert_images_and_recalculate`, which excludes every
//! DNG from the `enqueue` call). A DNG row can still appear here from a
//! database written before that exclusion existed; `prune_unscorable_for_session`
//! removes those legacy rows before a task counts or scores its work.

use std::path::PathBuf;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;

use super::error::SessionError;

/// One image waiting for its blur score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingImage {
    pub image_id: Uuid,
    pub path: PathBuf,
}

/// Creates the `blur_queue` table if it does not exist.
///
/// # Purity
///
/// Impure — DDL against the database.
pub fn migrate_blur_queue_schema(conn: &Connection) -> Result<(), SessionError> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS blur_queue (
            image_id   TEXT PRIMARY KEY,
            session_id TEXT NOT NULL,
            queued_at  TEXT NOT NULL
        )",
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_blur_queue_session ON blur_queue(session_id)",
        [],
    )?;
    conn.execute(
        "CREATE TABLE IF NOT EXISTS blur_finalize_queue (
            session_id TEXT PRIMARY KEY,
            queued_at TEXT NOT NULL
        )",
        [],
    )?;
    Ok(())
}

/// Queues older JPEGs once so the background worker can fill missing exposure verdicts.
pub(super) fn queue_legacy_exposure_backfill(conn: &Connection) -> Result<(), SessionError> {
    super::flight_session::with_immediate_transaction(conn, |conn| {
        let first_run = conn.execute(
            "INSERT OR IGNORE INTO schema_migration(name) VALUES ('image_exposure_backfill_v1')",
            [],
        )?;
        if first_run != 0 {
            conn.execute(
                "INSERT OR IGNORE INTO blur_queue(image_id, session_id, queued_at)
                 SELECT id, session_id, ?1 FROM image
                 WHERE format = 'jpeg' AND exposure_status IS NULL",
                params![Utc::now().to_rfc3339()],
            )?;
        }
        Ok(())
    })
}

/// Queues `image_ids` of `session_id` for background scoring.
///
/// Idempotent: an id that is already queued is left alone. The stored
/// `session_id` is informational; the image row decides which session an
/// image belongs to.
pub(crate) fn enqueue(
    conn: &Connection,
    session_id: Uuid,
    image_ids: &[Uuid],
) -> Result<(), SessionError> {
    let queued_at = Utc::now().to_rfc3339();
    let mut stmt = conn.prepare_cached(
        "INSERT OR IGNORE INTO blur_queue (image_id, session_id, queued_at) VALUES (?1, ?2, ?3)",
    )?;
    for id in image_ids {
        stmt.execute(params![id.to_string(), session_id.to_string(), queued_at])?;
    }
    if !image_ids.is_empty() {
        queue_finalization(conn, session_id)?;
    }
    Ok(())
}

/// Marks a session whose scores or image membership need a durable final pass.
pub(crate) fn queue_finalization(conn: &Connection, session_id: Uuid) -> Result<(), SessionError> {
    conn.execute(
        "INSERT INTO blur_finalize_queue(session_id, queued_at) VALUES (?1, ?2)
         ON CONFLICT(session_id) DO UPDATE SET queued_at = excluded.queued_at",
        params![session_id.to_string(), Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

/// The images of `session_id` that are still waiting for a score, oldest
/// first.
///
/// Matched through `image`, so a queue row whose image was deleted is not
/// returned, and an image moved here from another session is. This is a
/// read-only query; use `prune_unscorable_for_session` for legacy rows.
pub(crate) fn pending_for_session(
    conn: &Connection,
    session_id: Uuid,
) -> Result<Vec<PendingImage>, SessionError> {
    let mut stmt = conn.prepare(
        "SELECT i.id, i.file_path
         FROM blur_queue q
         JOIN image i ON i.id = q.image_id
         WHERE i.session_id = ?1 AND i.format = 'jpeg'
         ORDER BY q.queued_at, i.id",
    )?;
    let rows = stmt
        .query_map(params![session_id.to_string()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut pending = Vec::new();
    for (id, path) in rows {
        let image_id = Uuid::parse_str(&id).map_err(|err| {
            SessionError::Storage(format!("invalid queued image id '{id}': {err}"))
        })?;
        pending.push(PendingImage {
            image_id,
            path: PathBuf::from(path),
        });
    }
    Ok(pending)
}

/// Whether `image_id` is still waiting for a score.
pub(crate) fn is_queued(conn: &Connection, image_id: Uuid) -> Result<bool, SessionError> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM blur_queue WHERE image_id = ?1",
        params![image_id.to_string()],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

/// Sessions that still have queued images, by the session each image is in
/// now.
///
/// Lists queued sessions. This is a read-only query; call `prune_orphaned`
/// and [`prune_unscorable`] explicitly before startup resume.
pub(crate) fn pending_sessions(conn: &Connection) -> Result<Vec<Uuid>, SessionError> {
    let mut stmt = conn.prepare(
        "SELECT session_id FROM (
            SELECT i.session_id AS session_id FROM blur_queue q JOIN image i ON i.id = q.image_id
            UNION SELECT session_id FROM blur_finalize_queue
         ) ORDER BY session_id",
    )?;
    let raw = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    raw.into_iter()
        .map(|raw| {
            Uuid::parse_str(&raw)
                .map_err(|err| SessionError::Storage(format!("invalid queued session id: {err}")))
        })
        .collect()
}

/// Removes legacy queued rows that cannot be scored (non-JPEG or missing
/// format). Kept separate from read/count queries so inspection is read-only.
pub(crate) fn prune_unscorable_for_session(
    conn: &Connection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    conn.execute(
        "DELETE FROM blur_queue WHERE image_id IN (
            SELECT i.id FROM image i WHERE i.session_id = ?1 AND (i.format IS NULL OR i.format != 'jpeg')
         )",
        params![session_id.to_string()],
    )?;
    Ok(())
}

pub(crate) fn prune_unscorable(conn: &Connection) -> Result<(), SessionError> {
    conn.execute(
        "DELETE FROM blur_queue WHERE image_id IN (
            SELECT i.id FROM image i WHERE i.format IS NULL OR i.format != 'jpeg'
         )",
        [],
    )?;
    Ok(())
}

/// Prunes only queue records that refer to rows no longer present.
pub(crate) fn prune_orphaned(conn: &Connection) -> Result<(), SessionError> {
    conn.execute(
        "DELETE FROM blur_queue
         WHERE NOT EXISTS (SELECT 1 FROM image i WHERE i.id = blur_queue.image_id)",
        [],
    )?;
    conn.execute("DELETE FROM blur_finalize_queue WHERE NOT EXISTS (SELECT 1 FROM session s WHERE s.id = blur_finalize_queue.session_id)", [])?;
    Ok(())
}

/// Finalizes a session's paired scores and classification atomically, clearing
/// the durable marker only after both writes succeed.
pub(crate) fn finalize_session(conn: &Connection, session_id: Uuid) -> Result<(), SessionError> {
    super::flight_session::with_immediate_transaction(conn, |conn| {
        copy_paired_dng_scores(conn, session_id)?;
        conn.execute(
            "UPDATE image SET exposure_status =
                 (SELECT j.exposure_status FROM image j WHERE j.id = image.raw_sibling_id)
             WHERE session_id = ?1 AND format = 'dng'
               AND (SELECT j.exposure_status FROM image j WHERE j.id = image.raw_sibling_id)
                   IS NOT NULL",
            params![session_id.to_string()],
        )?;
        super::flight_session::reclassify_session_blur_in_transaction(
            conn,
            session_id,
            super::blur_detection::classify_with_stats,
        )?;
        conn.execute(
            "DELETE FROM blur_finalize_queue WHERE session_id = ?1",
            params![session_id.to_string()],
        )?;
        Ok(())
    })
}

/// Refreshes flags after a committed image change. If it fails, the marker
/// remains available to the session task and its Retry action.
pub(crate) fn finalize_after_change(conn: &Connection, session_id: Uuid) {
    if let Err(err) = finalize_session(conn, session_id) {
        eprintln!("warning: could not finalize session blur state: {err}");
    }
}

pub(crate) fn finalization_pending(
    conn: &Connection,
    session_id: Uuid,
) -> Result<bool, SessionError> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM blur_finalize_queue WHERE session_id = ?1)",
        params![session_id.to_string()],
        |row| row.get(0),
    )?)
}

/// Stores the exposure verdict of `image_id`.
pub(crate) fn record_exposure(
    conn: &Connection,
    image_id: Uuid,
    exposure: Option<&str>,
) -> Result<(), SessionError> {
    conn.execute(
        "UPDATE image SET exposure_status = ?1 WHERE id = ?2",
        params![exposure, image_id.to_string()],
    )?;
    Ok(())
}

/// Stores `score` (`None` = unscorable) for `image_id` and dequeues it.
///
/// A `None` score is final: the row leaves the queue, so an image that is too
/// small or cannot be decoded is not retried on every launch. A failed read
/// during the exposure backfill preserves any existing blur score. The score,
/// dequeue, and durable finalization marker commit together.
pub(crate) fn record_score(
    conn: &Connection,
    image_id: Uuid,
    score: Option<f64>,
) -> Result<(), SessionError> {
    let id = image_id.to_string();
    super::flight_session::with_immediate_transaction(conn, |conn| {
        let session_id: Option<String> = conn
            .query_row(
                "SELECT session_id FROM image WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        let Some(session_id) = session_id else {
            conn.execute("DELETE FROM blur_queue WHERE image_id = ?1", params![id])?;
            return Ok(());
        };
        conn.execute(
            "UPDATE image SET blur_score = COALESCE(?1, blur_score) WHERE id = ?2",
            params![score, id],
        )?;
        conn.execute("DELETE FROM blur_queue WHERE image_id = ?1", params![id])?;
        let session_id = Uuid::parse_str(&session_id).map_err(|err| {
            SessionError::Storage(format!("invalid session id for image {id}: {err}"))
        })?;
        queue_finalization(conn, session_id)?;
        Ok(())
    })
}

/// Copies a paired DNG's `blur_score` from its JPEG sibling.
///
/// A paired DNG is never queued (see `flight_session::insert_images_and_recalculate`,
/// which excludes it from the `enqueue` call) — its preview is the same
/// capture as its JPEG sibling, so decoding it a second time would be
/// wasted work for a score that just gets mirrored here. This runs inside
/// [`finalize_session`] with reclassification and marker removal atomically.
///
/// Idempotent, and kept in sync rather than only filled once: every paired
/// DNG whose sibling has a score is copied, even when the DNG already has
/// one. A JPEG's score only ever changes by being rescored to the same
/// value (scoring is deterministic for the same bytes), but if that ever
/// changes, copying unconditionally means the DNG's score and its mirrored
/// `is_blurry` flag (see `reclassify_session_blur`) can never drift apart. A
/// sibling that is not yet scored itself (still queued, or its scoring
/// failed) leaves the DNG's score `NULL`, consistent with how every other
/// not-yet-scored image is represented.
///
/// # Purity
///
/// Impure — updates the `image` table.
pub(crate) fn copy_paired_dng_scores(
    conn: &Connection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    conn.execute(
        "UPDATE image SET blur_score =
             (SELECT j.blur_score FROM image j WHERE j.id = image.raw_sibling_id)
         WHERE session_id = ?1 AND format = 'dng' AND raw_sibling_id IS NOT NULL
           AND (SELECT j.blur_score FROM image j WHERE j.id = image.raw_sibling_id) IS NOT NULL",
        params![session_id.to_string()],
    )?;
    Ok(())
}

/// Number of standalone DNGs (no same-stem JPEG sibling) in `session_id`.
///
/// A standalone DNG is never queued and never scored — see
/// [`blur_score_for_copy`](super::blur_detection::blur_score_for_copy)'s
/// module docs — so this is the count [`super::flight_session::reclassify_session_blur`]
/// excludes from its baseline (and clears any stale flag on), reported to
/// the background-task UI as deliberately skipped rather than silently
/// dropped.
///
/// # Purity
///
/// Impure — reads the `image` table.
pub(crate) fn standalone_dng_count(
    conn: &Connection,
    session_id: Uuid,
) -> Result<usize, SessionError> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM image
         WHERE session_id = ?1 AND format = 'dng' AND raw_sibling_id IS NULL",
        params![session_id.to_string()],
        |row| row.get(0),
    )?;
    Ok(count as usize)
}

#[cfg(test)]
mod tests;
