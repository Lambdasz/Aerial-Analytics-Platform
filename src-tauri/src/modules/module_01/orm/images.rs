//! Image writes, and the blur queue rows that must commit with them.
//!
//! Each public method is one `IMMEDIATE` transaction. Callers that also move
//! or copy files hold the shared connection's lock around the call, so a file
//! and its row never change under each other.

use chrono::{NaiveDateTime, Utc};
use diesel::prelude::*;
use diesel::upsert::excluded;
use uuid::Uuid;

use super::schema::{blur_finalize_queue, blur_queue, image, session};
use super::{find_image, SessionStore};
use crate::models::image::{ContentHash, ImageFormat};
use crate::models::Image;
use crate::modules::module_01::blur_detection::{self, SessionBlurStats};
use crate::modules::module_01::db_rows::{Checked, StoredImage};
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::flight_session::{compute_date_range, naive_to_db, ExistingContent};

impl SessionStore {
    fn write<T>(
        &self,
        operation: impl FnOnce(&mut SqliteConnection) -> Result<T, SessionError>,
    ) -> Result<T, SessionError> {
        self.with_db(|db| db.immediate_transaction(operation))
    }

    /// Moves an image to `session_id` and recalculates both sessions' capture
    /// ranges. On error nothing changes.
    pub(crate) fn assign_image_to_session(
        &self,
        session_id: Uuid,
        image_id: Uuid,
    ) -> Result<(), SessionError> {
        self.write(|db| {
            let previous = String::from(
                image::table
                    .find(image_id.to_string())
                    .select(image::session_id)
                    .first::<Checked<String>>(db)
                    .optional()?
                    .ok_or(SessionError::ImageNotFound { image_id })?,
            );
            diesel::update(image::table.find(image_id.to_string()))
                .set(image::session_id.eq(session_id.to_string()))
                .execute(db)?;
            queue_finalization(db, session_id)?;
            recalculate_date_range(db, session_id)?;

            if let Some(previous) = Uuid::parse_str(&previous)
                .ok()
                .filter(|previous| *previous != session_id)
            {
                queue_finalization(db, previous)?;
                // The previous session may be gone (the image row outlived
                // it); there is nothing to recalculate then.
                match recalculate_date_range(db, previous) {
                    Ok(()) | Err(SessionError::NotFound { .. }) => {}
                    Err(err) => return Err(err),
                }
            }
            Ok(())
        })
    }

    /// Recomputes `date_start`/`date_end` from the session's images. Both are
    /// `NULL` when no image has a capture time.
    pub(crate) fn recalculate_session_date_range(
        &self,
        session_id: Uuid,
    ) -> Result<(), SessionError> {
        self.write(|db| recalculate_date_range(db, session_id))
    }

    /// Inserts one import's records and recalculates the session range.
    ///
    /// Duplicates are checked again **inside** the transaction: two imports
    /// started together can both pass the planner's check and copy the same
    /// bytes. `Ok(Some(_))` means a hash is already stored in the project and
    /// nothing from this batch was inserted.
    ///
    /// A row whose `raw_sibling_id` points outside the batch links that older
    /// row back to it. New JPEGs are queued for blur scoring; DNGs never are.
    pub(crate) fn insert_images_and_recalculate(
        &self,
        session_id: Uuid,
        images: &[Image],
    ) -> Result<Option<ExistingContent>, SessionError> {
        self.write(|db| {
            let project_id = String::from(
                session::table
                    .find(session_id.to_string())
                    .select(session::project_id)
                    .first::<Checked<String>>(db)?,
            );
            for (index, candidate) in images.iter().enumerate() {
                let Some(hash) = candidate
                    .content_hash
                    .as_deref()
                    .filter(|hash| !hash.is_empty())
                else {
                    continue;
                };
                let existing = image::table
                    .inner_join(session::table)
                    .filter(session::project_id.eq(&project_id))
                    .filter(image::content_hash.eq(hash))
                    .select(image::id)
                    .first::<Checked<String>>(db)
                    .optional()?;
                if let Some(raw) = existing.map(String::from) {
                    let existing_image_id = Uuid::parse_str(&raw).map_err(|err| {
                        SessionError::Storage(format!(
                            "stored image id '{raw}' is not a UUID: {err}"
                        ))
                    })?;
                    return Ok(Some(ExistingContent {
                        index,
                        existing_image_id,
                    }));
                }
            }
            for new in images {
                insert_image(db, new)?;
            }
            let batch: std::collections::HashSet<Uuid> = images.iter().map(|new| new.id).collect();
            for new in images {
                if let Some(sibling_id) = new.raw_sibling_id {
                    if !batch.contains(&sibling_id) {
                        link_sibling(db, sibling_id, new.id)?;
                    }
                }
            }
            // Queued with the insert, so a stored image can never miss its
            // score. A paired DNG copies its JPEG's score; a lone one is never
            // scored.
            let ids: Vec<Uuid> = images
                .iter()
                .filter(|new| {
                    new.format.as_deref().and_then(ImageFormat::from_db) != Some(ImageFormat::Dng)
                })
                .map(|new| new.id)
                .collect();
            enqueue(db, session_id, &ids)?;
            // A batch of only DNGs may still need a JPEG's score mirrored.
            queue_finalization(db, session_id)?;
            recalculate_date_range(db, session_id)?;
            Ok(None)
        })
    }

