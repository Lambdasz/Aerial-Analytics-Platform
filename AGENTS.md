# AGENTS.md

Instructions for AI coding agents working in this repository. Every line answers: "Would an agent likely miss this without help?"

## Project

Aerial Analytics Platform — a Tauri 2 + React desktop app for processing RGB aerial imagery via a plugin-based architecture. 11 modules; several are partially implemented. Favors functional programming principles.

## Commands

```bash
npm ci                  # ALWAYS use this over npm install (lockfile-locked, avoids lockfile conflicts)

npm run dev              # Vite dev server only (web, no Tauri)
npm run tauri dev        # Full desktop dev (Vite + Tauri/Rust) — first run is slow (builds Rust deps)
npm run build             # tsc typecheck + vite build
npm run tauri build       # Build distributable desktop app (no bundle in CI: --no-bundle)

npm run lint              # ESLint (TS/TSX)
npm run lint:fix          # ESLint --fix
npm run lint:rust         # cargo clippy --all-targets -D warnings (manifest: src-tauri/Cargo.toml)
npm run format:check      # Prettier check
npm run format            # Prettier write
npm run format:rust:check # cargo fmt --check (manifest: src-tauri/Cargo.toml)
npm run format:rust       # cargo fmt

npm run test:unit                                                             # Vitest (all *.test.ts)
npm run plugins:build                                                         # build every Rust plugin into its bin/ (tauri dev builds missing ones)
npm run plugins:pack                                                          # installable plugin zips in plugins/dist/ (the app ships without plugins)
npx vitest run src/modules/module-09/plotAnalytics.test.ts                    # one Vitest file
cargo test --manifest-path src-tauri/Cargo.toml                               # Rust unit + doc tests
cargo test --manifest-path src-tauri/Cargo.toml <name_filter>                 # Rust tests matching a name
cargo test --manifest-path crates/aap-geo/Cargo.toml                          # shared geometry crate
cargo doc --manifest-path src-tauri/Cargo.toml --document-private-items --open  # generate rustdoc
```

**Tests:** Vitest is wired as `test:unit` (there is no plain `test` script and no `vitest.config`; it uses `vite.config.ts`). Test files sit next to the code they test (`src/**/foo.test.ts`, only pure helpers so far, e.g. `module-03/lib/aoiImageryMatcher.test.ts`). Neither the pre-commit hook nor CI runs Vitest, so run it yourself when you touch tested code. If it fails at startup with "Cannot find native binding" (rolldown), `node_modules` is stale: re-run `npm ci`. Plugin tests: Rust plugins use `cargo test --manifest-path plugins/<dir>/Cargo.toml`.

### Pre-commit gates (all four MUST pass)

`.husky/pre-commit` runs in order: `lint`, `lint:rust`, `format:check`, `format:rust:check`. Quick fix before committing:

```bash
npm run lint:fix && npm run format && npm run format:rust
```

Commit messages are validated by commitlint (Conventional Commits). CI (`.github/workflows/ci.yml`) runs the same checks, `cargo test` for `src-tauri` and `crates/aap-geo` (Ubuntu only, in the Rust lint job; `lint:rust` and `format:rust*` cover both), and `npm run build` + `tauri build --no-bundle` on Ubuntu; a Windows build runs too but is informational and does not fail the gate. A `v*` tag runs `linux-release.yml` (workflow "Release"), which attaches the `.deb`, `.AppImage`, an unsigned NSIS `.exe` and a universal macOS `.dmg` (ad-hoc signed, not notarized) to the GitHub Release. Plugin crates and Vitest are not built or tested in CI.

## Git Conventions

- Atomic commits/PRs — one logical change, nothing unrelated bundled in.
- Branch naming: `<type>/<short-kebab-description>` (e.g. `feat/plugin-loader`), where `<type>` matches Conventional Commits types.
- Commit message format:
  ```
  <type>[optional scope]: <description>

  [optional body]

  [optional footer(s)]
  ```
  - Blank line REQUIRED before body (if present) and before footer(s) (if present).
  - `<type>` MUST be one of: `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`, `style`, `test`.
  - `body-max-line-length` is disabled (per `commitlint.config.js`).

