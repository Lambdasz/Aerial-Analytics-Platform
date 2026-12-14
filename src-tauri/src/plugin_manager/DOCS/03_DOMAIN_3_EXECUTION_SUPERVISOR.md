# Domain 3: Async Execution, Progress & Output Resolution (Rust Backend)

> **Module 2: Plugin Architecture & Extension Manager**  
> **Parent Guide**: [README.md](README.md)

---

## 1. Domain Purpose & Overview

Domain 3 supervises asynchronous plugin subprocesses, constructs sandboxed `payload.yaml` inputs, streams real-time stdout `PROGRESS:` events to the frontend, enforces timeouts and user aborts with process-tree cleanup, and validates `result.yaml` metrics and output artifacts.

---

## 2. Module Layout

| Submodule / File | Purity | Responsibility |
| :--- | :--- | :--- |
| `src-tauri/src/commands/plugins.rs` | Imperative (IPC) | Thin Tauri command wrappers (`start_plugin_job`, `abort_plugin_job`, `get_job_status`, `get_job_result`, `get_job_retention_policy`, `set_job_retention_policy`, `preview_unreferenced_plugin_runs`, `cleanup_unreferenced_plugin_runs`) |
| `src-tauri/src/plugin_manager/executor/mod.rs` | Facade | `JobRecord`, `ActiveJobTracker`, `pub use` re-exports (including `start_plugin_job` and `get_job_result` for Module 9 and rustdoc) |
| `src-tauri/src/plugin_manager/executor/types_and_gating.rs` | Pure Core | Execution & retention DTOs (`StartJobRequestDto`, `JobHandleDto`, `JobProgress`, `JobStatusDto`, `RetentionPolicy`, `RetentionSource`, `RetentionConfigStatus`, `RetentionSettingsDto`, `RunCleanupPreviewDto`, `RunCleanupReportDto`), `extract_execution_target` (registry gate + target), `build_execution_payload`, `resolve_completion_outcome` (final status, stored result and `plugin://completed` payload of a job, built from `status_from_result`, `outcome_from_result` and `outcome_from_supervision_error`) |
| `src-tauri/src/plugin_manager/executor/request_validation.rs` | Pure Core | Contract gate run before any sandbox or process exists: `validate_mime_type`, `validate_aoi` (split into `validate_bbox_aoi` and `validate_polygon_aoi`), `validate_parameters` (type/`min`/`max`/`options`, form strings normalised, `null` and `"auto"` numbers dropped) |
| `src-tauri/src/plugin_manager/executor/job_retention.rs` | Pure Core | Pure retention decision logic: `parse_env_retention_days`, `parse_retention_config_yaml`, `resolve_retention_settings`, `resolve_startup_sweep_duration`, `protected_job_dirs`, `plan_job_sweep`, `referenced_job_dirs` (an artifact in a sub-folder protects its whole `exec_<date>_` run folder, via `run_folder_of` / `is_run_folder`), `MANUAL_CLEANUP_MIN_AGE` (15 seconds) |
| `src-tauri/src/plugin_manager/executor/parsing_and_guards.rs` | Pure Core | `parse_progress_line`, `should_emit_progress`, `kill_target`, `parse_result_yaml` |
| `src-tauri/src/plugin_manager/executor/job_launch.rs` | Imperative Shell | `start_plugin_job_internal`, composed of `resolve_plugin_target`, `prepare_request` (contract gate + Diesel `ResultStore` metadata autofill), `prepare_sandbox_payload` (folder creation in `create_sandbox_dir`), `spawn_plugin_process` (removes the sandbox when the spawn fails), `register_job` and `spawn_supervisor_task`; `cmd_err` and `run_blocking` keep the error mapping flat |
| `src-tauri/src/plugin_manager/executor/job_control.rs` | Imperative Shell | `abort_plugin_job_internal`, `run_job_and_wait` (polls until `finished_job_result` says the job is over, aborts on cancel), `get_job_status_internal`, `get_job_result_internal` (preserving `"RESULT_MISSING"`), `emit_job_progress`, `generate_job_id` |
| `src-tauri/src/plugin_manager/executor/target_lookup.rs` | Pure Core + Imperative Shell | Pure `build_image_metadata` projection + Diesel `ResultStore` lookup (`autofill_image_metadata`: resolution, GPS, altitude, `relative_altitude`, focal lengths, `gsd_m`/`gsd_source`, `bounds`, timestamp) |
| `src-tauri/src/plugin_manager/executor/job_sweep_io.rs` | Imperative Shell | `init_job_root` / `job_root` (`<app-data-dir>/plugin_runs/`), `init_retention_config_path` / `retention_config_path` (`<app-data-dir>/run_retention.yaml`), `sweep_startup_job_dirs`, `preview_unreferenced_cleanup`, `execute_unreferenced_cleanup`, and `remove_planned_dirs` |
| `src-tauri/src/plugin_manager/executor/process_runner.rs` | Imperative Shell | Cross-platform command resolution (`resolve_executable`, `build_plugin_command`) and OS process-tree termination (`kill_process_tree`, one `send_sigkill` per OS) |
| `src-tauri/src/plugin_manager/executor/supervisor.rs` | Imperative Shell | Async subprocess monitoring (`supervise_execution_with_emitter`) built from `stream_stdout_progress`, `record_progress`, `abort_timed_out` and `collect_result`, plus `read_and_validate_result` and `verify_artifact_sandbox` |
| `src-tauri/src/plugin_manager/executor/tests/` | Tests | Split pure, process/result, supervisor, job-lifecycle, and job-abort test suites |
| `src-tauri/src/plugin_manager/payload.rs` / `result_store/` | Bridge / Persistence | Module 1 payload compatibility shim and Diesel ORM `ResultStore` persistence (`plugin_image_result` + read-only `project`/`session`/`image` projections) |