    /// Inserts a copied image and its blur queue state.
    pub(crate) fn insert_copied_image(
        &self,
        copy: &Image,
        queue_blur_score: bool,
    ) -> Result<(), SessionError> {
        self.write(|db| {
            insert_image(db, copy)?;
            if queue_blur_score && copy.format.as_deref() == Some("jpeg") {
                enqueue(db, copy.session_id, &[copy.id])?;
            }
            queue_finalization(db, copy.session_id)?;
            recalculate_date_range(db, copy.session_id)
        })
    }

    /// `(image_id, content_hash)` of every hashed image in the project, ordered
    /// by image id: the duplicate scope of an import.
    pub(crate) fn known_hashes_for_project(
        &self,
        project_id: Uuid,
    ) -> Result<Vec<(String, ContentHash)>, SessionError> {
        self.with_db(|db| {
            Ok(image::table
                .inner_join(session::table)
                .filter(session::project_id.eq(project_id.to_string()))
                .filter(image::content_hash.is_not_null())
                .filter(image::content_hash.ne(""))
                .order(image::id)
                .select((image::id, image::content_hash))
                .load::<(Checked<String>, Checked<Option<String>>)>(db)?
                .into_iter()
                .filter_map(|(id, hash)| {
                    Option::<String>::from(hash).map(|hash| (id.into(), ContentHash(hash)))
                })
                .collect())
        })
    }

    /// Unpaired JPEG/DNG images of the session as `(id, format, file_name)`,
    /// where `file_name` is the original source path (or the stored path).
    pub(crate) fn unpaired_images_for_session(
        &self,
        session_id: Uuid,
    ) -> Result<Vec<(Uuid, ImageFormat, String)>, SessionError> {
        self.with_db(|db| {
            Ok(image::table
                .filter(image::session_id.eq(session_id.to_string()))
                .filter(image::raw_sibling_id.is_null())
                .filter(image::format.eq_any(["jpeg", "dng"]))
                .select((
                    image::id,
                    image::format,
                    image::source_path,
                    image::file_path,
                ))
                .load::<(
                    Checked<String>,
                    Checked<Option<String>>,
                    Checked<Option<String>>,
                    Checked<String>,
                )>(db)?
                .into_iter()
                .filter_map(|(id, format, source, stored)| {
                    let id = Uuid::parse_str(&String::from(id)).ok()?;
                    let format = ImageFormat::from_db(&Option::<String>::from(format)?)?;
                    let name = Option::<String>::from(source).unwrap_or_else(|| stored.into());
                    Some((id, format, name))
                })
                .collect())
        })
    }

    /// Deletes one image row and unlinks its raw sibling. The caller removes
    /// the file.
    pub(crate) fn delete_image_row(&self, image_id: Uuid) -> Result<(), SessionError> {
        self.write(|db| {
            let old = find_image(db, image_id)?;
            diesel::delete(image::table.find(image_id.to_string())).execute(db)?;
            if let Some(sibling_id) = old.raw_sibling_id {
                unlink_sibling(db, sibling_id)?;
            }
            recalculate_date_range(db, old.session_id)?;
            queue_finalization(db, old.session_id)
        })
    }

