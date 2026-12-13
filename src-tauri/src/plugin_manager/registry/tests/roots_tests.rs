use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::super::roots::{
    merge_root_bundles, plan_plugin_roots, plan_state_migration, release_stale_builtin_records,
    PluginRoots, RootCandidates, STATE_FILE,
};
use super::fixtures::{mock_bundle, valid_plugin_yaml};

fn candidates(dev_repo: Option<&str>, resource: Option<&str>) -> RootCandidates {
    RootCandidates {
        dev_repo: dev_repo.map(PathBuf::from),
        resource: resource.map(PathBuf::from),
        legacy: vec![PathBuf::from("plugins"), PathBuf::from("../plugins")],
        user: PathBuf::from("/data/app/plugins"),
    }
}

fn dirs(existing: &[&str]) -> impl Fn(&Path) -> bool {
    let set: HashSet<PathBuf> = existing.iter().map(PathBuf::from).collect();
    move |path: &Path| set.contains(path)
}

#[test]
fn debug_build_prefers_the_repository_folder() {
    let roots = plan_plugin_roots(
        &candidates(Some("/repo/plugins"), Some("/app/res/plugins")),
        dirs(&["/repo/plugins", "/app/res/plugins"]),
    );
    assert_eq!(roots.builtin, Some(PathBuf::from("/repo/plugins")));
    assert_eq!(roots.user, PathBuf::from("/data/app/plugins"));
}

#[test]
fn installed_app_reads_its_resource_folder() {
    let roots = plan_plugin_roots(
        &candidates(None, Some("/app/res/plugins")),
        dirs(&["/app/res/plugins", "plugins"]),
    );
    assert_eq!(roots.builtin, Some(PathBuf::from("/app/res/plugins")));
}

#[test]
fn legacy_folder_is_the_last_resort() {
    let roots = plan_plugin_roots(
        &candidates(Some("/gone/plugins"), Some("/app/res/plugins")),
        dirs(&["../plugins"]),
    );
    assert_eq!(roots.builtin, Some(PathBuf::from("../plugins")));

    let none = plan_plugin_roots(&candidates(None, None), dirs(&[]));
    assert_eq!(none.builtin, None);
    assert_eq!(
        none.state_file(),
        PathBuf::from("/data/app/plugins").join(STATE_FILE)
    );
}

#[test]
fn legacy_state_is_copied_only_when_the_user_folder_has_none() {
    let roots = PluginRoots {
        builtin: Some(PathBuf::from("/repo/plugins")),
        user: PathBuf::from("/data/app/plugins"),
    };
    let legacy = PathBuf::from("/repo/plugins").join(STATE_FILE);
    let target = roots.state_file();
    let legacy_str = legacy.to_str().unwrap();
    let target_str = target.to_str().unwrap();

    assert_eq!(
        plan_state_migration(&roots, |p| p == legacy),
        Some((legacy.clone(), target.clone()))
    );
    let both = [legacy_str, target_str];
    assert_eq!(
        plan_state_migration(&roots, |p| both.iter().any(|s| p == Path::new(s))),
        None
    );
    assert_eq!(plan_state_migration(&roots, |_| false), None);

    let no_builtin = PluginRoots {
        builtin: None,
        ..roots.clone()
    };
    assert_eq!(plan_state_migration(&no_builtin, |_| true), None);
}

#[test]
fn user_bundles_are_marked_user_and_cannot_shadow_builtins() {
    let (merged, warnings) = merge_root_bundles(
        vec![mock_bundle("alpha")],
        vec![mock_bundle("alpha"), mock_bundle("beta")],
        true,
    );
    let ids: Vec<_> = merged
        .iter()
        .map(|b| b.manifest.metadata.id.as_str())
        .collect();
    assert_eq!(ids, ["alpha", "beta"]);
    assert_eq!(merged[0].source, "builtin");
    assert_eq!(merged[1].source, "user");
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("'alpha'"));
}

fn write_plugin(root: &Path, id: &str) {
    let dir = root.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("plugin.yaml"),
        valid_plugin_yaml(
            id,
            "1.0.0",
            "binary",
            "bin/main",
            "single_image",
            "image/jpeg",
        ),
    )
    .unwrap();
}

