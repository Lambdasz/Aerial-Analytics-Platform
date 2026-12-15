//! Pending-blur-score queue contract (Module 1).
//!
//! Importing an image no longer scores its blur inline: the row is inserted
//! with `blur_score = NULL` and its id is queued here. A background task
//! (`super::blur_task`) drains the queue through `BlurQueueStore`, backed
//! by Diesel ORM (`super::orm::SessionStore`).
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
//! `super::orm::SessionStore::prune_orphaned_blur`.
//!
//! Only JPEGs are ever queued (`SessionStore::insert_images_and_recalculate`
//! excludes every DNG). A DNG row can still appear from a database written
//! before that exclusion existed;
//! `super::orm::SessionStore::prune_unscorable_blur_for_session` removes
//! those legacy rows before a task counts or scores its work.

use std::path::PathBuf;

use uuid::Uuid;

use super::blur_detection::ImageScores;
use super::error::SessionError;

/// One image waiting for its blur score.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingImage {
    pub image_id: Uuid,
    pub path: PathBuf,
}

/// Persistence boundary for background blur scoring.
///
/// Production code passes [`super::orm::SessionStore`] (Diesel ORM).
pub(crate) trait BlurQueueStore: Sync {
    /// Prunes legacy unscorable entries for `session_id` and returns the
    /// remaining queued JPEGs, oldest first.
    fn prepare_pending(&self, session_id: Uuid) -> Result<Vec<PendingImage>, SessionError>;

    /// Stores `scores` for `image_id`, dequeues it, and marks its current
    /// session for finalization atomically.
    fn record_image_scores(&self, image_id: Uuid, scores: ImageScores) -> Result<(), SessionError>;

    /// Mirrors paired DNG scores/exposure, reclassifies session blur flags,
    /// and clears the durable finalization marker atomically.
    fn finalize_session(&self, session_id: Uuid) -> Result<(), SessionError>;
}

#[cfg(test)]
mod tests;