    /// Points an image row at another session and its relocated file. The pair
    /// link is dropped on both sides, and a DNG on either side is demoted.
    pub(crate) fn move_image_row(
        &self,
        image_id: Uuid,
        target_session_id: Uuid,
        new_file_path: &str,
    ) -> Result<(), SessionError> {
        self.write(|db| {
            let old = find_image(db, image_id)?;
            diesel::update(image::table.find(image_id.to_string()))
                .set((
                    image::session_id.eq(target_session_id.to_string()),
                    image::file_path.eq(new_file_path),
                ))
                .execute(db)?;
            unlink_sibling(db, image_id)?;
            if let Some(sibling_id) = old.raw_sibling_id {
                unlink_sibling(db, sibling_id)?;
            }
            recalculate_date_range(db, old.session_id)?;
            queue_finalization(db, old.session_id)?;
            recalculate_date_range(db, target_session_id)?;
            queue_finalization(db, target_session_id)
        })
    }

    /// Copies paired scores, reclassifies the session's blur flags and clears
    /// its finalization marker, all or nothing.
    pub(crate) fn finalize_session(&self, session_id: Uuid) -> Result<(), SessionError> {
        self.write(|db| {
            mirror_paired_dngs(db, session_id)?;
            reclassify(db, session_id, blur_detection::classify_with_stats)?;
            diesel::delete(blur_finalize_queue::table.find(session_id.to_string())).execute(db)?;
            Ok(())
        })
    }

    /// Refreshes flags after a committed image change. If it fails, the marker
    /// stays for the session task and its Retry action.
    pub(crate) fn finalize_after_change(&self, session_id: Uuid) {
        if let Err(err) = self.finalize_session(session_id) {
            eprintln!("warning: could not finalize session blur state: {err}");
        }
    }
}

/// Single steps of the transactions above, so tests can exercise one alone.
#[cfg(test)]
impl SessionStore {
    pub(crate) fn link_sibling(
        &self,
        sibling_id: Uuid,
        image_id: Uuid,
    ) -> Result<(), SessionError> {
        self.write(|db| link_sibling(db, sibling_id, image_id))
    }

    pub(crate) fn copy_paired_dng_scores(&self, session_id: Uuid) -> Result<(), SessionError> {
        self.write(|db| mirror_paired_dngs(db, session_id))
    }

    pub(crate) fn reclassify_session_blur(
        &self,
        session_id: Uuid,
        classify: impl Fn(f64, &SessionBlurStats) -> bool,
    ) -> Result<(), SessionError> {
        self.write(|db| reclassify(db, session_id, classify))
    }
}

fn insert_image(db: &mut SqliteConnection, new: &Image) -> Result<(), SessionError> {
    diesel::insert_into(image::table)
        .values((
            (
                image::id.eq(new.id.to_string()),
                image::session_id.eq(new.session_id.to_string()),
                image::file_path.eq(&new.file_path),
                image::location_lat.eq(new.location_lat),
                image::location_lon.eq(new.location_lon),
                image::captured_at.eq(new.captured_at.map(naive_to_db)),
                image::gps_altitude_m.eq(new.gps_altitude_m),
                image::width.eq(new.width.map(i64::from)),
                image::height.eq(new.height.map(i64::from)),
                image::format.eq(&new.format),
                image::make.eq(&new.make),
                image::camera_model.eq(&new.camera_model),
                image::source_path.eq(&new.source_path),
                image::content_hash.eq(&new.content_hash),
            ),
            (
                image::file_size.eq(new.file_size.and_then(|size| i64::try_from(size).ok())),
                image::raw_sibling_id.eq(new.raw_sibling_id.map(|id| id.to_string())),
                image::analysis_ready.eq(new.analysis_ready.map(i64::from)),
                image::blur_score.eq(new.blur_score),
                image::is_blurry.eq(new.is_blurry.map(i64::from)),
                image::heading_deg.eq(new.heading_deg),
                image::exposure_status.eq(&new.exposure_status),
                image::focal_length_mm.eq(new.focal_length_mm),
                image::focal_length_35mm.eq(new.focal_length_35mm.map(i64::from)),
                image::relative_altitude_m.eq(new.relative_altitude_m),
                image::gsd_m.eq(new.gsd_m),
                image::gsd_source.eq(&new.gsd_source),
                image::heading_checked.eq(1_i64),
            ),
        ))
        .execute(db)?;
    Ok(())
}