## Architecture

### Tech stack

- Frontend: TypeScript, React 19, Blueprint.js, Leaflet/react-leaflet, Vite 8
- Backend: Rust, Tauri 2, SQLite (`rusqlite`, plus Diesel for Module 1 routine queries, Module 2 `ResultStore`, and all Module 3 persistence)
- Tooling: ESLint 9 (flat config) + typescript-eslint, Prettier 3, Clippy, rustfmt, Husky, commitlint, Vitest

### Directory layout

- `src/` — React frontend. Entry: `src/main.tsx`, root: `src/App.tsx` → `src/shell/AppShell.tsx`.
  - `src/shell/` — App shell, sidebar, module routing (`modules.ts` is the sidebar registry).
  - `src/modules/module-NN/` — module pages (01, 02, 03, 10, 11 have pages; 10 is hidden from the sidebar registry until issue #342 is fixed). Module 03 (Map Explorer) is a self-contained atomic-design tree (`atoms/`…`templates/`, `services/`, `store/`) with its own `README.md`/`REQUIREMENTS.md`. Module 09 has no page of its own: its only UI is `PlotAnalyticsPanel`, mounted as the **Plots** tab in the Module 3 sidebar. Module 11 hosts the dashboard (session stats, plot comparison, charts), result explorer, export preview modal (Save As / quick download) and HTML report; the report is rendered in the UI language (see **UI localization** below). Each module wraps its `invoke` calls in a `*Commands.ts` file.
  - `src/features/background-tasks/` — UI for the background task registry; `src/component_plugin_manager/` — Module 2 plugin manager UI (YAML manifest formatting).
  - `src/components/`, `src/hooks/`, `src/lib/`, `src/types/` — shared code.
- `src-tauri/src/` — Rust backend. Entry: `lib.rs` → `run()`; crate docs there are the module index (see rustdoc convention below).
  - `plugin_manager.rs` + `plugin_manager/` — plugin discovery (`registry/`), lifecycle/install (`lifecycle/`), async execution (`executor/`), Diesel ORM result & library read persistence (`result_store/`). Split into a pure core (`*_core`, `*_planner`, validators) and an imperative shell (`*_io`); keep blocking I/O out of the core. The entry is the file `plugin_manager.rs`; never reintroduce `plugin_manager/mod.rs` alongside it (Rust rejects both existing).
  - `commands/` — ALL `#[tauri::command]` functions MUST live here (`session.rs`, `import.rs`, `image_preview.rs`, `project.rs`, `publish.rs`, `plots.rs`, `temporal.rs`, `dashboard.rs`, `plugins.rs`, `background_tasks.rs`, `drone_profiles.rs`, `aoi_analysis.rs` (`prepare_aoi_ortho_clip`: clips an orthomosaic to an AOI so a single-image plugin can run on it from the Map Explorer AOI context menu); `e2e_tests.rs` is `#[cfg(test)]` only). Legacy exceptions that predate the rule — don't copy them, migrate when touched: Module 3's `modules/module_03/*/*_ipc_cmd.rs` (registered via the `map_controller::…::commands` paths).
  - Command e2e pattern: heavy commands expose a `*_impl` fn taking `&AppState`; the `#[tauri::command]` wrapper stays thin, and `commands/e2e_tests.rs` drives the `*_impl` fns against a real tempdir SQLite + library root (no Tauri runtime). Follow this when adding file-touching commands.
  - `models/` — Shared Rust types (must derive `Serialize`/`Deserialize` if crossing IPC boundary).
  - `modules/` — Module business logic: `module_01/` (metadata extraction, image import, flight sessions, blur detection queue, thumbnails, SQLite schema; `orm/` holds the Diesel `SessionStore`), `module_03/` (Map Explorer backend: AOI, annotations, geometry, layers, ortho sources + AOI clipping, photos, spatial results; Diesel schema in `orm_schema.rs`, row types in each feature's `*_orm_struct.rs`, connection helpers in `db_io.rs`), `module_09/` (plots, indicators, ortho-based plot analysis), `module_10/` (temporal change analysis), `module_11/` (dashboard aggregation, exports, HTML report).
  - `map_controller.rs` — a one-line facade (`pub use crate::modules::module_03::*`) kept so old `map_controller::…` paths compile. Put Module 3 code in `modules/module_03/`.
  - `services/background_tasks.rs` — in-memory `BackgroundTasks` registry (snapshots + cooperative cancel flags), managed as its own Tauri state, separate from the plugin job tracker. Long-running non-plugin work registers here under a `TaskKind` (`BlurScoring`, `DashboardExport`; mirrored as a string union in `src/lib/backgroundTasks.ts`) and shows in the sidebar task panel.
  - `plot.rs` — the original Module 9 GeoJSON importer (`parse_plots`, behind `import_plots_into_project`); the rest of Module 9 lives in `modules/module_09/`.
  - `plugins/` — empty placeholder (`.gitkeep` only, no `mod` declaration).
- `plugins/` — Plugin implementations kept in this repository: rgb-vegetation-detection (Module 4), vegetation_coverage_analytics (Module 5) and template. Every one is a Rust `binary` plugin. Modules 6, 7 and 8 are not in this repository: Vegetation Condition, Tree Detection and Land Cover live only in their own repositories (`Lambdasz/Aerial-Plugin-Vegetation-Condition-Analysis`, `Lambdasz/Aerial-Plugin-Tree-Detection`, `Lambdasz/Aerial-Plugin-RGB-Landcover-Classification`) and reach users as plugin zips; Module 10 still reads their stored results by plugin id. `npm run plugins:build` builds every Rust plugin in `plugins/` (shared target `plugins/target`, `--bin <entrypoint name>` because some crates also have an `experiment` binary) and copies each binary to its `runtime.entrypoint` (usually `bin/main`; `bin/` is gitignored); `npm run tauri dev` runs it for missing binaries only. **The released app ships without plugins**: `tauri build` builds only the app, and users install plugins as `.zip` files from the Plugin Manager. `npm run plugins:pack` writes one installable zip per plugin to `plugins/dist/<id>-<version>-<os>-<arch>.zip` (`plugin.yaml` at the root, binary or script, `bridge/`, `models/` without weights, `config.yaml`, the dependencies file; run `plugins:build` first; needs `zip`).
- `crates/aap-geo/` — the one shared implementation of WGS84 photo-sized geometry, used as a path dependency by `src-tauri` and every Rust plugin: the `111_320 · cos(lat)` local frame, north-up photo footprints (`photo_bounds`), pixel ↔ lon/lat, ray casting and pixel masks, GeoJSON/AOI/`image_bounds` parsing, and `resolve_photo_bounds` (the bounds order every plugin uses). Never re-implement these in a plugin or module; add to the crate. Pure functions only.
- `schemas/` — YAML schemas for plugin manifests (`plugin.schema.yaml`), execution payloads and results.

### UI localization (English default, Indonesian)

All app-owned UI text goes through `src/lib/i18n/` (a small typed dictionary, no i18n library). Never hard-code a user-visible string in a component, in either language.

- Messages live in `src/lib/i18n/locales/en/<ns>.ts` (namespaces: `common`, `shell`, `tasks`, `m01`, `plugins`, `m03`, `m09`, `m10`, `m11`) as flat `"ns.area.key": "Text"` entries; each `locales/id/<ns>.ts` is typed `Translation<typeof en>`, so a key missing from the Indonesian file fails `tsc`. Add both languages in the same change.
- Components: `const { t } = useI18n();` then `t("m01.page.title")`. `{name}` placeholders take `t(key, { name })`; integers get locale digit grouping. Plurals: add `key_one` / `key_other` in `en` (only `key_other` is required in `id`) and pass `count`. For React nodes inside a sentence (e.g. `<strong>`), use `<Rich text={t(key)} values={{ name: <strong>…</strong> }} />` from `src/lib/i18n/Rich`.
- Non-React code (toasts, Leaflet HTML popups, pure helpers, callbacks inside `useEffect`/`useCallback` you don't want re-created): `translate(key, vars)` / `getLocale()`. A component that renders their output must still call `useI18n()` so it re-renders when the language changes; memoised values built from them need `locale` (or `t`) in their deps.
- Dates/numbers: `useI18n()` also returns `formatDate`, `formatDateTime`, `formatTime`, `formatNumber`, `compareText`, and `intlTag` (`en-GB` / `id-ID`); never pass a fixed locale like `"id-ID"` to `toLocaleString`.
- The language is chosen in the top bar (`src/shell/LanguageSwitcher.tsx`) and persisted in `localStorage` (`aap_locale`). Backend errors, task titles sent by Rust (mapped in `backgroundTaskFormat.ts`), and plugin-supplied texts from `plugin.yaml` are not translated.
- Rust: only Module 11's HTML report has UI wording; it takes `lang` (`"en"` / `"id"`, default English) and reads its phrases from `modules/module_11/report_text.rs`. Keep both tables complete when adding report text.

### Colours and theme (light, dark, system)

Every colour and radius comes from `src/styles/tokens.css`; never write a raw hex/rgb colour or a module-specific colour variable in a component, a CSS file or an inline style.

- Use the semantic tokens only: `--bg`, `--surface`, `--surface-raised`, `--surface-muted`, `--surface-chip`, `--surface-hover`, `--surface-inverse`, `--overlay-1..3`, `--backdrop`, `--border`, `--border-strong`, `--border-control`, `--text`, `--text-body`, `--text-muted`, `--text-subtle`, `--text-inverse`, `--accent` (+ `-hover`, `-contrast`, `-text`, `-tint`, `-tint-strong`), `--focus-ring`, `--highlight`, `--success`/`--warning`/`--danger` (+ `-text`, `-tint`, `-border`, `-contrast`), `--data-1..8` (chart series) and `--radius-control|tile|panel|pill`. Text on a filled `--accent` uses `--accent-contrast`; on `--surface-inverse` it uses `--text-inverse`.
- Each token has a light and a dark value. `src/lib/theme.ts` sets `data-theme` on `<html>` and `bp6-dark` on `<body>`; the choice (System / Light / Dark, default System) is made in the top bar (`src/shell/ThemeSwitcher.tsx`) and stored in `localStorage` (`aap_theme`). A new palette is a change to `tokens.css` alone.
- Blueprint and Leaflet are re-coloured in `src/styles/vendor-theme.css` (Blueprint 6 `--bp-*` variables plus a few component rules); add Blueprint overrides there, not in feature CSS.
- Inline styles in TSX and HTML strings (Leaflet popups) use `var(--token)` strings too. Exceptions that keep literal colours: map overlays drawn on imagery (Leaflet path/marker options, layer and session palettes) and user-chosen data colours (`display_color`).

### Adding new Tauri commands (2 required steps)

1. Implement the `#[tauri::command]` function in `src-tauri/src/commands/` — never in `modules/`, `plugin_manager/`, or `lib.rs` (thin — parse/validate, delegate to the module's logic in `modules/module_NN/`, map errors). Stateful commands take `tauri::State<AppState>` (`AppState` in `lib.rs` holds the plugin registry, the plugin job tracker, the shared SQLite connection and `library_root`; `BackgroundTasks`, `SessionStore`, `MapStore`, and `ResultStore` are separate managed states).
2. Register it in `invoke_handler(tauri::generate_handler![...])` in `src-tauri/src/lib.rs`.

**Do NOT add capability entries for custom commands.** They are auto-allowed; an unknown `allow-*` entry in `src-tauri/capabilities/default.json` breaks the Tauri build script ("Permission ... not found"). That file is only for plugin/core permissions (e.g. `opener:default`, `dialog:default`).

### Rustdoc: module entries in `lib.rs`

Each module gets a `## Module N — Name` section in the crate docs at the top of `src-tauri/src/lib.rs`, separated by `//! ---`. Follow the Module 1/2/3 shape:

1. One-paragraph description.
2. Component bullets — backticked module paths. If the module has deep docs, put them in the submodule's own rustdoc and link to it (e.g. ``[`map_controller`]``) instead of inlining detail; keep the `lib.rs` entry short. The linked module must be `pub` or the intra-doc link warns.
3. `### Tauri Commands` table (`| Command | Description |`) listing that module's registered commands. Plugin modules (4/7/8) instead use a `### Plugin Contract` table (Architecture/Interface/Entrypoint/CLI/Execution/Progress) plus a `main()` code block — `python` fences for `main.py`, `rust,ignore` for binary entrypoints (a bare `rust` `fn main` doctest fails clippy's `needless_doctest_main`). Escape `|` inside table cells as `\|`.
4. A `**Status**:` paragraph — what's implemented vs `todo!()` stubs.

There is also a `## Development Priorities` table right after the intro; keep it in sync when module scope changes.

### Rustdoc: every public item

`src-tauri` and `crates/aap-geo` set `#![warn(missing_docs)]`, and `npm run lint:rust` runs Clippy on both with `-D warnings`, so a public item without a `///` comment fails the pre-commit hook and CI. The plugin libraries under `plugins/` set the same lint, but no hook runs Clippy on them: check them by hand. That covers structs, fields, enum variants (and their named fields), functions, methods, constants, type aliases, modules and `diesel::table!` tables and columns. Write one short sentence on what the item is or does; give units (metres, percent, RFC 3339) where they matter. Run `cargo doc --manifest-path src-tauri/Cargo.toml --no-deps` before pushing: it must print no warnings (an intra-doc link to a private item warns, so write those names in backticks instead of `[...]`).

### Plugin contract

Each plugin declares everything in one `plugin.yaml` (`metadata`, `runtime`, `parameters`, inputs/outputs), validated against `schemas/plugin.schema.yaml`. The old JSON layout (`manifest.json` + `parameters.json` …) is gone: discovery skips a directory that has `manifest.json` but no `plugin.yaml`. See `plugins/template/` for the canonical starter.

Runtime types: `python`, `binary`, `wasm`. The executor writes `payload.yaml` into the job's output dir and the plugin writes `result.yaml` (CLI: `--healthcheck` | `--input <payload.yaml> --output <result.yaml>`). Plugins run as async subprocesses with timeout enforcement and stdout progress streaming (`PROGRESS:{json}` lines). Enabled/disabled state persists in `<app-data-dir>/plugins/plugin_state.yaml` (see **Plugin folders** below).

Requests are checked against the plugin's own contract before anything runs (`plugin_manager/executor/request_validation.rs`, pure): the MIME type must be in `inputs.supported_mime_types` (`UNSUPPORTED_MIME_TYPE`), and declared `number`/`select`/`boolean` parameters must match type, `min`/`max` and `options` (`INVALID_PARAMETERS`). Form strings are normalised to the declared type, and `null` (or `"auto"` for a `number`, which Module 4 reads as the method's default threshold) drops the key. Undeclared keys and `string` parameters pass through untouched on purpose: Modules 3 and 9 inject contextual values such as `image_bounds`. The RGB plugins in this repository (4 and 5) repeat these checks themselves against their build-time-embedded `plugin.yaml` and reject JPEGs whose picture is incomplete (sequential and progressive Huffman JPEGs: every scan must contain every block the header promises and, by the end marker, every coefficient must be delivered to full precision, so data cut short and given a new end marker fails, even between progressive scans; lossless, hierarchical and arithmetic-coded JPEGs are rejected), via a `src/contract_check.rs` that is copied identically into each crate, together with its `testdata/` fixtures. Its JPEG check is the same code as `src-tauri/src/modules/module_01/jpeg_integrity.rs`: change all three together (the Vegetation Condition repository carries its own copy, which this test no longer pins). `jpeg_integrity`'s `plugin_copies_match_this_check` test (run by CI) fails if they drift.

### Key constraints

- **Failing plugins MUST NOT crash the core app.** All plugin execution is isolated via async subprocesses (Tokio). Design plugin boundaries with this in mind.
- **Local DB is SQLite via `rusqlite` / Diesel.** `run()` in `lib.rs` resolves the database location in one pure step (`plan_db_location`): an existing `<app-data-dir>/aerial.db` wins; `AAP_DB_PATH` overrides it; otherwise a legacy dev placeholder `./aerial.db` in the CWD is copied (never moved) into the app-data dir so history survives. The shared `rusqlite` connection lives in `AppState.db` (`Arc<Mutex<rusqlite::Connection>>`) with startup additive migrations for `modules::module_01::init_schema`, `drone_profile_store::migrate_drone_profile_schema`, `modules::module_09::migrate_plot_schema`, `modules::module_09::indicators::migrate_indicator_schema`, and `modules::module_10::comparisons::migrate_comparison_schema` (Modules 3 and 2 migrate over Diesel via `MapStore` and `ResultStore`). Module 1's routine reads/writes go through Diesel (`SessionStore`), Module 2's `plugin_image_result` persistence goes through Diesel (`ResultStore`, with `legacy_compat` delegating external `&rusqlite::Connection` callers via Diesel) while `executor` and `batch` read library `project`/`session`/`image` rows via Module 1's cloneable `SessionStore`, and Module 3 persists through Diesel (`MapStore`). The database path is absolute so background library sweeps and data access remain stable across working directories.
- **Module 3 persists through Diesel, not the shared rusqlite connection.** `run()` calls `modules::module_03::db_io::init_orm_db(&db_path)`, which opens a process-wide Diesel `SqliteConnection` (WAL, foreign keys) to the same `aerial.db`, then runs `migrate_map_schema` on it (tables `aoi`, `annotation`, `layer`, `photo`, `sp_result`, `sp_result_feature`). Module 3 code reaches it through `db_io::with_db_connection` / `with_global_db_connection`. The old JSON-file storage and its startup importer are gone.
- **Module 3 files live in `<app-data-dir>/map_storage/`**, never in the repo. `storage_utils::get_storage_root()` resolves `AAP_STORAGE_DIR` first, then the root set by `init_storage_root` in `run()`, then an OS-temp fallback. The Tauri asset protocol scope is `$APPDATA/map_storage/**` (`tauri.conf.json`), so the webview can only load files from there. The `/map_storage` middleware in `vite.config.ts` still serves the repo-local `./map_storage/`, which only matters for `npm run dev` without Tauri.
- **Module 11 exports** go to the path chosen in the Save As dialog, otherwise to the OS Downloads folder (falling back to `<map_storage>/exports/`). Each export runs as a `DashboardExport` background task. Dashboard counts keep image runs (`plugin_image_result`) and plot runs (`plot_indicator`) apart: per-plugin `images`/`plots`, totals `imagePluginResults`/`plotPluginRuns`, with `pluginResults` as their sum; never add plot runs into an image count.
- **Drone metadata profiles (Module 1):** a non-DJI drone's own tags are read through a recipe (`aap-drone-recipe/v1` YAML, a closed step set: `map`, `copy`, `offset`, `scale`, `focal_35mm_from_sensor`) stored one per make/model/firmware in `drone_profile`. Import applies the matching recipe in `import_io::metadata_from_copy`, before the row and its GSD are built; an image with no matching profile is untouched. Recipes are data, never code: add a new step to `RecipeStep` (`models/drone_profile.rs`) and `drone_recipe::apply_recipe`/`validate_step`, never an escape hatch. Users get recipes by pasting a prompt into any external LLM; the app holds no LLM API keys. The UI is `DroneProfileDialog` (session view): copy request → paste recipe → dry-run checks (`drone_checks`; `fail` blocks saving and sharing) → save and apply to the session → optional contribution shared through the GitHub issue template (copy the contribution YAML, then open the template). `read_raw_tags` includes GPS, so redact it before anything leaves the app.
- **Module data tables:** `plot` + `plot_indicator` (Module 9: boundaries with geodesic area/perimeter, latest plugin metric per plot), `temporal_comparison` (Module 10 history), and `plugin_image_result` (latest plugin metrics + artifact paths per image, written by `publish_plugin_run`). Downstream modules MUST read these instead of recomputing plugin output — Module 10 prefers stored coverage/masks and only falls back to its own ExG rule. GSD is computed once per image by Module 1 (`modules::module_01::gsd`, stored as `image.gsd_m`/`gsd_source`, older rows backfilled at startup) and reaches plugins as `target.metadata.gsd_m`; plugins use it before their own altitude/field-of-view estimate. The photo footprint built from it is likewise computed once (`modules::module_01::footprint`, via `aap_geo::photo_bounds`), derived on read (never stored), and reaches plugins as `target.metadata.bounds` and the frontend as `footprint_bounds` / `footprintBounds` on Module 1 images, Module 3 photos and Module 10 observations; Modules 3/9/10 draw that box and never compute their own. Plugins pick image bounds in one order (`aap_geo::resolve_photo_bounds`): `image_bounds` parameter, AOI, `metadata.bounds` (unless a GSD parameter overrides the scale), then GPS + GSD. A request's `aoi` must be a WGS84 Polygon/MultiPolygon (or a valid `geojson_bbox`), else it is rejected with `INVALID_AOI` before the plugin runs. Footprints are turned by `image.heading_deg` (EXIF `GPSImgDirection`, else the XMP gimbal yaw, else the flight yaw: `modules::module_01::camera_heading`), but plugins still get the unrotated north-up `image_bounds` box: the app moves AOIs/plots into the photo's frame before a run and turns the output back on publish (`photoFrame` argument of `publish_plugin_run`; Module 10 turns its masks itself). Keep both directions in step when adding a flow that runs a plugin on a flight photo. `relative_altitude` in payloads is only the XMP height above take-off, never the sea-level `gps_altitude_m`.
- **Plugin runs live in `<app-data-dir>/plugin_runs/`**, never the OS temp folder (`executor::init_job_root` in `run()`; temp is only a fallback for tests). Failed/aborted runs are deleted at once; a startup sweep (`executor::sweep_startup_job_dirs`, planned by `job_retention`) reads the user's retention setting from `<app-data-dir>/run_retention.yaml` (`7_days` default, `30_days`, or `never`; `AAP_JOB_RETENTION_DAYS` overrides when valid, and a corrupt file pauses automatic sweeping) and removes unreferenced `exec_<date>_*` folders in both `plugin_runs/` and the OS temp folder (where older runs live). Users can also preview and manually delete unreferenced runs older than 15 seconds (`MANUAL_CLEANUP_MIN_AGE`, protecting DB references and all `ActiveJobTracker` entries) from the Plugin Manager UI. Never delete a referenced run folder: Modules 10/11 read those artifacts.
- **Plugin folders** (`resolve_plugins_dir` in `lib.rs`, decided once in `run()`): both `.zip` installs and `plugin_state.yaml` live in the single writable `<app-data-dir>/plugins` directory in both debug (`npm run tauri dev`) and release builds. The app never reads `<repo>/plugins/` directly at runtime, and starts with an empty plugin list on a clean app-data dir; install plugins from `.zip` archives (`npm run plugins:build && npm run plugins:pack` writes zips to `plugins/dist/`). Legacy `source: builtin` / `source: user` keys in older `plugin_state.yaml` files are ignored on load without resetting existing plugin settings.
- **Plugin assets (model weights) are downloaded, never bundled.** A plugin lists them under `assets:` in `plugin.yaml` (`path`, `https` `url`, `sha256`, `size_bytes`; checked by `plugin_manager::assets::core::validate_assets`). The user confirms each download in the Plugin Manager; it runs as a `PluginAssetDownload` background task into `<app-data-dir>/plugin_assets/<id>/<path>` (`<file>.part`, kept only if size and SHA-256 match). Every plugin process (run and health check) gets that folder in `AAP_PLUGIN_ASSETS_DIR`, and a plugin must look there before its own folder (in their own repositories: Land Cover `src/paths.rs`, Tree Detection `src/assets.rs`). A model is hosted on HuggingFace as `url` (pinned to a commit in `resolve/<sha>/`; GitHub release downloads are very slow from some Indonesian networks) with a GitHub release of the plugin's own repository as a `mirrors` entry (Module 8: `lambdaz2404/aerial-landcover-deeplabv3plus`, mirror on release `v1.1.0` of `Lambdasz/Aerial-Plugin-RGB-Landcover-Classification`; Module 7: `deepforest-tree.onnx` on `lambdaz2404/aerial-tree-detection-and-counting-deepforest`, mirror on release `v1.3.0` of `Lambdasz/Aerial-Plugin-Tree-Detection`). A download that stops leaves `<file>.part`, which the next attempt resumes with an HTTP `Range` request. Cargo features a plugin needs in its shipped build go in its `Cargo.toml` under `[package.metadata.aap] release-features` (Modules 7 and 8: `onnx`), which `npm run plugins:build` reads.
- **Demo plugins start disabled.** A `plugin.yaml` with `demo` in `metadata.tags` (`template`) is discovered disabled (`discovery_core::default_enabled`); a saved `plugin_state.yaml` entry still wins. Health checks must report `unhealthy` when the default configuration cannot run (missing model weights or ONNX feature), not just when the plugin's own files are broken.
- **Disk-side deletion is batched-trash, not rm.** Callbacks that remove or move files never delete outright: content moves into `<library_root>/.trash/<unix-seconds>-<pid>/` (session-relative layout, no-clobber per file), and batches older than 30 days are purged by the next sweep. `delete_session` attempts a real removal first; if that fails part-way the whole left-over folder is rescued into the current trash batch and only then may it report `files_left=true`.
- **Imported images are copied into an app-owned library.** `AppState.library_root` (`Arc<PathBuf>`) is resolved once in `run()`: `<app-data-dir>/library`, overridable with `AAP_LIBRARY_ROOT`. `commands::import::import_images` copies each accepted file there before recording it, and `image.file_path` stores the copy's absolute path — never the user's original, which may be moved or deleted. Layout: `<library_root>/projects/<project_id>/sessions/<session_id>/images/<file_name>`. The originals are read-only. List thumbnails are derived cache under `<library_root>/.thumbs` (keyed by source path, mtime, and size — outside `projects/`, so the orphan sweep never touches them); import warms one entry per copy on a detached thread so opening a session list stays a cache read without slowing the import, and `thumbnail_image` does its file work on a blocking thread.
- **Vite port is fixed at 1420** (`strictPort: true` in `vite.config.ts`) because Tauri's `devUrl` expects it (`src-tauri/tauri.conf.json`). `src-tauri/**`, `map_storage/**` and `storage/**` are excluded from Vite's file watcher.
- **TypeScript strict mode** is enabled (`tsconfig.json`): `noUnusedLocals`, `noUnusedParameters`, `noFallthroughCasesInSwitch`.
- **Prettier**: semicolons on, double quotes, trailing commas, 100 char print width.

### Where new code goes

- New Tauri command → `src-tauri/src/commands/` only (one file per domain, e.g. `session.rs`) + register in `lib.rs` (no capability entry — see above).
- Command bodies MUST stay thin — logic belongs in `src-tauri/src/modules/module_NN/`.
- New Rust data model → `src-tauri/src/models/`.
- New TypeScript helper → `src/lib/`.
- New UI → `src/features/<feature>/` (note: pages currently live in `src/modules/module-NN/`). Promote to shared `src/components/` only when 2+ features need it.
- New plugin → its own directory under `plugins/` following the template structure.
- Module docs → update that module's `## Module N` entry in `lib.rs` (rustdoc convention above) in the same change.

## Reference files

- `src-tauri/src/lib.rs` crate docs — full project brief (11 modules, possible features) + module index/status (see rustdoc convention above).
- `CONTRIBUTING.md` — full development workflow, branching, PR process.
- `README.md` — project overview and getting started.
- `src-tauri/src/plugin_manager/DOCS/` — detailed plugin system design docs (6 files).
- `docs/modules/module_3/` — comprehensive Module 03 architecture, pipeline, and IPC mapping documentation.
- `.github/workflows/ci.yml` — CI pipeline definition.
- `.github/pull_request_template.md` — PR checklist.
