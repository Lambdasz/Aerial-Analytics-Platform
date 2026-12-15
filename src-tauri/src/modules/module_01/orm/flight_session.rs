//! Diesel ORM queries for projects, sessions, and images (writes,
//! transactions, duplicate detection, and blur reclassification).

use std::collections::HashSet;
use std::path::PathBuf;

use chrono::Utc;
use diesel::prelude::*;
use uuid::Uuid;

#[cfg(test)]
use super::blur_queue::reclassify_session_blur_with_in_db;
use super::blur_queue::{enqueue_in_tx, finalize_blur_session_in_db, queue_finalization_in_tx};
use super::models::{NewImage, SessionDateRangeChangeset};
use super::schema::{image, project, session};
use super::{get_project as get_project_in_db, get_session as get_session_in_db, SessionStore};
use crate::models::image::{ContentHash, ImageFormat};
use crate::models::{Image, Session};
#[cfg(test)]
use crate::modules::module_01::blur_detection::SessionBlurStats;
use crate::modules::module_01::db_rows::StoredImage;
use crate::modules::module_01::error::SessionError;
use crate::modules::module_01::flight_session::{compute_date_range, naive_to_db, ExistingContent};

impl SessionStore {
    /// Deletes a project, its sessions, and all associated images atomically.
    pub(crate) fn delete_project(&self, project_id: Uuid) -> Result<(), SessionError> {
        self.with_db(|db| {
            get_project_in_db(db, project_id)?;
            db.immediate_transaction(|db| {
                let project_str = project_id.to_string();
                let session_ids = session::table
                    .filter(session::project_id.eq(&project_str))
                    .select(session::id);
                diesel::delete(image::table.filter(image::session_id.eq_any(session_ids)))
                    .execute(db)?;
                diesel::delete(session::table.filter(session::project_id.eq(&project_str)))
                    .execute(db)?;
                let deleted = diesel::delete(project::table.find(&project_str)).execute(db)?;
                if deleted == 0 {
                    return Err(SessionError::ProjectNotFound { project_id });
                }
                Ok(())
            })
        })
    }