---

## 3. Function Specification Matrix

| Function Name | Scope & Location | Input Parameters | Output Type | Purity / Category | Behavior Summary |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`start_plugin_job`** | `#[tauri::command]` (`commands/plugins.rs`, re-exported at `executor/mod.rs`) | `request: StartJobRequestDto, app: AppHandle, state: State<'_, AppState>` | `Result<JobHandleDto, CommandError>` | **Async Subprocess Spawn** | Gates plugin availability/enabled state, rejects a request the plugin's own contract forbids (`UNSUPPORTED_MIME_TYPE`, `INVALID_AOI`, `INVALID_PARAMETERS`), autofills SQLite image metadata when absent, writes sandbox `payload.yaml`, registers job in `ActiveJobTracker`, spawns supervisor task, returns handle immediately. |
| **`abort_plugin_job`** | `#[tauri::command]` (`commands/plugins.rs`) | `job_id: String, state: State<'_, AppState>` | `Result<(), CommandError>` | **OS Signal + Blocking Cleanup** | Aborts Tokio supervisor handle, takes active PID & sandbox dir under write lock, marks `Aborted`, then kills process tree and removes temp output dir on `spawn_blocking`. A job that already finished (`Completed`, `Failed`, `Aborted`) is left untouched, so a stored result's artifacts are never removed by a late abort. |
| **`get_job_status`** | `#[tauri::command]` (`commands/plugins.rs`) | `job_id: String, state: State<'_, AppState>` | `Result<JobStatusDto, CommandError>` | **I/O (Read Lock)** | Reads `JobStatusDto` (`Queued`, `Running`, `Completed`, `Failed`, `Aborted`) from `state.jobs`. |
| **`get_job_result`** | `#[tauri::command]` (`commands/plugins.rs`, re-exported at `executor/mod.rs`) | `job_id: String, state: State<'_, AppState>` | `Result<StandardJobResultDto, CommandError>` | **I/O (Read Lock)** | Returns `StandardJobResultDto` for `Completed` jobs, `"JOB_NOT_COMPLETED"` while active/failed/aborted, `"JOB_NOT_FOUND"` if missing, or `"RESULT_MISSING"` if result is absent. |
| **`build_execution_payload`** | `pub(super)` (`executor/types_and_gating.rs`) | `job_id: &str, output_dir: &Path, req: &StartJobRequestDto` | `ExecutionPayload` | **Pure Function** | Assembles in-memory `ExecutionPayload` conforming to `schemas/execution_payload.schema.yaml`. |
| **`parse_progress_line`** | `pub(super)` (`executor/parsing_and_guards.rs`) | `line: &str` | `Option<JobProgress>` | **Pure Function** | Parses single-line `PROGRESS:` / `progress:` payloads encoded as flow-YAML or JSON without failing on regular stdout logs. |
| **`read_and_validate_result`** | `pub(super)` (`executor/supervisor.rs`) | `result_path: &Path, output_dir: &Path` | `Result<StandardJobResultDto, PluginError>` | **I/O (Read/Canonicalize) + Pure Parse** | Parses `result.yaml` via `parse_result_yaml` and enforces artifact existence and sandbox containment via `verify_artifact_sandbox`. |

