# Domain 1: Discovery, Registry & Health Check (Rust Backend)

> **Module 2: Plugin Architecture & Extension Manager**  
> **Parent Guide**: [README.md](README.md)

---

## 1. Domain Purpose & Overview

Domain 1 discovers `plugin.yaml` contracts from disk, validates them against `schemas/plugin.schema.yaml`, indexes valid plugins in memory via `PluginRegistry`, filters compatible plugins for downstream targets, and runs pre-flight subprocess health checks.

---

## 2. Module Layout

| Submodule / File | Purity | Responsibility |
| :--- | :--- | :--- |
| `src-tauri/src/commands/plugins.rs` | Imperative (IPC) | Thin Tauri command wrappers (`get_installed_plugins`, `reload_plugins`, `get_plugin_details`, `query_compatible_plugins`, `check_plugin_health`) |
| `src-tauri/src/plugin_manager/registry/mod.rs` | Facade | Re-exports public & crate-internal Domain 1 surface |
| `src-tauri/src/plugin_manager/registry/index.rs` | Pure Core | `PluginRegistry` storage/projections, `is_compatible`, and `is_safe_relative_path` |
| `src-tauri/src/plugin_manager/registry/manifest_validator.rs` | Pure Core | `ValidatedPluginContract` and strict unified `plugin.yaml` header parsing (`parse_and_validate_plugin_yaml`) |
| `src-tauri/src/plugin_manager/registry/section_validators.rs` | Pure Core | Inline `parameters`, `inputs`, and `outputs` section validators |
| `src-tauri/src/plugin_manager/registry/discovery_core.rs` | Pure Core | `PluginBundle` assembly, parallel `rayon` discovery filtering/sorting (`build_discovery_output`), healthcheck payload parsing, and `with_healthcheck_state` |
| `src-tauri/src/plugin_manager/registry/discovery_io.rs` | Imperative Shell | Filesystem discovery (`discover_plugins`), disk rescanning (`reload_plugins_internal`), and read-lock queries |
| `src-tauri/src/plugin_manager/registry/healthcheck_io.rs` | Imperative Shell | Async `--healthcheck` subprocess execution (`execute_healthcheck`) and state persistence (`check_plugin_health_internal`) |
| `src-tauri/src/plugin_manager/registry/tests/` | Tests | Split unit and integration test suites for compatibility, indexing, YAML validation, discovery, and healthchecks |

---

## 3. Function Specification Matrix

| Function Name | Scope & Location | Input Parameters | Output Type | Purity / Category | Behavior Summary |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`discover_plugins`** | `pub(crate)` (`registry/discovery_io.rs`) | `plugins_dir: &Path` | `Result<Vec<PluginBundle>, PluginError>` | **I/O (Read FS) + `rayon` pure assembly** | Scans subdirectories inside `<app-data-dir>/plugins/` for `plugin.yaml` (skipping legacy `manifest.json`-only or corrupt folders with warnings) and delegates validation/sorting to `build_discovery_output`. |
| **`parse_and_validate_plugin_yaml`** | `pub(crate)` (`registry/manifest_validator.rs`) | `raw_yaml: &str` | `Result<ValidatedPluginContract, PluginError>` | **Pure Function** | Deserializes `UnifiedPluginContract`, rejects unknown top-level keys and non-string YAML keys, validates header fields/semver/IDs, and validates `parameters`, `inputs`, `outputs`, `consumes`, and `assets`. |
| **`is_compatible`** | `pub` (`registry/index.rs`) | `spec: &InputsSpec, target: &TargetDescriptorDto` | `bool` | **Pure Function** | Case-insensitively matches MIME type and granularity, checks AOI support, and enforces required metadata flags (`gps`, `altitude`, `resolution`). |
| **`get_installed_plugins`** | `#[tauri::command]` (`commands/plugins.rs`) | `state: State<'_, AppState>` | `Result<Vec<PluginSummaryDto>, CommandError>` | **I/O (Read Lock)** | Acquires async read lock on `state.plugins` and projects `PluginSummaryDto` items via `PluginRegistry::get_summaries`. |
| **`reload_plugins`** | `#[tauri::command]` (`commands/plugins.rs`) | `state: State<'_, AppState>` | `Result<Vec<PluginSummaryDto>, CommandError>` | **Blocking FS + Write Lock** | Rescans plugins directory on `spawn_blocking`, swaps `state.plugins` under write lock, and returns updated summaries. |
| **`get_plugin_details`** | `#[tauri::command]` (`commands/plugins.rs`) | `plugin_id: String, state: State<'_, AppState>` | `Result<PluginDetailsDto, CommandError>` | **I/O (Read Lock)** | Returns resolved manifest, inline `parameters`/`inputs`/`outputs`, `install_path`, `enabled`, and `custom_parameters`, or `PLUGIN_NOT_FOUND`. |
| **`query_compatible_plugins`** | `#[tauri::command]` (`commands/plugins.rs`) | `target: TargetDescriptorDto, state: State<'_, AppState>` | `Result<Vec<PluginSummaryDto>, CommandError>` | **I/O (Read Lock) + Pure Filter** | Filters enabled registered plugins matching `target` via `is_compatible`. |
| **`check_plugin_health`** | `#[tauri::command]` (`commands/plugins.rs`) | `plugin_id: String, state: State<'_, AppState>` | `Result<HealthStatusDto, CommandError>` | **Subprocess + Blocking State Write** | Executes `<entrypoint> --healthcheck` asynchronously, updates `plugin_state.yaml` via `with_healthcheck_state`, and refreshes in-memory `health_status`. |

