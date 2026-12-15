//! Background blur scoring (Module 1).
//!
//! `score_pending` drains a session's [`super::blur_queue`] using a bounded
//! Rayon parallel iterator over `BlurQueueStore`. It has no Tauri types: the
//! command layer wraps it with a task registry and events, and tests call it
//! directly (like `warm_imported_thumbnails`).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use rayon::prelude::*;
use uuid::Uuid;

use super::blur_detection::{self, ImageScores};
use super::blur_queue::{BlurQueueStore, PendingImage};
use super::error::SessionError;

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

/// Reason a parallel worker stopped early during `par_iter().try_for_each`.
enum WorkerStop {
    Cancelled,
    Failed(SessionError),
}

fn worker_count(total: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    cores.min(MAX_BLUR_WORKERS).min(total).max(1)
}

/// Reads and decodes one library copy before passing its pixels to the scorer.
/// Read and decode failures are logged and yield empty scores.
fn blur_score_for_copy(path: &Path) -> ImageScores {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    std::fs::read(path)
        .map_err(|err| format!("read '{name}' for blur scoring: {err}"))
        .and_then(|bytes| {
            // `load_from_memory` was never given a path, so `err` cannot
            // carry one — safe to log as-is.
            image::load_from_memory(&bytes)
                .map_err(|err| format!("decode '{name}' for blur scoring: {err}"))
        })
        .map(|decoded| blur_detection::score_decoded_image(&decoded))
        .unwrap_or_else(|reason| {
            eprintln!("warning: could not {reason}");
            ImageScores::default()
        })
}

/// Runs `scorer` inside `catch_unwind` so a panic on one image degrades to an
/// unscorable result instead of poisoning the worker pool.
fn score_safely<S>(path: &Path, scorer: &S) -> ImageScores
where
    S: Fn(&Path) -> ImageScores + Sync,
{
    catch_unwind(AssertUnwindSafe(|| scorer(path))).unwrap_or_else(|_| {
        eprintln!("warning: blur scoring panicked; treating the image as unscorable");
        ImageScores::default()
    })
}

/// Scores every queued image of `session_id`, a few at a time, via a bounded
/// Rayon worker pool.
///
/// Each worker decodes and scores one image outside the database lock, then
/// commits its score and dequeue through `store`. `cancel` is checked before
/// every image; an image already being decoded finishes. After the workers
/// stop (cancelled or not), the session's `is_blurry` flags are re-derived
/// once from the scores stored so far.
///
/// `on_update` runs on Rayon worker threads after each finished image.
///
/// # Errors
///
/// [`SessionError`] when the queue cannot be read, a score cannot be stored,
/// or the database lock is poisoned. Images that cannot be scored are not an
/// error: they are counted in [`BlurSummary::unscorable`] and dequeued.
pub(crate) fn score_pending<Q, F>(
    store: &Q,
    session_id: Uuid,
    cancel: &AtomicBool,
    on_update: F,
) -> Result<BlurSummary, SessionError>
where
    Q: BlurQueueStore + Sync,
    F: Fn(BlurProgress) + Sync,
{
    score_pending_with(store, session_id, cancel, blur_score_for_copy, on_update)
}

/// `score_pending` with the scoring function supplied, so a test can inject a
/// deterministic or panicking scorer.
///
/// A panic inside `scorer` is caught per image and counts as an unscorable
/// image: without that it would unwind out of the worker scope and leave the
/// caller's task registered as running forever. (Release builds use
/// `panic = "abort"`, where a panic ends the process regardless.)
pub(crate) fn score_pending_with<Q, S, F>(
    store: &Q,
    session_id: Uuid,
    cancel: &AtomicBool,
    scorer: S,
    on_update: F,
) -> Result<BlurSummary, SessionError>
where
    Q: BlurQueueStore + Sync,
    S: Fn(&Path) -> ImageScores + Sync,
    F: Fn(BlurProgress) + Sync,
{
    let work: Vec<PendingImage> = store.prepare_pending(session_id)?;
    let total = work.len();
    let done = AtomicUsize::new(0);
    let unscorable = AtomicUsize::new(0);

    let run_result = if work.is_empty() {
        Ok(())
    } else {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(worker_count(total))
            .build()
            .map_err(|err| {
                SessionError::Storage(format!("could not build blur worker pool: {err}"))
            })?;
        pool.install(|| {
            work.par_iter().try_for_each(|item| {
                if cancel.load(Ordering::Relaxed) {
                    return Err(WorkerStop::Cancelled);
                }
                let scores = score_safely(&item.path, &scorer);
                store
                    .record_image_scores(item.image_id, scores)
                    .map_err(WorkerStop::Failed)?;
                let unscorable_now = if scores.blur.is_none() {
                    unscorable.fetch_add(1, Ordering::Relaxed) + 1
                } else {
                    unscorable.load(Ordering::Relaxed)
                };
                let finished = done.fetch_add(1, Ordering::Relaxed) + 1;
                on_update(BlurProgress {
                    done: finished,
                    total,
                    unscorable: unscorable_now,
                    current: item
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned()),
                });
                Ok(())
            })
        })
    };

    // Finalization is durable and atomic. Keep its marker on any failure so
    // startup or an explicit retry can run it again without rescoring images.
    store.finalize_session(session_id)?;

    match run_result {
        Err(WorkerStop::Failed(err)) => Err(err),
        Ok(()) | Err(WorkerStop::Cancelled) => {
            let completed = done.load(Ordering::Relaxed);
            Ok(BlurSummary {
                cancelled: cancel.load(Ordering::Relaxed) && completed < total,
                done: completed,
                total,
                unscorable: unscorable.load(Ordering::Relaxed),
            })
        }
    }
}

#[cfg(test)]
mod tests;
