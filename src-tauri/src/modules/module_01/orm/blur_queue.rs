//! Diesel ORM queries for the pending-blur-score queue (`blur_queue` and
//! `blur_finalize_queue`) and session blur finalization.
//!
//! Every routine query runs through typed Diesel DSL expressions on
//! [`SessionStore`], using iterator combinators instead of imperative loops.
//! The only mutable references (`&mut SqliteConnection`) are required by
//! Diesel's `RunQueryDsl` and `Connection::immediate_transaction` APIs.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use chrono::Utc;
use diesel::dsl::{exists, not};
use diesel::prelude::*;
use uuid::Uuid;

use super::models::{NewBlurFinalizeRow, NewBlurQueueRow, NewSchemaMigration};
use super::schema::{blur_finalize_queue, blur_queue, image, schema_migration, session};
use super::SessionStore;
use crate::models::Image;
use crate::modules::module_01::blur_detection::{self, ImageScores, SessionBlurStats};
use crate::modules::module_01::blur_queue::{BlurQueueStore, PendingImage};
use crate::modules::module_01::db_rows::StoredImage;
use crate::modules::module_01::error::SessionError;

/// SQLite bind-parameter chunk size kept well below the historical 999 limit.
const SQLITE_BIND_CHUNK: usize = 900;

const EXPOSURE_BACKFILL_MIGRATION: &str = "image_exposure_backfill_v1";

impl SessionStore {
    /// Queues `image_ids` of `session_id` for background blur scoring via Diesel.
    #[cfg(test)]
    pub(crate) fn enqueue_blur_images(
        &self,
        session_id: Uuid,
        image_ids: &[Uuid],
    ) -> Result<(), SessionError> {
        self.with_db(|db| db.immediate_transaction(|db| enqueue_in_tx(db, session_id, image_ids)))
    }

    /// Marks `session_id` as needing a durable blur finalization pass via Diesel.
    #[cfg(test)]
    pub(crate) fn queue_blur_finalization(&self, session_id: Uuid) -> Result<(), SessionError> {
        self.with_db(|db| queue_finalization_in_tx(db, session_id))
    }

    /// Returns queued JPEGs for `session_id`, oldest first, via Diesel.
    pub(crate) fn pending_blur_for_session(
        &self,
        session_id: Uuid,
    ) -> Result<Vec<PendingImage>, SessionError> {
        self.with_db(|db| pending_for_session_in_db(db, session_id))
    }

    /// Whether `image_id` is still waiting in `blur_queue`.
    #[cfg(test)]
    pub(crate) fn is_blur_queued(&self, image_id: Uuid) -> Result<bool, SessionError> {
        self.with_db(|db| is_blur_queued_in_db(db, image_id))
    }

    /// Reads an image row and its `blur_queue` membership under one store lock
    /// so copied images never pair old scores with a post-scoring queue state.
    pub(crate) fn get_image_with_blur_queue_status(
        &self,
        image_id: Uuid,
    ) -> Result<(Image, bool), SessionError> {
        self.with_db(|db| {
            let img = image::table
                .find(image_id.to_string())
                .select(StoredImage::as_select())
                .first(db)
                .optional()?
                .ok_or(SessionError::ImageNotFound { image_id })?
                .into_model()?;
            let queued = is_blur_queued_in_db(db, image_id)?;
            Ok((img, queued))
        })
    }

    /// Sessions that still have queued images or pending finalization, ordered
    /// by session id.
    pub(crate) fn pending_blur_sessions(&self) -> Result<Vec<Uuid>, SessionError> {
        self.with_db(|db| {
            let from_queue: Vec<String> = blur_queue::table
                .inner_join(image::table)
                .select(image::session_id)
                .distinct()
                .load(db)?;
            let from_finalize: Vec<String> = blur_finalize_queue::table
                .select(blur_finalize_queue::session_id)
                .load(db)?;
            from_queue
                .into_iter()
                .chain(from_finalize)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .map(|raw| {
                    Uuid::parse_str(&raw).map_err(|err| {
                        SessionError::Storage(format!("invalid queued session id: {err}"))
                    })
                })
                .collect()
        })
    }

