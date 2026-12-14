//! Background blur scoring (Module 1).
//!
//! `score_pending` drains a session's [`super::blur_queue`] on a few worker
//! threads. It has no Tauri types: the command layer wraps it with a task
//! registry and events, and tests call it directly (like
//! `warm_imported_thumbnails`).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use rusqlite::Connection;
use uuid::Uuid;

use super::blur_detection;
use super::blur_queue::{self, PendingImage};
use super::error::SessionError;
use super::lock_db;

/// Upper bound on concurrent scoring threads.
///
/// Scoring decodes a full-resolution frame (~60–100 MB for a 20 MP JPEG), so
/// the cap bounds memory as well as CPU use. The decode is the dominant
/// cost, which is why it runs outside the database lock.
const MAX_BLUR_WORKERS: usize = 4;

/// Progress after one image finished, as reported to `on_update`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BlurProgress {
    /// Images finished so far (scored or found unscorable).
    pub done: usize,
    /// Images this run set out to score.
    pub total: usize,
    /// Finished images that produced no score (too small or undecodable).
    pub unscorable: usize,
    /// File name of the image that just finished.
    pub current: Option<String>,
}

/// How a `score_pending` run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BlurSummary {
    /// `true` when the run stopped because `cancel` was set. Unfinished
    /// images stay queued and resume on the next launch.
    pub cancelled: bool,
    pub done: usize,
    pub total: usize,
    pub unscorable: usize,
}

fn worker_count(total: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    cores.min(MAX_BLUR_WORKERS).min(total).max(1)
}

/// Reads and decodes one library copy before passing its pixels to the scorer.
/// Read and decode failures are logged and yield empty scores.
fn blur_score_for_copy(path: &Path) -> blur_detection::ImageScores {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!("warning: could not read '{name}' for blur scoring: {err}");
            return blur_detection::ImageScores::default();
        }
    };
    let decoded = match image::load_from_memory(&bytes) {
        Ok(decoded) => decoded,
        Err(err) => {
            // `load_from_memory` was never given a path, so `err` cannot
            // carry one — safe to log as-is.
            eprintln!("warning: could not decode '{name}' for blur scoring: {err}");
            return blur_detection::ImageScores::default();
        }
    };
    blur_detection::score_decoded_image(&decoded)
}

/// Scores every queued image of `session_id`, a few at a time.
///
/// Each worker takes the next image, scores it without holding the database
/// lock, then locks only long enough to store the score and dequeue it.
/// `cancel` is checked before every image; an image already being decoded
/// finishes. After the workers stop (cancelled or not), the session's
/// `is_blurry` flags are re-derived once from the scores stored so far.
///
/// `on_update` runs on worker threads after each finished image.
///
/// # Errors
///
/// [`SessionError`] when the queue cannot be read, a score cannot be stored,
/// or the database lock is poisoned. Images that cannot be scored are not an
/// error: they are counted in [`BlurSummary::unscorable`] and dequeued.
pub(crate) fn score_pending(
    db: &Mutex<Connection>,
    session_id: Uuid,
    cancel: &AtomicBool,
    on_update: impl Fn(BlurProgress) + Sync,
) -> Result<BlurSummary, SessionError> {
    score_pending_with(db, session_id, cancel, &blur_score_for_copy, on_update)
}

/// `score_pending` with the scoring function supplied, so a test can make
/// it panic.
///
/// A panic inside `scorer` is caught per image and counts as an unscorable
/// image: without that it would unwind out of the worker scope and leave the
/// caller's task registered as running forever. (Release builds use
/// `panic = "abort"`, where a panic ends the process regardless.)
pub(crate) fn score_pending_with(
    db: &Mutex<Connection>,
    session_id: Uuid,
    cancel: &AtomicBool,
    scorer: &(dyn Fn(&Path) -> blur_detection::ImageScores + Sync),
    on_update: impl Fn(BlurProgress) + Sync,
) -> Result<BlurSummary, SessionError> {
    let work: Vec<PendingImage> = {
        let conn = lock_db(db)?;
        blur_queue::prune_unscorable_for_session(&conn, session_id)?;
        blur_queue::pending_for_session(&conn, session_id)?
    };
    let total = work.len();
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let unscorable = AtomicUsize::new(0);
    let failure: Mutex<Option<SessionError>> = Mutex::new(None);

    std::thread::scope(|scope| {
        for _ in 0..worker_count(total) {
            scope.spawn(|| loop {
                if cancel.load(Ordering::Relaxed) || failure.lock().is_ok_and(|f| f.is_some()) {
                    return;
                }
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = work.get(index) else {
                    return;
                };
                let scores =
                    catch_unwind(AssertUnwindSafe(|| scorer(&item.path))).unwrap_or_else(|_| {
                        eprintln!(
                            "warning: blur scoring panicked; treating the image as unscorable"
                        );
                        blur_detection::ImageScores::default()
                    });
                let score = scores.blur;
                let stored = lock_db(db).and_then(|conn| {
                    // Exposure first: `record_score` dequeues the image.
                    blur_queue::record_exposure(&conn, item.image_id, scores.exposure)?;
                    blur_queue::record_score(&conn, item.image_id, score)
                });
                if let Err(err) = stored {
                    if let Ok(mut slot) = failure.lock() {
                        slot.get_or_insert(err);
                    }
                    return;
                }
                if score.is_none() {
                    unscorable.fetch_add(1, Ordering::Relaxed);
                }
                let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
                on_update(BlurProgress {
                    done: finished,
                    total,
                    unscorable: unscorable.load(Ordering::Relaxed),
                    current: item
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned()),
                });
            });
        }
    });

    // Finalization is durable and atomic. Keep its marker on any failure so
    // startup or an explicit retry can run it again without rescoring images.
    lock_db(db).and_then(|conn| blur_queue::finalize_session(&conn, session_id))?;

    if let Some(err) = failure.into_inner().ok().flatten() {
        return Err(err);
    }

    Ok(BlurSummary {
        cancelled: cancel.load(Ordering::Relaxed) && done.load(Ordering::Relaxed) < total,
        done: done.load(Ordering::Relaxed),
        total,
        unscorable: unscorable.load(Ordering::Relaxed),
    })
}

#[cfg(test)]
mod tests;
