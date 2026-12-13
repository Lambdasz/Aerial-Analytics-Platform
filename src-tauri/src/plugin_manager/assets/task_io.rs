//! Runs an asset download as a `PluginAssetDownload` background task.

use std::time::{Duration, Instant};

use super::super::models::PluginAsset;
use super::download_io::{download_missing_assets, DownloadOutcome};
use crate::models::background_task::{TaskKind, TaskSnapshot, TaskState};
use crate::services::background_tasks::BackgroundTasks;

/// How often progress is pushed to the UI while bytes arrive.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// Starts downloading a plugin's missing assets on a worker thread.
///
/// The task's `done`/`total` count bytes, `session_id` is
/// `plugin-assets:<id>` (so one plugin downloads once at a time) and
/// `session_name` is the plugin's name. `notify` receives every snapshot the
/// UI should see. Returns the started task, or `None` when a download for
/// this plugin is already running.
pub fn start_download_task(
    tasks: BackgroundTasks,
    plugin_id: String,
    plugin_name: String,
    assets: Vec<PluginAsset>,
    notify: impl Fn(&TaskSnapshot) + Send + 'static,
) -> Option<TaskSnapshot> {
    let total: u64 = assets.iter().map(|asset| asset.size_bytes).sum();
    let started = tasks.try_start(
        TaskKind::PluginAssetDownload,
        &plugin_name,
        &format!("plugin-assets:{plugin_id}"),
        &plugin_name,
        usize::try_from(total).unwrap_or(usize::MAX),
        0,
    )?;
    let first = started.snapshot.clone();
    notify(&first);
    std::thread::spawn(move || {
        let task_id = started.snapshot.id.clone();
        let mut last_push = Instant::now();
        let outcome =
            download_missing_assets(&plugin_id, &assets, &started.cancel, |done, total| {
                let finished = done == total;
                if !finished && last_push.elapsed() < PROGRESS_EVERY {
                    return;
                }
                last_push = Instant::now();
                if let Some(snapshot) = tasks.update(&task_id, |snapshot| {
                    snapshot.done = usize::try_from(done).unwrap_or(usize::MAX);
                    snapshot.total = usize::try_from(total).unwrap_or(usize::MAX);
                }) {
                    notify(&snapshot);
                }
            });
        let finished = match outcome {
            Ok(DownloadOutcome::Done { .. }) => tasks.finish(&task_id, TaskState::Done, None),
            Ok(DownloadOutcome::Cancelled) => tasks.finish(&task_id, TaskState::Cancelled, None),
            Err(error) => tasks.finish(&task_id, TaskState::Failed, Some(error)),
        };
        if let Some(snapshot) = finished {
            notify(&snapshot);
        }
    });
    Some(first)
}