    /// Removes legacy queued rows in `session_id` that cannot be scored
    /// (non-JPEG or missing format).
    pub(crate) fn prune_unscorable_blur_for_session(
        &self,
        session_id: Uuid,
    ) -> Result<(), SessionError> {
        self.with_db(|db| prune_unscorable_for_session_in_db(db, session_id))
    }

    /// Removes legacy queued rows across all sessions that cannot be scored.
    pub(crate) fn prune_unscorable_blur(&self) -> Result<(), SessionError> {
        self.with_db(|db| {
            let unscorable_ids = image::table
                .filter(image::format.is_null().or(image::format.ne("jpeg")))
                .select(image::id);
            diesel::delete(blur_queue::table.filter(blur_queue::image_id.eq_any(unscorable_ids)))
                .execute(db)?;
            Ok(())
        })
    }

    /// Prunes queue and finalization rows whose parent image or session no
    /// longer exists.
    pub(crate) fn prune_orphaned_blur(&self) -> Result<(), SessionError> {
        self.with_db(|db| {
            diesel::delete(blur_queue::table.filter(not(exists(
                image::table.filter(image::id.eq(blur_queue::image_id)),
            ))))
            .execute(db)?;
            diesel::delete(blur_finalize_queue::table.filter(not(exists(
                session::table.filter(session::id.eq(blur_finalize_queue::session_id)),
            ))))
            .execute(db)?;
            Ok(())
        })
    }

    /// Whether `session_id` has a durable finalization marker pending.
    pub(crate) fn blur_finalization_pending(&self, session_id: Uuid) -> Result<bool, SessionError> {
        self.with_db(|db| {
            diesel::select(exists(
                blur_finalize_queue::table
                    .filter(blur_finalize_queue::session_id.eq(session_id.to_string())),
            ))
            .get_result::<bool>(db)
            .map_err(SessionError::from)
        })
    }

    /// Number of standalone DNGs (no same-stem JPEG sibling) in `session_id`.
    pub(crate) fn standalone_dng_count(&self, session_id: Uuid) -> Result<usize, SessionError> {
        self.with_db(|db| {
            let count: i64 = image::table
                .filter(image::session_id.eq(session_id.to_string()))
                .filter(image::format.eq("dng"))
                .filter(image::raw_sibling_id.is_null())
                .count()
                .get_result(db)?;
            Ok(count as usize)
        })
    }

    /// Copies paired DNG blur scores from their JPEG siblings via Diesel.
    #[cfg(test)]
    pub(crate) fn copy_paired_dng_scores(&self, session_id: Uuid) -> Result<(), SessionError> {
        self.with_db(|db| copy_paired_dng_scores_in_db(db, session_id))
    }

    /// Stores blur and exposure scores for `image_id`, dequeues it, and marks
    /// its current session for finalization atomically.
    pub(crate) fn record_blur_and_exposure(
        &self,
        image_id: Uuid,
        scores: ImageScores,
    ) -> Result<(), SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let id = image_id.to_string();
                diesel::update(image::table.find(&id))
                    .set(image::exposure_status.eq(scores.exposure))
                    .execute(db)?;
                let session_id: Option<String> = image::table
                    .find(&id)
                    .select(image::session_id)
                    .first(db)
                    .optional()?;
                match session_id {
                    None => {
                        diesel::delete(blur_queue::table.find(&id)).execute(db)?;
                        Ok(())
                    }
                    Some(session_id) => {
                        if let Some(blur) = scores.blur {
                            diesel::update(image::table.find(&id))
                                .set(image::blur_score.eq(Some(blur)))
                                .execute(db)?;
                        }
                        diesel::delete(blur_queue::table.find(&id)).execute(db)?;
                        let session_id = Uuid::parse_str(&session_id).map_err(|err| {
                            SessionError::Storage(format!(
                                "invalid session id for image {id}: {err}"
                            ))
                        })?;
                        queue_finalization_in_tx(db, session_id)
                    }
                }
            })
        })
    }

    /// Atomically mirrors paired DNG scores/exposure, reclassifies session
    /// blur flags, and clears the durable finalization marker.
    pub(crate) fn finalize_blur_session(&self, session_id: Uuid) -> Result<(), SessionError> {
        self.with_db(|db| finalize_blur_session_in_db(db, session_id))
    }
}

