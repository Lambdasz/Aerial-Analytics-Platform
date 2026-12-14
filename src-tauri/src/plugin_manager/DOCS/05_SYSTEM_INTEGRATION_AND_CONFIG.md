# System Integration & Configuration

> **Module 2: Plugin Architecture & Extension Manager**  
> **Parent Guide**: [README.md](README.md)

---

## 1. Cargo & Frontend Dependencies

Module 2 uses dependencies already declared in `src-tauri/Cargo.toml` and `package.json`:

- **Rust (`src-tauri/Cargo.toml`)**:
  - Core & IPC: `tauri` (v2, `protocol-asset`), `serde`, `serde_json` (`preserve_order`), `serde_yaml` (`0.9`), `thiserror` (`2`).
  - Async runtime & process isolation: `tokio` (`process`, `time`, `sync`, `rt`, `fs`, `macros`), `libc` (Unix process-group cancellation).
  - Discovery, packaging & persistence: `rayon` (`1`, batch plugin discovery), `walkdir` (`2`), `zip` (`2`, `deflate`), `tempfile` (`3`), `uuid` (`1`, `v4`, `serde`), `chrono` (`0.4`, `serde`), `diesel` (`~2.4.0`, `sqlite`, `plugin_image_result` persistence via `ResultStore`; `legacy_compat` adapts external `&rusqlite::Connection` callers via Diesel, while `executor` and `batch` read library `project`/`session`/`image` rows via Module 1's `SessionStore`).
- **Frontend (`package.json`)**:
  - `@blueprintjs/core`, `@tauri-apps/api`, `@tauri-apps/plugin-dialog`, and `js-yaml` (Raw YAML inspection).

---

## 2. Tauri 2 Capability Manifest (`src-tauri/capabilities/default.json`)

- `src-tauri/capabilities/default.json` grants core and Tauri plugin permissions only (`core:default`, `opener:default`, `dialog:default`, `core:window:default`, `core:path:default`).
- **Custom application `#[tauri::command]` handlers MUST NOT be listed as `allow-*` entries in `capabilities/default.json`**: custom commands are auto-allowed by Tauri 2, and unknown `allow-*` entries fail the Tauri build script.

---

## 3. Tauri Managed State & Command Registration (`src-tauri/src/lib.rs`)

- **`AppState` & `ResultStore` (`src-tauri/src/lib.rs`)**:
  - `plugins: Arc<RwLock<PluginRegistry>>` — initialized at startup from `discover_plugins` + `load_plugin_state` (`plugin_state.yaml`) + `apply_state_to_registry`.
  - `jobs: Arc<RwLock<ActiveJobTracker>>` — in-memory tracker for active and completed plugin jobs.
  - `state_path: Option<PathBuf>` — optional path override for `plugin_state.yaml` persistence.
  - `db: Arc<Mutex<rusqlite::Connection>>` — shared SQLite connection retained for sibling modules.
  - `ResultStore` — separate Tauri managed state (`app.manage(result_store)`) owning a lazy Diesel `SqliteConnection` (WAL + `busy_timeout`), migrating `plugin_image_result` at startup and serving `result_store`, `batch_dependencies`, `job_sweep_io`, and `publish`.
  - `SessionStore` — Module 1's cloneable Tauri managed state (`app.manage(session_store)`) serving read-only `project`, `session`, and `image` queries for `executor` and `batch`.
  - `library_root: Arc<PathBuf>` — app-owned image library root.
- **Command Registration**:
  - Module 2 `#[tauri::command]` handlers reside in `src-tauri/src/commands/plugins.rs` and `src-tauri/src/commands/plugin_batch.rs` (exported via `src-tauri/src/commands/mod.rs`) and are registered in `tauri::generate_handler![]` in `src-tauri/src/lib.rs`: `start_plugin_job`, `abort_plugin_job`, `get_job_status`, `get_job_result`, `get_installed_plugins`, `reload_plugins`, `get_plugin_details`, `query_compatible_plugins`, `check_plugin_health`, `set_plugin_status`, `set_plugins_status`, `install_plugin`, `remove_plugin`, `update_plugin_config`, `inspect_plugin_batch`, `start_plugin_batch`, `get_plugin_assets`, `download_plugin_assets`.
  - `src-tauri/src/plugin_manager.rs` remains the Module 2 crate root (never create `src-tauri/src/plugin_manager/mod.rs` alongside it).

---

## 4. Quality Assurance, Testing & Pre-Commit Gates

Before committing or opening a PR, `.husky/pre-commit` enforces four gates in order:

1. `npm run lint` — ESLint across TypeScript/TSX sources.
2. `npm run lint:rust` — `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`.
3. `npm run format:check` — Prettier formatting check.
4. `npm run format:rust:check` — `cargo fmt --manifest-path src-tauri/Cargo.toml --check`.

Additional verification commands documented in `AGENTS.md`:

- Quick format/fix: `npm run lint:fix`, `npm run format`, `npm run format:rust`.
- Typecheck & frontend bundle: `npm run build` (`tsc && vite build`).
- Rust unit & doc-tests: `cargo test --manifest-path src-tauri/Cargo.toml`.

---

## 5. Git Commit Conventions (Conventional Commits)

Commit messages are validated by `.husky/commit-msg` (`commitlint.config.js`):

- Header format: `<type>[optional scope]: <description>` (blank line required before optional body and optional footer).
- Allowed types: `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style`, `test`.
