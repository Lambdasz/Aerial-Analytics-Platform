//! Pure core of plugin assets: contract checks, paths, planning and the
//! integrity check of a finished download. No I/O.

use std::path::{Path, PathBuf};

use serde::Serialize;

use super::super::models::PluginAsset;
use super::super::registry::is_safe_relative_path;

/// Environment variable naming a plugin's asset folder.
pub const ASSETS_ENV: &str = "AAP_PLUGIN_ASSETS_DIR";

/// One asset as the UI shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetStatusDto {
    /// Path of the file inside the plugin folder.
    pub path: String,
    /// Address the file is downloaded from.
    pub url: String,
    /// Host part of `url`, shown in the download confirmation.
    pub host: String,
    /// Size in bytes.
    pub size_bytes: u64,
    /// Free-text description.
    pub description: Option<String>,
    /// Whether the file is in the asset folder with the declared size.
    pub present: bool,
}

/// Checks the `assets:` section of a contract.
///
/// Each `path` is relative without `..`, unique, and not `plugin.yaml`; each
/// `url` and every mirror are `https` with a host; `sha256` is 64 lower-case hex digits;
/// `size_bytes` is positive.
///
/// # Purity
/// Pure validator.
pub fn validate_assets(assets: &[PluginAsset]) -> Result<(), String> {
    for (index, asset) in assets.iter().enumerate() {
        let at = |message: &str| format!("asset {index} ('{}'): {message}", asset.path);
        if asset.path.trim().is_empty()
            || !is_safe_relative_path(&asset.path)
            || asset.path.ends_with('/')
        {
            return Err(at("path must be a relative file path without '..'"));
        }
        if asset.path == "plugin.yaml" {
            return Err(at("path cannot replace plugin.yaml"));
        }
        if assets[..index].iter().any(|other| other.path == asset.path) {
            return Err(at("path is listed twice"));
        }
        if url_host(&asset.url).is_none() {
            return Err(at("url must start with https:// and name a host"));
        }
        if asset
            .mirrors
            .iter()
            .any(|mirror| url_host(mirror).is_none())
        {
            return Err(at("every mirror must start with https:// and name a host"));
        }
        let hex = asset.sha256.len() == 64
            && asset
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !hex {
            return Err(at("sha256 must be 64 lower-case hex digits"));
        }
        if asset.size_bytes == 0 {
            return Err(at("size_bytes must be positive"));
        }
    }
    Ok(())
}

/// The host of an `https://` URL, or `None` for any other scheme or no host.
///
/// # Purity
/// Pure string inspection.
pub fn url_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    // Drop credentials and port; keep a bracketed IPv6 address whole.
    let host_port = authority.rsplit('@').next().unwrap_or("");
    let host = if host_port.starts_with('[') {
        host_port.split(']').next().map(|h| format!("{h}]"))?
    } else {
        host_port.split(':').next().unwrap_or("").to_string()
    };
    (!host.is_empty() && host != "]").then_some(host.to_ascii_lowercase())
}

/// The folder holding one plugin's assets.
///
/// # Purity
/// Pure path join.
pub fn plugin_asset_dir(root: &Path, plugin_id: &str) -> PathBuf {
    root.join(plugin_id)
}

/// Where one asset is stored.
///
/// # Purity
/// Pure path join (the path was checked by [`validate_assets`]).
pub fn asset_file(root: &Path, plugin_id: &str, asset: &PluginAsset) -> PathBuf {
    plugin_asset_dir(root, plugin_id).join(&asset.path)
}

/// Builds the UI view of each asset from `size_on_disk` (the size of the
/// stored file, or `None` when it is missing).
///
/// # Purity
/// Pure given `size_on_disk`.
pub fn plan_statuses(
    assets: &[PluginAsset],
    size_on_disk: impl Fn(&PluginAsset) -> Option<u64>,
) -> Vec<AssetStatusDto> {
    assets
        .iter()
        .map(|asset| AssetStatusDto {
            path: asset.path.clone(),
            url: asset.url.clone(),
            host: url_host(&asset.url).unwrap_or_default(),
            size_bytes: asset.size_bytes,
            description: asset.description.clone(),
            present: size_on_disk(asset) == Some(asset.size_bytes),
        })
        .collect()
}

/// Checks a finished download against its declaration.
///
/// # Purity
/// Pure comparison.
pub fn verify_download(asset: &PluginAsset, bytes: u64, sha256_hex: &str) -> Result<(), String> {
    if bytes != asset.size_bytes {
        return Err(format!(
            "{}: got {bytes} bytes, expected {}",
            asset.path, asset.size_bytes
        ));
    }
    if sha256_hex != asset.sha256 {
        return Err(format!(
            "{}: SHA-256 {sha256_hex} does not match the expected {}",
            asset.path, asset.sha256
        ));
    }
    Ok(())
}