fn recalculate_date_range(db: &mut SqliteConnection, session_id: Uuid) -> Result<(), SessionError> {
    let id = session_id.to_string();
    session::table
        .find(&id)
        .select(session::id)
        .first::<Checked<String>>(db)
        .optional()?
        .ok_or(SessionError::NotFound { session_id })?;
    let images = image::table
        .filter(image::session_id.eq(&id))
        .select(StoredImage::as_select())
        .load(db)?
        .into_iter()
        .map(|row| row.into_model().map_err(SessionError::from))
        .collect::<Result<Vec<_>, _>>()?;
    // No dated image left: clear the range rather than keeping stale dates.
    let range: Option<(NaiveDateTime, NaiveDateTime)> = compute_date_range(&images);
    diesel::update(session::table.find(&id))
        .set((
            session::date_start.eq(range.map(|(start, _)| naive_to_db(start))),
            session::date_end.eq(range.map(|(_, end)| naive_to_db(end))),
            session::updated_at.eq(Utc::now().to_rfc3339()),
        ))
        .execute(db)?;
    Ok(())
}

/// Marks a session whose scores or membership need a durable final pass.
fn queue_finalization(db: &mut SqliteConnection, session_id: Uuid) -> Result<(), SessionError> {
    diesel::insert_into(blur_finalize_queue::table)
        .values((
            blur_finalize_queue::session_id.eq(session_id.to_string()),
            blur_finalize_queue::queued_at.eq(Utc::now().to_rfc3339()),
        ))
        .on_conflict(blur_finalize_queue::session_id)
        .do_update()
        .set(blur_finalize_queue::queued_at.eq(excluded(blur_finalize_queue::queued_at)))
        .execute(db)?;
    Ok(())
}

/// Queues images for scoring; an already queued id is left alone.
fn enqueue(
    db: &mut SqliteConnection,
    session_id: Uuid,
    image_ids: &[Uuid],
) -> Result<(), SessionError> {
    let queued_at = Utc::now().to_rfc3339();
    for id in image_ids {
        diesel::insert_or_ignore_into(blur_queue::table)
            .values((
                blur_queue::image_id.eq(id.to_string()),
                blur_queue::session_id.eq(session_id.to_string()),
                blur_queue::queued_at.eq(&queued_at),
            ))
            .execute(db)?;
    }
    if !image_ids.is_empty() {
        queue_finalization(db, session_id)?;
    }
    Ok(())
}

/// Removes this row's pair link. A DNG is no longer analysis-ready, and an
/// unscored row loses the blur flag it had copied from its partner.
fn unlink_sibling(db: &mut SqliteConnection, sibling_id: Uuid) -> Result<(), SessionError> {
    let id = sibling_id.to_string();
    diesel::update(image::table.find(&id))
        .set(image::raw_sibling_id.eq(None::<String>))
        .execute(db)?;
    diesel::update(image::table.find(&id).filter(image::format.eq("dng")))
        .set(image::analysis_ready.eq(Some(0_i64)))
        .execute(db)?;
    diesel::update(image::table.find(&id).filter(image::blur_score.is_null()))
        .set(image::is_blurry.eq(None::<i64>))
        .execute(db)?;
    Ok(())
}

/// Points an older, unpaired row at the row just inserted.
///
/// Fails when the sibling is gone or already paired (another writer got there
/// first), which rolls back the whole insert rather than leaving a one-sided
/// link.
fn link_sibling(
    db: &mut SqliteConnection,
    sibling_id: Uuid,
    image_id: Uuid,
) -> Result<(), SessionError> {
    let id = sibling_id.to_string();
    let changed = diesel::update(
        image::table
            .find(&id)
            .filter(image::raw_sibling_id.is_null()),
    )
    .set(image::raw_sibling_id.eq(image_id.to_string()))
    .execute(db)?;
    if changed != 1 {
        return Err(SessionError::Storage(format!(
            "could not link sibling '{sibling_id}': it no longer exists or is already paired"
        )));
    }
    diesel::update(image::table.find(&id).filter(image::format.eq("dng")))
        .set(image::analysis_ready.eq(Some(1_i64)))
        .execute(db)?;
    Ok(())
}