#[test]
fn registry_reads_both_folders_and_the_user_state() {
    let builtin = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    write_plugin(builtin.path(), "shipped");
    write_plugin(user.path(), "added");
    std::fs::write(
        user.path().join(STATE_FILE),
        "schema_version: 1\nupdated_at: \"2026-01-01T00:00:00Z\"\nplugins:\n  shipped:\n    version: \"1.0.0\"\n    source: builtin\n    enabled: false\n    installed_at: \"2026-01-01T00:00:00Z\"\n",
    )
    .unwrap();

    let registry = crate::init_plugin_registry_from_roots(Some(builtin.path()), user.path());

    let shipped = registry.plugins.get("shipped").expect("built-in plugin");
    assert_eq!(shipped.source, "builtin");
    assert!(!shipped.enabled, "state from the user folder is applied");
    let added = registry.plugins.get("added").expect("installed plugin");
    assert_eq!(added.source, "user");
    assert!(added
        .install_path
        .starts_with(user.path().canonicalize().unwrap()));
}

#[test]
fn same_folder_for_both_roots_reads_it_once() {
    let dir = tempfile::tempdir().unwrap();
    write_plugin(dir.path(), "only");
    let registry = crate::init_plugin_registry_from_roots(Some(dir.path()), dir.path());
    assert_eq!(registry.plugins.len(), 1);
    assert_eq!(registry.plugins["only"].source, "builtin");
}

const STALE_STATE: &str = "schema_version: 1\nupdated_at: \"2026-01-01T00:00:00Z\"\nplugins:\n  shipped:\n    version: \"1.0.0\"\n    source: builtin\n    enabled: true\n    installed_at: \"2026-01-01T00:00:00Z\"\n  gone:\n    version: \"1.0.0\"\n    source: builtin\n    enabled: true\n    installed_at: \"2026-01-01T00:00:00Z\"\n  added:\n    version: \"1.0.0\"\n    source: builtin\n    enabled: false\n    installed_at: \"2026-01-01T00:00:00Z\"\n";

fn read_state(dir: &Path) -> crate::plugin_manager::models::PluginStateStore {
    crate::plugin_manager::lifecycle::load_plugin_state(&dir.join(STATE_FILE)).unwrap()
}

#[test]
fn stale_builtin_records_become_user_records() {
    use crate::plugin_manager::models::{PluginSource, PluginStateStore};
    let store: PluginStateStore = serde_yaml::from_str(STALE_STATE).unwrap();
    let builtin_ids: HashSet<&str> = ["shipped"].into_iter().collect();

    let released = release_stale_builtin_records(&store, &builtin_ids).expect("records change");

    assert_eq!(released.plugins["shipped"].source, PluginSource::Builtin);
    assert_eq!(released.plugins["gone"].source, PluginSource::User);
    assert_eq!(released.plugins["added"].source, PluginSource::User);
    assert!(
        !released.plugins["added"].enabled,
        "only the source changes"
    );
    assert!(
        release_stale_builtin_records(&released, &builtin_ids).is_none(),
        "a released store needs no further change"
    );
}

#[test]
fn release_build_treats_old_builtin_state_as_user_plugins() {
    use crate::plugin_manager::models::PluginSource;
    let user = tempfile::tempdir().unwrap();
    write_plugin(user.path(), "added");
    std::fs::write(user.path().join(STATE_FILE), STALE_STATE).unwrap();

    let registry = crate::init_plugin_registry_from_roots(None, user.path());

    let added = registry.plugins.get("added").expect("installed plugin");
    assert_eq!(added.source, "user");
    assert!(!added.enabled, "state from the user folder is applied");
    let saved = read_state(user.path());
    assert!(
        saved
            .plugins
            .values()
            .all(|record| record.source == PluginSource::User),
        "no id is built in without a built-in folder, so the saved state frees every id"
    );
}

#[test]
fn real_builtin_records_stay_builtin() {
    use crate::plugin_manager::models::PluginSource;
    let builtin = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    write_plugin(builtin.path(), "shipped");
    std::fs::write(user.path().join(STATE_FILE), STALE_STATE).unwrap();

    let registry = crate::init_plugin_registry_from_roots(Some(builtin.path()), user.path());

    assert_eq!(registry.plugins["shipped"].source, "builtin");
    let saved = read_state(user.path());
    assert_eq!(saved.plugins["shipped"].source, PluginSource::Builtin);
    assert_eq!(saved.plugins["gone"].source, PluginSource::User);
}