    /// Deletes a session and its image rows atomically.
    pub(crate) fn delete_session(&self, session_id: Uuid) -> Result<(), SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let session_str = session_id.to_string();
                diesel::delete(image::table.filter(image::session_id.eq(&session_str)))
                    .execute(db)?;
                let deleted = diesel::delete(session::table.find(&session_str)).execute(db)?;
                if deleted == 0 {
                    return Err(SessionError::NotFound { session_id });
                }
                Ok(())
            })
        })
    }

    /// Inserts a single image row.
    #[cfg(test)]
    pub(crate) fn insert_image(&self, image_row: &Image) -> Result<(), SessionError> {
        self.with_db(|db| insert_image_in_db(db, image_row))
    }

    /// Inserts one import's records, links retroactive siblings, queues JPEGs
    /// for blur scoring, and recalculates the session date range atomically.
    pub(crate) fn insert_images_and_recalculate(
        &self,
        session_id: Uuid,
        images: &[Image],
    ) -> Result<Option<ExistingContent>, SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let project_id: String = session::table
                    .find(session_id.to_string())
                    .select(session::project_id)
                    .first(db)
                    .optional()?
                    .ok_or(SessionError::NotFound { session_id })?;

                let duplicate = images.iter().enumerate().try_fold(
                    None,
                    |found, (index, img)| -> Result<Option<ExistingContent>, SessionError> {
                        if found.is_some() {
                            return Ok(found);
                        }
                        let Some(hash) =
                            img.content_hash.as_deref().filter(|hash| !hash.is_empty())
                        else {
                            return Ok(None);
                        };
                        let existing: Option<String> = image::table
                            .inner_join(session::table)
                            .filter(session::project_id.eq(&project_id))
                            .filter(image::content_hash.eq(hash))
                            .select(image::id)
                            .first(db)
                            .optional()?;
                        existing
                            .map(|raw| {
                                Uuid::parse_str(&raw)
                                    .map(|existing_image_id| ExistingContent {
                                        index,
                                        existing_image_id,
                                    })
                                    .map_err(|err| {
                                        SessionError::Storage(format!(
                                            "stored image id '{raw}' is not a UUID: {err}"
                                        ))
                                    })
                            })
                            .transpose()
                    },
                )?;
                if let Some(existing) = duplicate {
                    return Ok(Some(existing));
                }

                images
                    .iter()
                    .try_for_each(|img| insert_image_in_db(db, img))?;

                let batch_ids: HashSet<Uuid> = images.iter().map(|img| img.id).collect();
                images
                    .iter()
                    .filter_map(|img| {
                        img.raw_sibling_id
                            .filter(|sibling_id| !batch_ids.contains(sibling_id))
                            .map(|sibling_id| (sibling_id, img.id))
                    })
                    .try_for_each(|(sibling_id, img_id)| {
                        link_sibling_in_db(db, sibling_id, img_id)
                    })?;

                let jpeg_ids: Vec<Uuid> = images
                    .iter()
                    .filter(|img| {
                        img.format.as_deref().and_then(ImageFormat::from_db)
                            != Some(ImageFormat::Dng)
                    })
                    .map(|img| img.id)
                    .collect();
                enqueue_in_tx(db, session_id, &jpeg_ids)?;
                queue_finalization_in_tx(db, session_id)?;
                recalculate_session_date_range_in_db(db, session_id)?;
                Ok(None)
            })
        })
    }

    /// Inserts a copied image and its blur queue state atomically.
    pub(crate) fn insert_copied_image(
        &self,
        image_row: &Image,
        queue_blur_score: bool,
    ) -> Result<(), SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                insert_image_in_db(db, image_row)?;
                if queue_blur_score && image_row.format.as_deref() == Some("jpeg") {
                    enqueue_in_tx(db, image_row.session_id, &[image_row.id])?;
                }
                queue_finalization_in_tx(db, image_row.session_id)?;
                recalculate_session_date_range_in_db(db, image_row.session_id)
            })
        })
    }

    /// Reassigns an existing image row to `session_id` and updates date ranges
    /// and blur finalization markers atomically.
    pub(crate) fn assign_image_to_session(
        &self,
        session_id: Uuid,
        image_id: Uuid,
    ) -> Result<(), SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let id_str = image_id.to_string();
                let previous_session_id: String = image::table
                    .find(&id_str)
                    .select(image::session_id)
                    .first(db)
                    .optional()?
                    .ok_or(SessionError::ImageNotFound { image_id })?;

                diesel::update(image::table.find(&id_str))
                    .set(image::session_id.eq(session_id.to_string()))
                    .execute(db)?;
                queue_finalization_in_tx(db, session_id)?;
                recalculate_session_date_range_in_db(db, session_id)?;

                if let Some(previous) = Uuid::parse_str(&previous_session_id)
                    .ok()
                    .filter(|previous| *previous != session_id)
                {
                    queue_finalization_in_tx(db, previous)?;
                    match recalculate_session_date_range_in_db(db, previous) {
                        Ok(()) | Err(SessionError::NotFound { .. }) => {}
                        Err(err) => return Err(err),
                    }
                }
                Ok(())
            })
        })
    }

    /// Executes validation, file relocation, DB move, rollback on failure,
    /// and blur finalization under one exclusive store lock so concurrent
    /// image listings never observe an in-flight move.
    pub(crate) fn move_image_locked<E, T>(
        &self,
        image_id: Uuid,
        target_session_id: Uuid,
        validate: impl FnOnce(&Image, &Session, &Session) -> Result<(), E>,
        relocate: impl FnOnce(&Image, &Session, &Session) -> Result<(PathBuf, T), E>,
        rollback: impl FnOnce(&Image, &std::path::Path, SessionError) -> E,
        on_committed: impl FnOnce(&Image, &Session, T),
    ) -> Result<Uuid, E>
    where
        E: From<SessionError>,
    {
        self.with_db_raw(|db| {
            let img = get_image_in_db(db, image_id)?;
            let source = get_session_in_db(db, img.session_id)?;
            let target = get_session_in_db(db, target_session_id)?;
            validate(&img, &source, &target)?;
            let (new_path, state) = relocate(&img, &source, &target)?;
            let stored_path = dunce::canonicalize(&new_path).unwrap_or_else(|_| new_path.clone());
            let new_path_string = stored_path.display().to_string();
            if let Err(err) =
                move_image_row_in_db(db, image_id, target_session_id, &new_path_string)
            {
                return Err(rollback(&img, &new_path, err));
            }
            on_committed(&img, &source, state);
            finalize_blur_after_change_in_db(db, source.id);
            finalize_blur_after_change_in_db(db, target_session_id);
            Ok(source.id)
        })
        .map_err(E::from)?
    }

    /// Moves an image row to `target_session_id` with `new_file_path` and
    /// updates pairing, date ranges, and finalization markers atomically.
    #[cfg(test)]
    pub(crate) fn move_image_row(
        &self,
        image_id: Uuid,
        target_session_id: Uuid,
        new_file_path: &str,
    ) -> Result<(), SessionError> {
        self.with_db(|db| move_image_row_in_db(db, image_id, target_session_id, new_file_path))
    }

    /// Deletes one image row, unlinks any sibling, recalculates the session
    /// date range, and marks the session for blur finalization atomically,
    /// returning the deleted [`Image`] record.
    pub(crate) fn delete_image_row(&self, image_id: Uuid) -> Result<Image, SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                let img = get_image_in_db(db, image_id)?;
                diesel::delete(image::table.find(image_id.to_string())).execute(db)?;
                if let Some(sibling_id) = img.raw_sibling_id {
                    unlink_sibling_in_db(db, sibling_id)?;
                }
                recalculate_session_date_range_in_db(db, img.session_id)?;
                queue_finalization_in_tx(db, img.session_id)?;
                Ok(img)
            })
        })
    }

    /// Recomputes `date_start` / `date_end` for `session_id` from its images.
    pub(crate) fn recalculate_session_date_range(
        &self,
        session_id: Uuid,
    ) -> Result<(), SessionError> {
        self.with_db(|db| recalculate_session_date_range_in_db(db, session_id))
    }

    /// Lists `(image_id, content_hash)` pairs for project-wide duplicate detection.
    pub(crate) fn known_hashes_for_project(
        &self,
        project_id: Uuid,
    ) -> Result<Vec<(String, ContentHash)>, SessionError> {
        self.with_db(|db| {
            let rows: Vec<(String, Option<String>)> = image::table
                .inner_join(session::table)
                .filter(session::project_id.eq(project_id.to_string()))
                .filter(image::content_hash.is_not_null())
                .filter(image::content_hash.ne(""))
                .order(image::id.asc())
                .select((image::id, image::content_hash))
                .load(db)?;
            Ok(rows
                .into_iter()
                .filter_map(|(id, hash)| hash.map(|h| (id, ContentHash(h))))
                .collect())
        })
    }

    /// Unpaired JPEG/DNG images of `session_id` as `(id, format, name)`.
    pub(crate) fn unpaired_images_for_session(
        &self,
        session_id: Uuid,
    ) -> Result<Vec<(Uuid, ImageFormat, String)>, SessionError> {
        self.with_db(|db| {
            let rows: Vec<(String, Option<String>, Option<String>, String)> = image::table
                .filter(image::session_id.eq(session_id.to_string()))
                .filter(image::raw_sibling_id.is_null())
                .filter(image::format.eq_any(["jpeg", "dng"]))
                .select((
                    image::id,
                    image::format,
                    image::source_path,
                    image::file_path,
                ))
                .load(db)?;
            Ok(rows
                .into_iter()
                .filter_map(|(raw_id, raw_format, source_path, file_path)| {
                    let id = Uuid::parse_str(&raw_id).ok()?;
                    let format = match raw_format.as_deref() {
                        Some("jpeg") => ImageFormat::Jpeg,
                        Some("dng") => ImageFormat::Dng,
                        _ => return None,
                    };
                    Some((id, format, source_path.unwrap_or(file_path)))
                })
                .collect())
        })
    }

    /// Re-derives `is_blurry` for every scored image in `session_id` atomically.
    #[cfg(test)]
    pub(crate) fn reclassify_session_blur(
        &self,
        session_id: Uuid,
        classify: impl Fn(f64, &SessionBlurStats) -> bool,
    ) -> Result<(), SessionError> {
        self.with_db(|db| {
            db.immediate_transaction(|db| {
                reclassify_session_blur_with_in_db(db, session_id, classify)
            })
        })
    }

    /// Refreshes paired scores and classification after a committed change,
    /// leaving the durable marker intact if finalization fails.
    pub(crate) fn finalize_blur_after_change(&self, session_id: Uuid) {
        if let Err(err) = self.finalize_blur_session(session_id) {
            eprintln!("warning: could not finalize session blur state: {err}");
        }
    }

    /// Helper for callers that need to compute `T` under `SessionStore`'s lock.
    fn with_db_raw<T>(
        &self,
        operation: impl FnOnce(&mut SqliteConnection) -> T,
    ) -> Result<T, SessionError> {
        self.with_db(|db| Ok(operation(db)))
    }

    #[cfg(test)]
    pub(crate) fn link_sibling(
        &self,
        sibling_id: Uuid,
        partner_id: Uuid,
    ) -> Result<(), SessionError> {
        self.with_db(|db| link_sibling_in_db(db, sibling_id, partner_id))
    }

    #[cfg(test)]
    pub(crate) fn disable_foreign_keys(&self) -> Result<(), SessionError> {
        use diesel::connection::SimpleConnection;
        self.with_db(|db| {
            db.batch_execute("PRAGMA foreign_keys = OFF;")?;
            Ok(())
        })
    }
}