/// Gives each paired DNG its JPEG's score and exposure verdict, when it has
/// them.
fn mirror_paired_dngs(db: &mut SqliteConnection, session_id: Uuid) -> Result<(), SessionError> {
    for (dng_id, jpeg_id) in paired_dngs(db, session_id)? {
        let Some((score, exposure)) = image::table
            .find(&jpeg_id)
            .select((image::blur_score, image::exposure_status))
            .first::<(Checked<Option<f64>>, Checked<Option<String>>)>(db)
            .optional()?
        else {
            continue;
        };
        if let Some(score) = Option::<f64>::from(score) {
            diesel::update(image::table.find(&dng_id))
                .set(image::blur_score.eq(Some(score)))
                .execute(db)?;
        }
        if let Some(exposure) = Option::<String>::from(exposure) {
            diesel::update(image::table.find(&dng_id))
                .set(image::exposure_status.eq(Some(exposure)))
                .execute(db)?;
        }
    }
    Ok(())
}

/// `(dng_id, jpeg_id)` of the session's paired DNGs.
fn paired_dngs(
    db: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<Vec<(String, String)>, SessionError> {
    Ok(image::table
        .filter(image::session_id.eq(session_id.to_string()))
        .filter(image::format.eq("dng"))
        .filter(image::raw_sibling_id.is_not_null())
        .select((image::id, image::raw_sibling_id))
        .load::<(Checked<String>, Checked<Option<String>>)>(db)?
        .into_iter()
        .filter_map(|(dng, jpeg)| Option::<String>::from(jpeg).map(|jpeg| (dng.into(), jpeg)))
        .collect())
}

/// Re-derives `is_blurry` for the session from its current scores, so the
/// result does not depend on import order.
///
/// Each image is compared with every *other* scored image. DNGs stay out of
/// the baseline (their previews score on a different scale): a paired DNG
/// mirrors its JPEG's flag, a lone one is unflagged. A row with no recorded
/// format counts as "not a DNG".
fn reclassify(
    db: &mut SqliteConnection,
    session_id: Uuid,
    classify: impl Fn(f64, &SessionBlurStats) -> bool,
) -> Result<(), SessionError> {
    let session = session_id.to_string();
    let scored: Vec<(String, f64)> = image::table
        .filter(image::session_id.eq(&session))
        .filter(image::blur_score.is_not_null())
        .filter(image::format.is_null().or(image::format.ne("dng")))
        .select((image::id, image::blur_score))
        .load::<(Checked<String>, Checked<Option<f64>>)>(db)?
        .into_iter()
        .filter_map(|(id, score)| Option::<f64>::from(score).map(|score| (id.into(), score)))
        .collect();
    let scores: Vec<f64> = scored.iter().map(|(_, score)| *score).collect();
    let stats = blur_detection::leave_one_out_stats(&scores);
    for ((id, score), stats) in scored.iter().zip(stats.iter()) {
        diesel::update(image::table.find(id))
            .set(image::is_blurry.eq(Some(i64::from(classify(*score, stats)))))
            .execute(db)?;
    }
    for (dng_id, jpeg_id) in paired_dngs(db, session_id)? {
        let flag = image::table
            .find(&jpeg_id)
            .select(image::is_blurry)
            .first::<Checked<Option<i64>>>(db)
            .optional()?
            .and_then(Option::<i64>::from);
        diesel::update(image::table.find(&dng_id))
            .set(image::is_blurry.eq(flag))
            .execute(db)?;
    }
    diesel::update(
        image::table
            .filter(image::session_id.eq(&session))
            .filter(image::format.eq("dng"))
            .filter(image::raw_sibling_id.is_null()),
    )
    .set(image::is_blurry.eq(None::<i64>))
    .execute(db)?;
    Ok(())
}
