//! Where the plugin finds a file it names by a relative path (model weights).
//!
//! The app downloads large files (assets) into a folder of its own and passes
//! it in `AAP_PLUGIN_ASSETS_DIR`; the plugin's install folder may be
//! read-only. A relative path is looked up there first, then next to the
//! plugin (`<exe>/../..`), the layout of a source checkout.

use std::path::{Path, PathBuf};

/// Environment variable naming the app's asset folder for this plugin.
pub const ASSETS_ENV: &str = "AAP_PLUGIN_ASSETS_DIR";

/// Resolves `relative` against the asset folder, then the plugin folder.
///
/// An absolute path is returned as is. When the file exists in neither
/// place, the path in the asset folder is returned (or, without one, the
/// plugin-folder path), so a "not found" message names where the app would
/// put the download.
///
/// Pure given `is_file`.
pub fn resolve_plugin_file(
    relative: &Path,
    assets_dir: Option<&Path>,
    plugin_root: Option<&Path>,
    is_file: impl Fn(&Path) -> bool,
) -> PathBuf {
    if relative.is_absolute() {
        return relative.to_path_buf();
    }
    let candidates: Vec<PathBuf> = [assets_dir, plugin_root]
        .into_iter()
        .flatten()
        .map(|dir| dir.join(relative))
        .collect();
    candidates
        .iter()
        .find(|path| is_file(path))
        .or_else(|| candidates.first())
        .cloned()
        .unwrap_or_else(|| relative.to_path_buf())
}

/// [`resolve_plugin_file`] with the real environment: `AAP_PLUGIN_ASSETS_DIR`
/// and the plugin folder two levels above the running binary.
pub fn resolve_from_env(relative: &Path) -> PathBuf {
    let assets = std::env::var_os(ASSETS_ENV)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from);
    let root = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent()?.parent().map(Path::to_path_buf));
    resolve_plugin_file(relative, assets.as_deref(), root.as_deref(), Path::is_file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exists<'a>(paths: &'a [&'a str]) -> impl Fn(&Path) -> bool + 'a {
        move |p| paths.iter().any(|q| Path::new(q) == p)
    }

    #[test]
    fn the_asset_folder_wins() {
        let found = resolve_plugin_file(
            Path::new("models/w.onnx"),
            Some(Path::new("/data/assets")),
            Some(Path::new("/opt/plugin")),
            exists(&["/data/assets/models/w.onnx", "/opt/plugin/models/w.onnx"]),
        );
        assert_eq!(found, Path::new("/data/assets/models/w.onnx"));
    }

    #[test]
    fn the_plugin_folder_is_the_fallback() {
        let found = resolve_plugin_file(
            Path::new("models/w.onnx"),
            Some(Path::new("/data/assets")),
            Some(Path::new("/opt/plugin")),
            exists(&["/opt/plugin/models/w.onnx"]),
        );
        assert_eq!(found, Path::new("/opt/plugin/models/w.onnx"));
    }

    #[test]
    fn a_missing_file_names_the_asset_folder() {
        let found = resolve_plugin_file(
            Path::new("models/w.onnx"),
            Some(Path::new("/data/assets")),
            Some(Path::new("/opt/plugin")),
            exists(&[]),
        );
        assert_eq!(found, Path::new("/data/assets/models/w.onnx"));
        let without_assets = resolve_plugin_file(
            Path::new("models/w.onnx"),
            None,
            Some(Path::new("/opt/plugin")),
            exists(&[]),
        );
        assert_eq!(without_assets, Path::new("/opt/plugin/models/w.onnx"));
    }

    #[test]
    fn absolute_paths_are_kept() {
        let found = resolve_plugin_file(
            Path::new("/x/w.onnx"),
            Some(Path::new("/a")),
            None,
            exists(&[]),
        );
        assert_eq!(found, Path::new("/x/w.onnx"));
    }
}