fn finalize_blur_after_change_in_db(db: &mut SqliteConnection, session_id: Uuid) {
    if let Err(err) = finalize_blur_session_in_db(db, session_id) {
        eprintln!("warning: could not finalize session blur state: {err}");
    }
}

fn get_image_in_db(db: &mut SqliteConnection, image_id: Uuid) -> Result<Image, SessionError> {
    image::table
        .find(image_id.to_string())
        .select(StoredImage::as_select())
        .first(db)
        .optional()?
        .ok_or(SessionError::ImageNotFound { image_id })?
        .into_model()
}

fn insert_image_in_db(db: &mut SqliteConnection, image_row: &Image) -> Result<(), SessionError> {
    diesel::insert_into(image::table)
        .values(NewImage::from_model(image_row))
        .execute(db)?;
    Ok(())
}

fn link_sibling_in_db(
    db: &mut SqliteConnection,
    sibling_id: Uuid,
    image_id: Uuid,
) -> Result<(), SessionError> {
    let sibling_str = sibling_id.to_string();
    let existing_format: Option<Option<String>> = image::table
        .filter(image::id.eq(&sibling_str))
        .filter(image::raw_sibling_id.is_null())
        .select(image::format)
        .first(db)
        .optional()?;
    let Some(format) = existing_format else {
        return Err(SessionError::Storage(format!(
            "could not link sibling '{sibling_id}': it no longer exists or is already paired"
        )));
    };
    let image_str = image_id.to_string();
    let changed = if format.as_deref() == Some("dng") {
        diesel::update(
            image::table
                .filter(image::id.eq(&sibling_str))
                .filter(image::raw_sibling_id.is_null()),
        )
        .set((
            image::raw_sibling_id.eq(Some(&image_str)),
            image::analysis_ready.eq(Some(1_i64)),
        ))
        .execute(db)?
    } else {
        diesel::update(
            image::table
                .filter(image::id.eq(&sibling_str))
                .filter(image::raw_sibling_id.is_null()),
        )
        .set(image::raw_sibling_id.eq(Some(&image_str)))
        .execute(db)?
    };
    if changed != 1 {
        return Err(SessionError::Storage(format!(
            "could not link sibling '{sibling_id}': it no longer exists or is already paired"
        )));
    }
    Ok(())
}