---

## 4. Execution Data Models & DTOs

Execution DTOs and payload/result structures live in `src-tauri/src/plugin_manager/executor/types_and_gating.rs` and `src-tauri/src/plugin_manager/models/execution.rs`:

- **`StartJobRequestDto`**: `plugin_id`, `session_id`, `target_image_path`, `mime_type`, `aoi`, `parameters`, `metadata` (optional pre-extracted EXIF/XMP metadata; auto-filled from SQLite `image` row when omitted).
- **`JobHandleDto`**: `job_id`, `plugin_id`, `status` (`"queued"` / `"running"`).
- **`JobProgress`**: `job_id`, `percent` (`0..=100`), `stage`.
- **`JobStatusDto`**: tagged enum (`state` + `data`) across `Queued`, `Running { progress_pct, stage }`, `Completed { execution_time_ms }`, `Failed { error }`, `Aborted`.
- **`StandardJobResultDto` & `VerifiedArtifactDto`**: `job_id`, `execution_time_ms`, `status`, `metrics` (`HashMap<String, Value>`), `artifacts` (`file_path`, `format`, `bounds`), `error`.

---

## 5. End-to-End Execution Sequence Flow

```mermaid
sequenceDiagram
    autonumber
    participant UI as Frontend / Module 9
    participant IPC as commands::plugins::start_plugin_job
    participant Sup as executor::supervisor (Tokio)
    participant Sub as Plugin Child Subprocess
    participant FS as Sandboxed TempDir

    UI->>IPC: start_plugin_job(StartJobRequestDto)
    IPC->>IPC: Gate plugin + autofill SQLite metadata
    IPC->>FS: Create tempdir & write payload.yaml
    IPC->>Sup: Spawn background supervisor task
    IPC-->>UI: Return JobHandleDto (job_id) immediately

    Sup->>Sub: Spawn <entrypoint> --input payload.yaml --output result.yaml

    loop Stream Stdout Lines
        Sub-->>Sup: PROGRESS flow-YAML / JSON line
        Sup->>Sup: parse_progress_line + should_emit_progress throttle
        Sup-->>UI: emit("plugin://progress", JobProgress)
    end

    alt Subprocess Exits Zero within Timeout
        Sub->>FS: Write result.yaml + artifacts
        Sup->>FS: read_and_validate_result + verify_artifact_sandbox
        Sup-->>UI: emit("plugin://completed", StandardJobResultDto)
    else Timeout Exceeded or abort_plugin_job Called
        Sup->>Sub: kill_process_tree(pid) + child.kill().await
        Sup-->>UI: Update tracker Failed/Aborted + emit("plugin://completed")
    end
```

