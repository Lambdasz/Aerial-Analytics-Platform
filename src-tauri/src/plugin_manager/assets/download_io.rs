//! Imperative shell of plugin assets: where they are stored, what is on disk,
//! and the HTTP download itself.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use sha2::{Digest, Sha256};

use super::super::models::PluginAsset;
use super::core::{
    asset_file, plan_statuses, plugin_asset_dir, verify_download, AssetStatusDto, ASSETS_ENV,
};

static ASSET_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Records `<app-data-dir>/plugin_assets` once at startup.
pub fn init_asset_root(root: PathBuf) {
    let _ = ASSET_ROOT.set(root);
}

/// The asset root recorded by [`init_asset_root`], if any.
pub fn asset_root() -> Option<&'static Path> {
    ASSET_ROOT.get().map(PathBuf::as_path)
}

/// Tells a plugin process where its assets are (`AAP_PLUGIN_ASSETS_DIR`).
///
/// Set even when the folder does not exist yet, so a plugin's health check
/// can name the path it looked at.
pub fn apply_assets_env(command: &mut tokio::process::Command, plugin_id: &str) {
    if let Some(root) = asset_root() {
        command.env(ASSETS_ENV, plugin_asset_dir(root, plugin_id));
    }
}

/// What is on disk for each of a plugin's assets.
pub fn asset_statuses(plugin_id: &str, assets: &[PluginAsset]) -> Vec<AssetStatusDto> {
    plan_statuses(assets, |asset| {
        let root = asset_root()?;
        std::fs::metadata(asset_file(root, plugin_id, asset))
            .ok()
            .filter(|meta| meta.is_file())
            .map(|meta| meta.len())
    })
}

/// How a download pass ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadOutcome {
    /// Every missing asset is now on disk and verified.
    Done {
        /// Number of files downloaded.
        files: usize,
    },
    /// The user cancelled; the partial file was removed.
    Cancelled,
}

/// Downloads every missing asset of a plugin over HTTPS.
///
/// Each file is fetched from its `url`, then from each of its `mirrors` if
/// that fails. A download that stops part-way (lost connection, cancel,
/// app closed) leaves `<file>.part` behind, and the next attempt continues
/// from it with an HTTP `Range` request instead of starting over.
///
/// `progress(done_bytes, total_bytes)` is called as data arrives, over all
/// missing files together. `cancel` is checked between chunks.
///
/// # Errors
/// A message naming the file when the asset root is not set, every source
/// fails, the server sends more bytes than declared, or the size or SHA-256
/// of the result does not match. A file that fails its check is deleted;
/// after a transfer error the partial file stays, to be resumed.
pub fn download_missing_assets(
    plugin_id: &str,
    assets: &[PluginAsset],
    cancel: &AtomicBool,
    progress: impl FnMut(u64, u64),
) -> Result<DownloadOutcome, String> {
    let root = asset_root().ok_or("the plugin asset folder is not set up")?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        // A model is hundreds of MB: no limit on the whole body, only on a
        // stalled connection (no data for a minute), so a slow link still
        // finishes and a dead one fails instead of hanging.
        .timeout_recv_body(None)
        .timeout_per_read(Some(Duration::from_secs(60)))
        .build()
        .into();
    let fetch = |url: &str, offset: u64| -> Result<Fetched, String> {
        let mut request = agent.get(url);
        if offset > 0 {
            request = request.header("Range", &format!("bytes={offset}-"));
        }
        let response = request.call().map_err(|err| format!("{url}: {err}"))?;
        // 206 continues the partial file; a 200 sends the whole file again.
        let resumed = response.status().as_u16() == 206;
        Ok(Fetched {
            reader: Box::new(response.into_body().into_reader()),
            resumed,
        })
    };
    download_with(root, plugin_id, assets, cancel, fetch, progress)
}

/// An open download stream.
pub(super) struct Fetched {
    pub reader: Box<dyn Read>,
    /// The server honoured the `Range` request and sends only the rest.
    pub resumed: bool,
}

/// How one attempt at one file ended badly.
enum Failure {
    /// The transfer broke off; the partial file is kept for a retry.
    Transfer(String),
    /// What arrived is wrong; the partial file is deleted.
    Corrupt(String),
}

