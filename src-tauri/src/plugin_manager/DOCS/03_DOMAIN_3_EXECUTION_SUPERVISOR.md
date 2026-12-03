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
| `src-tauri/src/commands/plugins.rs` | Imperative (IPC) | Thin Tauri command wrappers (`start_plugin_job`, `abort_plugin_job`, `get_job_status`, `get_job_result`) |
| `src-tauri/src/plugin_manager/executor/mod.rs` | Facade | `JobRecord`, `ActiveJobTracker`, `pub use` re-exports (including `start_plugin_job` and `get_job_result` for Module 9 and rustdoc) |
| `src-tauri/src/plugin_manager/executor/types_and_gating.rs` | Pure Core | Execution DTOs (`StartJobRequestDto`, `JobHandleDto`, `JobProgress`, `JobStatusDto`), `verify_plugin_executable`, `extract_execution_target`, `build_execution_payload` |
| `src-tauri/src/plugin_manager/executor/parsing_and_guards.rs` | Pure Core | `parse_progress_line`, `should_emit_progress`, `kill_target`, `parse_result_yaml` |
| `src-tauri/src/plugin_manager/executor/job_launch.rs` | Imperative Shell | `start_plugin_job_internal`, target resolution, SQLite metadata autofill orchestration, sandbox `payload.yaml` creation, background Tokio task spawn |
| `src-tauri/src/plugin_manager/executor/job_control.rs` | Imperative Shell | `abort_plugin_job_internal`, `get_job_status_internal`, `get_job_result_internal` (preserving `"RESULT_MISSING"`), `emit_job_progress`, `generate_job_id` |
| `src-tauri/src/plugin_manager/executor/target_lookup.rs` | Imperative Shell | SQLite metadata lookup (`autofill_image_metadata`) and disk `plugin.yaml` fallback (`find_plugin_info`) |
| `src-tauri/src/plugin_manager/executor/process_runner.rs` | Imperative Shell | Cross-platform command resolution (`resolve_executable`, `build_plugin_command`) and OS process-tree termination (`kill_process_tree`) |
| `src-tauri/src/plugin_manager/executor/supervisor.rs` | Imperative Shell | Async subprocess monitoring (`supervise_execution_with_emitter`), stdout/stderr readers, timeout guard, `read_and_validate_result`, `verify_artifact_sandbox` |
| `src-tauri/src/plugin_manager/executor/tests/` | Tests | Split pure, process/result, supervisor, job-lifecycle, and job-abort test suites |
| `src-tauri/src/plugin_manager/payload.rs` / `result_handler.rs` / `result_store.rs` | Bridge / Persistence | Compatibility shims for Modules 1 & 9 and SQLite `plugin_image_result` storage |

---

## 3. Function Specification Matrix

| Function Name | Scope & Location | Input Parameters | Output Type | Purity / Category | Behavior Summary |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **`start_plugin_job`** | `#[tauri::command]` (`commands/plugins.rs`, re-exported at `executor/mod.rs`) | `request: StartJobRequestDto, app: AppHandle, state: State<'_, AppState>` | `Result<JobHandleDto, CommandError>` | **Async Subprocess Spawn** | Gates plugin availability/enabled state, autofills SQLite image metadata when absent, writes sandbox `payload.yaml`, registers job in `ActiveJobTracker`, spawns supervisor task, returns handle immediately. |
| **`abort_plugin_job`** | `#[tauri::command]` (`commands/plugins.rs`) | `job_id: String, state: State<'_, AppState>` | `Result<(), CommandError>` | **OS Signal + Blocking Cleanup** | Aborts Tokio supervisor handle, takes active PID & sandbox dir under write lock, marks `Aborted`, then kills process tree and removes temp output dir on `spawn_blocking`. |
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
  - Executes `<entrypoint> --input <path_to_payload.yaml> --output <path_to_result.yaml>` directly without shell wrappers (`Stdio::piped()` stdout/stderr, `.kill_on_drop(true)`).
  - Resolves Python `.venv` interpreters (`.venv/bin/python` on Unix, `.venv/Scripts/python.exe` on Windows, falling back to system `python3`/`python`) and binary entrypoints (supporting `.exe` on Windows).
  - On Unix, spawns the child in its own process group (`process_group(0)`).
- **Progress Throttling & Output Verification**:
  - `should_emit_progress` throttles identical-stage updates to avoid flooding IPC; stderr is drained concurrently in a background task to prevent pipe deadlocks and attached to failure diagnostics.
  - `verify_artifact_sandbox` canonicalizes declared artifact paths and rejects any missing file or path escaping `output_dir`.
- **Timeout & Process-Tree Cleanup**:
  - `supervise_execution_with_emitter` enforces the plugin's `timeout_seconds` (default `300s`).
  - On timeout or abort, `kill_target` guards against signalling PID `0`/`1`/own PID, and `kill_process_tree(pid)` runs on `spawn_blocking` (`SIGKILL` to `-pgid` or `pid` on Unix; `taskkill /F /T /PID` on Windows) followed by `child.kill().await`.