impl BlurQueueStore for SessionStore {
    fn prepare_pending(&self, session_id: Uuid) -> Result<Vec<PendingImage>, SessionError> {
        self.with_db(|db| {
            prune_unscorable_for_session_in_db(db, session_id)?;
            pending_for_session_in_db(db, session_id)
        })
    }

    fn record_image_scores(&self, image_id: Uuid, scores: ImageScores) -> Result<(), SessionError> {
        self.record_blur_and_exposure(image_id, scores)
    }

    fn finalize_session(&self, session_id: Uuid) -> Result<(), SessionError> {
        self.finalize_blur_session(session_id)
    }
}

fn is_blur_queued_in_db(db: &mut SqliteConnection, image_id: Uuid) -> Result<bool, SessionError> {
    diesel::select(exists(
        blur_queue::table.filter(blur_queue::image_id.eq(image_id.to_string())),
    ))
    .get_result::<bool>(db)
    .map_err(SessionError::from)
}

pub(super) fn queue_legacy_exposure_backfill_in_db(
    db: &mut SqliteConnection,
) -> Result<(), SessionError> {
    db.immediate_transaction(|db| {
        let first_run = diesel::insert_or_ignore_into(schema_migration::table)
            .values(NewSchemaMigration {
                name: EXPOSURE_BACKFILL_MIGRATION,
            })
            .execute(db)?;
        if first_run != 0 {
            let queued_at = Utc::now().to_rfc3339();
            let pending: Vec<(String, String)> = image::table
                .filter(image::format.eq("jpeg"))
                .filter(image::exposure_status.is_null())
                .select((image::id, image::session_id))
                .load(db)?;
            pending.chunks(SQLITE_BIND_CHUNK / 3).try_for_each(
                |chunk| -> Result<(), SessionError> {
                    let rows: Vec<_> = chunk
                        .iter()
                        .map(|(image_id, session_id)| NewBlurQueueRow {
                            image_id,
                            session_id,
                            queued_at: &queued_at,
                        })
                        .collect();
                    diesel::insert_or_ignore_into(blur_queue::table)
                        .values(&rows)
                        .execute(db)?;
                    Ok(())
                },
            )?;
        }
        Ok(())
    })
}

pub(super) fn finalize_blur_session_in_db(
    db: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    db.immediate_transaction(|db| {
        copy_paired_dng_scores_in_db(db, session_id)?;
        copy_paired_dng_exposure_in_db(db, session_id)?;
        reclassify_session_blur_with_in_db(db, session_id, blur_detection::classify_with_stats)?;
        diesel::delete(blur_finalize_queue::table.find(session_id.to_string())).execute(db)?;
        Ok(())
    })
}

pub(super) fn enqueue_in_tx(
    db: &mut SqliteConnection,
    session_id: Uuid,
    image_ids: &[Uuid],
) -> Result<(), SessionError> {
    if image_ids.is_empty() {
        return Ok(());
    }
    let queued_at = Utc::now().to_rfc3339();
    let session_str = session_id.to_string();
    let ids: Vec<String> = image_ids.iter().map(|id| id.to_string()).collect();
    ids.chunks(SQLITE_BIND_CHUNK / 3)
        .try_for_each(|chunk| -> Result<(), SessionError> {
            let entries: Vec<_> = chunk
                .iter()
                .map(|image_id| NewBlurQueueRow {
                    image_id,
                    session_id: &session_str,
                    queued_at: &queued_at,
                })
                .collect();
            diesel::insert_or_ignore_into(blur_queue::table)
                .values(&entries)
                .execute(db)?;
            Ok(())
        })?;
    queue_finalization_in_tx(db, session_id)
}