/// [`download_missing_assets`] with the HTTP fetch passed in, so tests can
/// serve bytes from memory. `fetch(url, offset)` opens `url` from byte
/// `offset` (0 for the whole file).
pub(super) fn download_with(
    root: &Path,
    plugin_id: &str,
    assets: &[PluginAsset],
    cancel: &AtomicBool,
    fetch: impl Fn(&str, u64) -> Result<Fetched, String>,
    mut progress: impl FnMut(u64, u64),
) -> Result<DownloadOutcome, String> {
    let missing: Vec<&PluginAsset> = assets
        .iter()
        .filter(|asset| {
            std::fs::metadata(asset_file(root, plugin_id, asset))
                .map(|meta| meta.len() != asset.size_bytes)
                .unwrap_or(true)
        })
        .collect();
    let total: u64 = missing.iter().map(|asset| asset.size_bytes).sum();
    let mut done = 0u64;
    progress(done, total);
    for asset in &missing {
        let target = asset_file(root, plugin_id, asset);
        let part = part_path(&target);
        let mut errors = Vec::new();
        let mut finished = false;
        for url in std::iter::once(&asset.url).chain(&asset.mirrors) {
            match download_one(asset, url, &target, &part, cancel, &fetch, |bytes| {
                progress(done + bytes, total);
            }) {
                Ok(true) => {
                    finished = true;
                    break;
                }
                Ok(false) => return Ok(DownloadOutcome::Cancelled),
                Err(Failure::Transfer(err)) => errors.push(err),
                Err(Failure::Corrupt(err)) => {
                    let _ = std::fs::remove_file(&part);
                    return Err(err);
                }
            }
        }
        if !finished {
            return Err(errors.join("; "));
        }
        done += asset.size_bytes;
    }
    Ok(DownloadOutcome::Done {
        files: missing.len(),
    })
}

/// `<file>.part`, where a download is written before it is verified.
fn part_path(target: &Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    target.with_file_name(name)
}

/// Hashes the bytes already in `part` (after cutting it to at most `limit`),
/// so a resumed download checks the whole file. Returns the byte count.
fn hash_existing(part: &Path, limit: u64, hasher: &mut Sha256) -> std::io::Result<u64> {
    let file = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(part)
    {
        Ok(file) => file,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(err) => return Err(err),
    };
    if file.metadata()?.len() > limit {
        file.set_len(0)?;
        return Ok(0);
    }
    let mut reader = std::io::BufReader::new(file);
    let mut buffer = vec![0u8; 256 * 1024];
    let mut bytes = 0u64;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            return Ok(bytes);
        }
        hasher.update(&buffer[..read]);
        bytes += read as u64;
    }
}

/// Streams one asset from `url` into `part` (continuing what is already
/// there), verifies it and moves it to `target`. Returns `Ok(false)` when
/// cancelled; the partial file then stays for a later resume.
fn download_one(
    asset: &PluginAsset,
    url: &str,
    target: &Path,
    part: &Path,
    cancel: &AtomicBool,
    fetch: &impl Fn(&str, u64) -> Result<Fetched, String>,
    mut progress: impl FnMut(u64),
) -> Result<bool, Failure> {
    let transfer = |err: std::io::Error| Failure::Transfer(format!("{}: {err}", asset.path));
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(transfer)?;
    }
    let mut hasher = Sha256::new();
    let mut bytes = hash_existing(part, asset.size_bytes, &mut hasher).map_err(transfer)?;
    progress(bytes);
    if bytes < asset.size_bytes {
        let fetched = fetch(url, bytes).map_err(Failure::Transfer)?;
        if bytes > 0 && !fetched.resumed {
            // The server ignored the range and sends everything: start over.
            hasher = Sha256::new();
            bytes = 0;
            progress(0);
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(bytes > 0)
            .write(true)
            .truncate(bytes == 0)
            .open(part)
            .map_err(transfer)?;
        let mut reader = fetched.reader;
        let mut buffer = vec![0u8; 256 * 1024];
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = file.sync_all();
                return Ok(false);
            }
            let read = reader.read(&mut buffer).map_err(transfer)?;
            if read == 0 {
                break;
            }
            bytes += read as u64;
            if bytes > asset.size_bytes {
                return Err(Failure::Corrupt(format!(
                    "{}: the server sent more than the declared {} bytes",
                    asset.path, asset.size_bytes
                )));
            }
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read]).map_err(transfer)?;
            progress(bytes);
        }
        file.sync_all().map_err(transfer)?;
    }
    if bytes < asset.size_bytes {
        return Err(Failure::Transfer(format!(
            "{}: the connection closed after {bytes} of {} bytes",
            asset.path, asset.size_bytes
        )));
    }
    let digest: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    verify_download(asset, bytes, &digest).map_err(Failure::Corrupt)?;
    std::fs::rename(part, target).map_err(transfer)?;
    Ok(true)
}