#[derive(Queryable)]
struct SiblingState {
    format: Option<String>,
    analysis_ready: Option<i64>,
    blur_score: Option<f64>,
    is_blurry: Option<i64>,
}

fn unlink_sibling_in_db(db: &mut SqliteConnection, sibling_id: Uuid) -> Result<(), SessionError> {
    let sibling_str = sibling_id.to_string();
    let existing = image::table
        .find(&sibling_str)
        .select((
            image::format,
            image::analysis_ready,
            image::blur_score,
            image::is_blurry,
        ))
        .first::<SiblingState>(db)
        .optional()?;
    if let Some(state) = existing {
        let next_ready = if state.format.as_deref() == Some("dng") {
            Some(0_i64)
        } else {
            state.analysis_ready
        };
        let next_blurry = state.blur_score.and(state.is_blurry);
        diesel::update(image::table.find(&sibling_str))
            .set((
                image::raw_sibling_id.eq(None::<String>),
                image::analysis_ready.eq(next_ready),
                image::is_blurry.eq(next_blurry),
            ))
            .execute(db)?;
    }
    Ok(())
}

fn move_image_row_in_db(
    db: &mut SqliteConnection,
    image_id: Uuid,
    target_session_id: Uuid,
    new_file_path: &str,
) -> Result<(), SessionError> {
    let img = get_image_in_db(db, image_id)?;
    db.immediate_transaction(|db| {
        let next_ready = if img.format.as_deref() == Some("dng") {
            Some(0_i64)
        } else {
            img.analysis_ready.map(i64::from)
        };
        let next_blurry = img.blur_score.and(img.is_blurry.map(i64::from));
        diesel::update(image::table.find(image_id.to_string()))
            .set((
                image::session_id.eq(target_session_id.to_string()),
                image::file_path.eq(new_file_path),
                image::raw_sibling_id.eq(None::<String>),
                image::analysis_ready.eq(next_ready),
                image::is_blurry.eq(next_blurry),
            ))
            .execute(db)?;
        if let Some(sibling_id) = img.raw_sibling_id {
            unlink_sibling_in_db(db, sibling_id)?;
        }
        recalculate_session_date_range_in_db(db, img.session_id)?;
        queue_finalization_in_tx(db, img.session_id)?;
        recalculate_session_date_range_in_db(db, target_session_id)?;
        queue_finalization_in_tx(db, target_session_id)?;
        Ok(())
    })
}

fn recalculate_session_date_range_in_db(
    db: &mut SqliteConnection,
    session_id: Uuid,
) -> Result<(), SessionError> {
    let session_str = session_id.to_string();
    let exists = session::table
        .find(&session_str)
        .select(session::id)
        .first::<String>(db)
        .optional()?
        .is_some();
    if !exists {
        return Err(SessionError::NotFound { session_id });
    }

    let images: Vec<Image> = image::table
        .filter(image::session_id.eq(&session_str))
        .order(image::file_path.asc())
        .select(StoredImage::as_select())
        .load(db)?
        .into_iter()
        .map(StoredImage::into_model)
        .collect::<Result<_, _>>()?;

    let range = compute_date_range(&images);

    diesel::update(session::table.find(&session_str))
        .set(SessionDateRangeChangeset {
            date_start: range.map(|(start, _)| naive_to_db(start)),
            date_end: range.map(|(_, end)| naive_to_db(end)),
            updated_at: Utc::now().to_rfc3339(),
        })
        .execute(db)?;
    Ok(())
}
