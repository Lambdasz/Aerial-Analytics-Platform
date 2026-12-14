# Domain 2: Lifecycle & State Persistence (Rust Backend)

> **Module 2: Plugin Architecture & Extension Manager**  
> **Parent Guide**: [README.md](README.md)

---

## 1. Domain Purpose & Overview

Domain 2 manages the physical lifecycle of plugins (staging, validating, and installing `.zip` archives; uninstalling installed plugins) and atomic persistence of mutable runtime state (`plugin_state.yaml`: enabled flags, custom parameter overrides, cached healthchecks, and execution counters).

---

## 2. Module Layout

| Submodule / File | Purity | Responsibility |
| :--- | :--- | :--- |
| `src-tauri/src/commands/plugins.rs` | Imperative (IPC) | Thin Tauri command wrappers (`install_plugin`, `remove_plugin`, `set_plugin_status`, `update_plugin_config`) |
| `src-tauri/src/plugin_manager/lifecycle/mod.rs` | Facade | Re-exports `*_internal` operations and state-store I/O helpers |
| `src-tauri/src/plugin_manager/lifecycle/install_validator.rs` | Pure Core | Staged root resolution (`plugin.yaml` at root or single top-level dir), install preconditions, bundle assembly, and `validate_custom_parameters` |
| `src-tauri/src/plugin_manager/lifecycle/state_planner.rs` | Pure Core | Immutable `PluginStateStore` & `PluginRegistry` transition planners (`with_*`, `with_applied_state`) and `plan_plugin_removal` |
| `src-tauri/src/plugin_manager/lifecycle/state_io.rs` | Imperative Shell | `plugin_state.yaml` load/atomic save, state path resolution, `spawn_blocking` wrappers, and active-job checks |
| `src-tauri/src/plugin_manager/lifecycle/archive_io.rs` | Imperative Shell | Safe ZIP staging, Zip-Slip & symlink defenses (`verify_and_extract_entry`), Unix executable permission preservation, and atomic/recursive directory commit |
| `src-tauri/src/plugin_manager/lifecycle/operations_io.rs` | Imperative Shell | End-to-end async orchestrators (`install_plugin_internal`, `remove_plugin_internal`, `set_plugin_status_internal`, `update_plugin_config_internal`) |
| `src-tauri/src/plugin_manager/lifecycle/tests/` | Tests | Split unit and integration test suites for pure validators, planners, archive/state I/O, install, removal, config, and status |

---

## 3. Function Specification Matrix

| Function Name | Scope & Location | Input Parameters | Output Type | Purity / Category | Behavior Summary |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`install_plugin`** | `#[tauri::command]` (`commands/plugins.rs`) | `archive_path: String, state: State<'_, AppState>` | `Result<PluginSummaryDto, CommandError>` | **Blocking ZIP/FS + Write Lock** | Extracts `.zip` to a temp staging dir, validates `plugin.yaml` strictly, rejects invalid IDs or active jobs, commits to `plugins/<id>/`, persists `plugin_state.yaml`, and registers the bundle. |
| **`remove_plugin`** | `#[tauri::command]` (`commands/plugins.rs`) | `plugin_id: String, state: State<'_, AppState>` | `Result<(), CommandError>` | **Pure Plan + Blocking FS + Write Lock** | Validates ID safety (`is_valid_plugin_id`), blocks removal of plugins with running jobs, deletes `plugins/<id>/`, updates `plugin_state.yaml`, and removes from memory. |
| **`set_plugin_status`** | `#[tauri::command]` (`commands/plugins.rs`) | `plugin_id: String, enabled: bool, state: State<'_, AppState>` | `Result<(), CommandError>` | **Pure Plan + Blocking State Write + Write Lock** | Computes updated `PluginStateStore` via `with_status_update`, atomically persists `plugin_state.yaml` first, then updates `PluginRegistry`. |
| **`update_plugin_config`** | `#[tauri::command]` (`commands/plugins.rs`) | `plugin_id: String, custom_params: Value, state: State<'_, AppState>` | `Result<(), CommandError>` | **Pure Validation + Blocking State Write** | Validates parameter overrides against `plugin.yaml` (`min`, `max`, `options`, types) via `validate_custom_parameters`, persists `plugin_state.yaml`, and updates in-memory defaults. |
| **`load_plugin_state`** | `pub(crate)` (`lifecycle/state_io.rs`) | `state_path: &Path` | `Result<PluginStateStore, PluginError>` | **I/O (Read FS)** | Reads and parses `plugin_state.yaml` (returning `PluginStateStore::default()` when absent; ignores legacy `plugin_state.json`). |
| **`save_plugin_state`** | `pub(crate)` (`lifecycle/state_io.rs`) | `state_path: &Path, state: &PluginStateStore` | `Result<(), PluginError>` | **I/O (Atomic Write FS)** | Serializes YAML to a PID-scoped temp file (`plugin_state.yaml.tmp.<pid>`), calls `sync_all()`, and atomically renames over `plugin_state.yaml`. |
| **`with_applied_state`** | `pub(crate)` (`lifecycle/state_planner.rs`) | `registry: &PluginRegistry, store: &PluginStateStore` | `PluginRegistry` | **Pure Function** | Returns a new `PluginRegistry` with persisted `enabled`, `custom_parameters`, and `last_healthcheck` flags applied onto discovered bundles. |

---

## 4. Canonical State Schema (`plugin_state.yaml`)

State models live in `src-tauri/src/plugin_manager/models/state_store.rs` (`impl Default for PluginStateStore` lives in `models/mod.rs`):

- **Root (`PluginStateStore`)**: `schema_version` (`1`), `updated_at` (ISO 8601), `plugins` (map of `plugin_id` -> `PluginStateRecord`).
- **Per-plugin record (`PluginStateRecord`)** *(legacy `source` keys from earlier versions are ignored on load without `#[serde(deny_unknown_fields)]`)*:
  - `version`: installed plugin semver string.
  - `enabled`: boolean toggle governing execution availability.
  - `installed_at`: ISO 8601 installation timestamp.
  - `last_healthcheck` (`Option<CachedHealthcheck>`): `status` (`"healthy"` | `"unhealthy"`), `checked_at`, `message`.
  - `custom_parameters`: persisted JSON/YAML object of user-configured parameter overrides.
  - `stats` (`PluginStats`): `execution_count` and `last_executed_at`.

---

## 5. Security, Atomicity & Purity Protocols

- **Zip-Slip & Symlink Defense (`verify_and_extract_entry` in `lifecycle/archive_io.rs`)**:
  - Rejects archive entries failing `enclosed_name()` (blocks `..`, absolute paths, and Windows drive prefixes) and verifies joined targets remain inside the staging directory.
  - Rejects symlinks by checking `entry.unix_mode()` (`(mode & 0o170000) == 0o120000`).
  - Preserves Unix executable permission bits when extracting binary/script entrypoints.
- **Staging & Rollback**:
  - `.zip` archives extract into a `tempfile::tempdir_in(&plugins_dir)` staging directory; `resolve_staged_plugin_root` accepts `plugin.yaml` either at archive root or inside one unambiguous top-level directory (rejecting multi-manifest archives or `manifest.json`-only archives).
  - If validation fails or a state write fails after commit (`commit_staged_plugin`), temporary/staged directories are cleaned up and no partial plugin remains registered.
- **State-First Persistence**: All state-mutating operations (`set_plugin_status_internal`, `install_plugin_internal`, `remove_plugin_internal`, `update_plugin_config_internal`) persist `plugin_state.yaml` on `spawn_blocking` before committing in-memory `PluginRegistry` updates.