---

## 6. Subprocess Execution & Isolation Protocols

- **CLI Invocation (`executor/process_runner.rs`)**:
  - Executes `<entrypoint> --input <path_to_payload.yaml> --output <path_to_result.yaml>` directly without shell wrappers (`Stdio::piped()` stdout/stderr). `kill_on_drop` is not set: an orphaned child is stopped by `abort_plugin_job` or the timeout path, both through `kill_process_tree`.
  - Gives every plugin process `AAP_PLUGIN_ASSETS_DIR` (downloaded model weights) through `assets::apply_assets_env`.
  - Resolves Python `.venv` interpreters (`.venv/bin/python` on Unix, `.venv/Scripts/python.exe` on Windows, falling back to system `python3`/`python`) and binary entrypoints (supporting `.exe` on Windows).
  - On Unix, spawns the child in its own process group (`process_group(0)`).
- **Progress Throttling & Output Verification**:
  - `should_emit_progress` throttles identical-stage updates to avoid flooding IPC; stderr is drained concurrently in a background task to prevent pipe deadlocks and attached to failure diagnostics.
  - `verify_artifact_sandbox` canonicalizes declared artifact paths and rejects any missing file or path escaping `output_dir`.
- **Timeout & Process-Tree Cleanup**:
  - `supervise_execution_with_emitter` enforces the plugin's `execution.timeout_seconds` (default `60s`, set in `models/contract.rs` and `extract_execution_target`).
  - On timeout or abort, `kill_target` guards against signalling PID `0`/`1`/own PID, and `kill_process_tree(pid)` runs on `spawn_blocking` (`SIGKILL` to `-pgid` or `pid` on Unix; `taskkill /F /T /PID` on Windows) followed by `child.kill().await`.

---

## 7. Run Folder Retention

Every job writes into its own sandbox, `<app-data-dir>/plugin_runs/exec_<YYYYMMDD>_<id>_*` (`job_launch::prepare_sandbox_payload`).

- **Failed and aborted runs** are removed at once (`spawn_plugin_process` on a failed spawn, `abort_plugin_job_internal` on abort).
- **Successful runs are kept**, because a published result points at their artifacts (`plugin_image_result.artifacts`, read by Modules 10 and 11).
- **Automatic startup policy (`<app-data-dir>/run_retention.yaml`)**: configurable from the Plugin Manager UI (`7_days` default, `30_days`, or `never`), stored at the app-data root outside `plugin_runs/`. If the config file is missing, 7 days applies; if it exists but is corrupt/unreadable (without a valid env override), automatic sweeping pauses (`source: paused`) until repaired by saving a policy from the UI.
- **Env override (`AAP_JOB_RETENTION_DAYS`)**: when set to a whole number of days `>= 1`, overrides the automatic startup threshold (`source: env`) while still letting the UI save/recover `run_retention.yaml`. Invalid values are ignored rather than overriding a saved policy.
- **Manual cleanup (`preview_unreferenced_plugin_runs` / `cleanup_unreferenced_plugin_runs`)**: scans `plugin_runs/` and the OS temp folder, protects every folder referenced by `ResultStore::all_artifacts()` **and** every `output_dir` present in `ActiveJobTracker` (including `Completed` unpublished runs from the current session), and skips folders modified within the last 15 seconds (`MANUAL_CLEANUP_MIN_AGE`). `NotFound` during deletion is skipped; other errors increment `failed_count`.
- **Design consequence (`MANUAL_CLEANUP_MIN_AGE`)**: the 15-second guard uses folder `mtime`. If the app closes while a plugin subprocess is still running and outlives the app as an orphan, on the next launch that folder is not in `ActiveJobTracker` and is only protected for 15 seconds after its last root write (the same cross-process trade-off as the startup sweep, kept deliberately simple).
- Folders written to the OS temp folder before runs moved to app data are swept too, and only `exec_<date>_...` folders are ever considered.