pub(super) fn queue_finalization_in_tx(
    db: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    let queued_at = Utc::now().to_rfc3339();
    let session_str = session_id.to_string();
    diesel::insert_into(blur_finalize_queue::table)
        .values(NewBlurFinalizeRow {
            session_id: &session_str,
            queued_at: &queued_at,
        })
        .on_conflict(blur_finalize_queue::session_id)
        .do_update()
        .set(blur_finalize_queue::queued_at.eq(&queued_at))
        .execute(db)?;
    Ok(())
}

fn prune_unscorable_for_session_in_db(
    db: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    let unscorable_ids = image::table
        .filter(image::session_id.eq(session_id.to_string()))
        .filter(image::format.is_null().or(image::format.ne("jpeg")))
        .select(image::id);
    diesel::delete(blur_queue::table.filter(blur_queue::image_id.eq_any(unscorable_ids)))
        .execute(db)?;
    Ok(())
}

fn pending_for_session_in_db(
    db: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<Vec<PendingImage>, SessionError> {
    blur_queue::table
        .inner_join(image::table)
        .filter(image::session_id.eq(session_id.to_string()))
        .filter(image::format.eq("jpeg"))
        .order((blur_queue::queued_at.asc(), image::id.asc()))
        .select((image::id, image::file_path))
        .load::<(String, String)>(db)?
        .into_iter()
        .map(|(id, path)| {
            Uuid::parse_str(&id)
                .map(|image_id| PendingImage {
                    image_id,
                    path: PathBuf::from(path),
                })
                .map_err(|err| {
                    SessionError::Storage(format!("invalid queued image id '{id}': {err}"))
                })
        })
        .collect()
}

fn paired_dngs_in_session(
    db: &mut SqliteConnection,
    session_str: &str,
) -> Result<Vec<(String, String)>, SessionError> {
    Ok(image::table
        .filter(image::session_id.eq(session_str))
        .filter(image::format.eq("dng"))
        .filter(image::raw_sibling_id.is_not_null())
        .select((image::id, image::raw_sibling_id))
        .load::<(String, Option<String>)>(db)?
        .into_iter()
        .filter_map(|(id, sibling)| sibling.map(|sibling_id| (id, sibling_id)))
        .collect())
}

fn load_sibling_map<T>(
    db: &mut SqliteConnection,
    sibling_ids: &[String],
    query_chunk: impl Fn(&mut SqliteConnection, &[String]) -> QueryResult<Vec<(String, Option<T>)>>,
) -> Result<HashMap<String, Option<T>>, SessionError> {
    sibling_ids.chunks(SQLITE_BIND_CHUNK).try_fold(
        HashMap::with_capacity(sibling_ids.len()),
        |acc, chunk| {
            let rows = query_chunk(db, chunk)?;
            Ok(acc.into_iter().chain(rows).collect())
        },
    )
}

fn copy_paired_dng_scores_in_db(
    db: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    let session_str = session_id.to_string();
    let paired = paired_dngs_in_session(db, &session_str)?;
    if paired.is_empty() {
        return Ok(());
    }
    let sibling_ids: Vec<String> = paired.iter().map(|(_, sibling)| sibling.clone()).collect();
    let sibling_scores = load_sibling_map(db, &sibling_ids, |db, chunk| {
        image::table
            .filter(image::id.eq_any(chunk))
            .select((image::id, image::blur_score))
            .load::<(String, Option<f64>)>(db)
    })?;
    paired
        .iter()
        .filter_map(|(dng_id, sibling_id)| {
            sibling_scores
                .get(sibling_id)
                .copied()
                .flatten()
                .map(|score| (dng_id, score))
        })
        .try_for_each(|(dng_id, score)| -> Result<(), SessionError> {
            diesel::update(image::table.find(dng_id))
                .set(image::blur_score.eq(Some(score)))
                .execute(db)?;
            Ok(())
        })
}

fn copy_paired_dng_exposure_in_db(
    db: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    let session_str = session_id.to_string();
    let paired = paired_dngs_in_session(db, &session_str)?;
    if paired.is_empty() {
        return Ok(());
    }
    let sibling_ids: Vec<String> = paired.iter().map(|(_, sibling)| sibling.clone()).collect();
    let sibling_exposures = load_sibling_map(db, &sibling_ids, |db, chunk| {
        image::table
            .filter(image::id.eq_any(chunk))
            .select((image::id, image::exposure_status))
            .load::<(String, Option<String>)>(db)
    })?;
    paired
        .iter()
        .filter_map(|(dng_id, sibling_id)| {
            sibling_exposures
                .get(sibling_id)
                .and_then(|status| status.as_deref())
                .map(|status| (dng_id, status))
        })
        .try_for_each(|(dng_id, status)| -> Result<(), SessionError> {
            diesel::update(image::table.find(dng_id))
                .set(image::exposure_status.eq(Some(status)))
                .execute(db)?;
            Ok(())
        })
}

pub(super) fn reclassify_session_blur_with_in_db(
    db: &mut SqliteConnection,
    session_id: Uuid,
    classify: impl Fn(f64, &SessionBlurStats) -> bool,
) -> Result<(), SessionError> {
    let session_str = session_id.to_string();
    let scored: Vec<(String, f64)> = image::table
        .filter(image::session_id.eq(&session_str))
        .filter(image::blur_score.is_not_null())
        .filter(image::format.is_null().or(image::format.ne("dng")))
        .select((image::id, image::blur_score))
        .load::<(String, Option<f64>)>(db)?
        .into_iter()
        .filter_map(|(id, score)| score.map(|value| (id, value)))
        .collect();
    let scores: Vec<f64> = scored.iter().map(|(_, score)| *score).collect();
    let stats = blur_detection::leave_one_out_stats(&scores);

    scored.iter().zip(stats.iter()).try_for_each(
        |((id, score), baseline)| -> Result<(), SessionError> {
            let flag = i64::from(classify(*score, baseline));
            diesel::update(image::table.find(id))
                .set(image::is_blurry.eq(Some(flag)))
                .execute(db)?;
            Ok(())
        },
    )?;

    // A paired DNG is the same capture as its JPEG: mirror its flag.
    let paired = paired_dngs_in_session(db, &session_str)?;
    if !paired.is_empty() {
        let sibling_ids: Vec<String> = paired.iter().map(|(_, sibling)| sibling.clone()).collect();
        let sibling_flags = load_sibling_map(db, &sibling_ids, |db, chunk| {
            image::table
                .filter(image::id.eq_any(chunk))
                .select((image::id, image::is_blurry))
                .load::<(String, Option<i64>)>(db)
        })?;
        paired
            .iter()
            .try_for_each(|(dng_id, sibling_id)| -> Result<(), SessionError> {
                let flag = sibling_flags.get(sibling_id).copied().flatten();
                diesel::update(image::table.find(dng_id))
                    .set(image::is_blurry.eq(flag))
                    .execute(db)?;
                Ok(())
            })?;
    }

    // Standalone DNGs are never classified; clear any stale blur flag.
    diesel::update(
        image::table
            .filter(image::session_id.eq(&session_str))
            .filter(image::format.eq("dng"))
            .filter(image::raw_sibling_id.is_null()),
    )
    .set(image::is_blurry.eq(None::<i64>))
    .execute(db)?;

    Ok(())
}