---

## 4. Data Models & Error Types

Registry DTOs and `PluginError` / `CommandError` live in `src-tauri/src/plugin_manager/models/registry_dto.rs` and `src-tauri/src/plugin_manager/error.rs`:

- **`PluginSummaryDto`**: `id`, `name`, `version`, `author`, `category`, `description`, `tags`, `runtime_type`, `enabled`, `health_status`, `consumes` (`Vec<PluginConsumptionSummaryDto>`).
- **`TargetDescriptorDto`**: `granularity`, `mime_type`, `has_gps`, `has_altitude`, `has_aoi`, `has_resolution`.
- **`PluginDetailsDto`**: `manifest`, `parameters`, `inputs`, `outputs`, `install_path`, `enabled`, `custom_parameters`.
- **`HealthStatusDto`**: `status` (`"healthy"` / `"unhealthy"`), `plugin_id`, `version`, `details`, `error`.
- **`PluginError` → `CommandError { code, message }`**: Domain variants (`NotFound`, `ManifestInvalid`, `SubcontractInvalid`, `SecurityViolation`, `ArchiveError`, `StateError`, `HealthcheckFailed`, `ExecutionError`, `Timeout`, `JobNotFound`, `PluginUnavailable`, `NotCompleted`, `ArtifactMissing`, `SpawnFailed`, `Serialization`, `Io`) map deterministically to string `code` identifiers for frontend handling.

---

## 5. Functional Programming & Healthcheck Invariants

- **Fault-Tolerant Discovery**: An unreadable subdirectory, legacy JSON-only plugin (`manifest.json` without `plugin.yaml`), or invalid `plugin.yaml` logs a diagnostic warning and skips only that entry without failing startup or other plugins.
- **Healthcheck Protocol**:
  - Invokes `<plugin_entrypoint> <healthcheck_flag>` (default `--healthcheck`) via `executor::build_plugin_command` under `tokio::time::timeout` (10 seconds); on timeout, terminates the OS process tree via `executor::kill_process_tree` on `spawn_blocking`.
  - Exit status `0` parses stdout (flow/block YAML or JSON via `serde_yaml`) for `status` (defaulting to `"healthy"` if omitted, or `"unhealthy"` if `status == "unhealthy"` / `error` field is present); non-zero exit parses stderr YAML/JSON when available or returns a diagnostic error.
  - Blocking state persistence (`plugin_state.yaml`) runs on `tokio::task::spawn_blocking` after dropping async `RwLock` guards.
