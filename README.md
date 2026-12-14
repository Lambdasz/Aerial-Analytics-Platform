# Aerial Analytics Platform

The Aerial Analytics Platform is designed to process and analyze RGB aerial imagery captured using standard drones. The platform uses a plugin-based architecture so that analytical capabilities can be added independently without modifying the core system.

<p align="center">
    <img
      src="docs/thumbnail.webp"
      alt="Watch Aerial Analytics Platform Trailer"
      width="100%"
    >
</p>

[![TypeScript](https://img.shields.io/badge/TypeScript-6-D2691E?style=for-the-badge&logo=typescript&logoColor=white)](https://www.typescriptlang.org/)
[![Rust](https://img.shields.io/badge/Rust-2021-8B0000?style=for-the-badge&logo=rust&logoColor=white)](https://rust-lang.org/)
[![rusqlite](https://img.shields.io/badge/rusqlite-0.32-D2691E?style=for-the-badge&logo=sqlite&logoColor=white)](https://github.com/rusqlite/rusqlite)
[![Blueprint](https://img.shields.io/badge/Blueprint.js-6-8B0000?style=for-the-badge&logo=blueprint&logoColor=white)](https://blueprintjs.com/)
[![React](https://img.shields.io/badge/React-19-D2691E?style=for-the-badge&logo=react&logoColor=white)](https://react.dev/)
[![Vite](https://img.shields.io/badge/Vite-8-8B0000?style=for-the-badge&logo=vite&logoColor=white)](https://vite.dev/)
[![Tauri](https://img.shields.io/badge/Tauri-2-D2691E?style=for-the-badge&logo=tauri&logoColor=white)](https://v2.tauri.app/)
[![ESLint](https://img.shields.io/badge/ESLint-9-8B0000?style=for-the-badge&logo=eslint&logoColor=white)](https://eslint.org/)
[![Prettier](https://img.shields.io/badge/Prettier-3-D2691E?style=for-the-badge&logo=prettier&logoColor=white)](https://prettier.io/)
[![commitlint](https://img.shields.io/badge/commitlint-20-8B0000?style=for-the-badge&logo=commitlint&logoColor=white)](https://commitlint.js.org/)
[![Husky](https://img.shields.io/badge/Husky-9-D2691E?style=for-the-badge&logo=husky&logoColor=white)](https://typicode.github.io/husky/)
[![Node](https://img.shields.io/badge/Node.js-%3E%3D24-8B0000?style=for-the-badge&logo=nodedotjs&logoColor=white)](https://nodejs.org)
[![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-D2691E?style=for-the-badge&logo=opensourceinitiative&logoColor=white)](LICENSE.md)

## Table of Contents

<!-- prettier-ignore-start -->
<!-- TOC -->
* [Aerial Analytics Platform](#aerial-analytics-platform)
  * [Table of Contents](#table-of-contents)
  * [Screenshots](#screenshots)
  * [Tech Stack](#tech-stack)
  * [Download](#download)
  * [Getting Started](#getting-started)
    * [1. Clone the repo](#1-clone-the-repo)
    * [2. Install project dependencies](#2-install-project-dependencies)
    * [3. Development](#3-development)
    * [Where the app keeps its data](#where-the-app-keeps-its-data)
  * [Dealing with Dependencies](#dealing-with-dependencies)
  * [Available Scripts](#available-scripts)
    * [Generating Rust Documentation](#generating-rust-documentation)
  * [Continuous Integration](#continuous-integration)
  * [Project Structure](#project-structure)
  * [Contributing](#contributing)
  * [Security](#security)
  * [Copyright & License](#copyright--license)
<!-- TOC -->
<!-- prettier-ignore-end -->

## Screenshots

Screenshots use six photographs of Aukerman Park, Ohio, from the public OpenDroneMap [`odm_data_aukerman`](https://github.com/OpenDroneMap/odm_data_aukerman) dataset. Map data © OpenStreetMap contributors.

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/screenshots/projects-sessions.webp" alt="Flight Sessions page with project summary tiles">
      <p><b>Projects and flight sessions</b> (Module 1). Import drone photos into projects and sessions; metadata, GPS and blur scores are read on import.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/screenshots/plugin-manager.webp" alt="Plugin Manager listing the installed analysis plugins">
      <p><b>Plugin Manager</b> (Module 2). Health-check, enable, configure and run the analysis plugins.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/screenshots/aoi-analysis.webp" alt="Analysis menu for an area of interest with the target image and available plugins">
      <p><b>Area-of-interest analysis</b> (Module 3). Draw an area on the map and run any plugin on the photo or orthomosaic that covers it best.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/screenshots/plot-analytics.webp" alt="Plots tab with three plots and the comparison panel">
      <p><b>Plot analytics</b> (Module 9). Turn areas into plots, collect indicators from every plugin, and rank the plots.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/screenshots/vegetation-condition.webp" alt="A photo with its condition-class map and yellowing and browning masks">
      <p><b>Vegetation condition</b> (Module 6). Vigour and stress classes, yellowing and browning, from RGB colour alone.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/screenshots/tree-detection.webp" alt="Drone photo with a box drawn around each detected tree crown">
      <p><b>Tree detection and counting</b> (Module 7). DeepForest finds individual crowns and reports the count and density.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/screenshots/temporal-change.webp" alt="Map of vegetation gain and loss areas between two flight sessions">
      <p><b>Temporal change</b> (Module 10). Compare two flights and outline where vegetation was gained or lost.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/screenshots/dashboard.webp" alt="Analytics summary with session, image, plot and plugin counts and a plot comparison chart">
      <p><b>Dashboard</b> (Module 11). Project totals, plot comparison, charts and a searchable result explorer.</p>
    </td>
  </tr>
  <tr>
    <td colspan="2" align="center">
      <img src="docs/images/screenshots/html-report.webp" alt="Export preview of the printable HTML report" width="600">
      <p><b>Exports and reports</b> (Module 11). CSV, GeoJSON, JSON, or a print-ready HTML report.</p>
    </td>
  </tr>
</table>

## Tech Stack

- **Frontend Language**: [TypeScript 6](https://www.typescriptlang.org/)
- **Backend Language**: [Rust](https://rust-lang.org/)
- **Database**: [SQLite](https://sqlite.org/) via [rusqlite 0.32](https://github.com/rusqlite/rusqlite) (bundled) and [Diesel 2.4](https://diesel.rs/) (Module 1 routine queries, Module 2 result store, Module 3 persistence)
- **Shared geometry**: [`crates/aap-geo`](crates/aap-geo) — WGS84 photo footprints, pixel ↔ lon/lat and AOI masks, used by the backend and every Rust plugin
- **UI Framework**: [React 19](https://react.dev/)
- **UI Component Library**: [Blueprint.js](https://blueprintjs.com/)
- **Map**: [Leaflet](https://leafletjs.com/) / [react-leaflet](https://react-leaflet.js.org/)
- **Build Tool & Web Server**: [Vite 8](https://vite.dev/)
- **Desktop App Framework**: [Tauri 2](https://v2.tauri.app/)
- **Node**: [Node.js 24](https://nodejs.org/en)
- **Development & Tooling**:
  - Code Linting: [ESLint 9](https://eslint.org/), [Clippy](https://github.com/rust-lang/rust-clippy)
  - Commit Message Linting: [commitlint 20](https://commitlint.js.org/)
  - Formatting: [Prettier 3](https://prettier.io/), [rustfmt](https://github.com/rust-lang/rustfmt)
  - Git Hooks: [Husky 9](https://typicode.github.io/husky/)
  - Testing: [Vitest 5](https://vitest.dev/) (frontend), `cargo test` (backend and Rust plugins)

## Download

Installers for every release are on the
[Releases page](https://github.com/Lambdasz/Aerial-Analytics-Platform/releases/latest):

- **Linux**: `.deb` (Debian, Ubuntu and derivatives) or `.AppImage` (most other distributions).
- **Windows**: the `-setup.exe` installer. It is not code-signed, so Windows SmartScreen warns on the
  first run.
- **macOS**: the universal `.dmg` (Apple silicon and Intel). It is not notarized,
  so macOS blocks the first launch until you allow it under System Settings → Privacy & Security.

The app ships without analysis plugins. Plugin `.zip` files are attached to releases (so far for
Linux x86_64 only) and installed from the **Plugin Manager**; a plugin that needs model weights
downloads them there when you confirm. A plugin zip only runs on the operating system and processor
named in its file name.

To build the app yourself, follow [Getting Started](#getting-started).

## Getting Started

In order to start building this project, you'll first need to install a few dependencies:

1. Tauri System Dependencies
2. Rust with cargo package manager
3. Node.js with npm package manager

Refer to Tauri's short, very straightforward [Prerequisites Guide](https://v2.tauri.app/start/prerequisites/) to help you prepare.

### 1. Clone the repo

```bash
git clone https://github.com/Lambdasz/Aerial-Analytics-Platform.git

# Or if you prefer SSH:
git clone git@github.com:Lambdasz/Aerial-Analytics-Platform.git

# Then, enter the directory
cd Aerial-Analytics-Platform
```

### 2. Install project dependencies

```bash
npm ci
```

> [!CAUTION]
> ALWAYS USE `npm ci` (clean install), NOT `npm install` to ensure you used the lockfile-locked versions and avoid merge conflict on the lockfile.

### 3. Development

To start the development server only without Tauri, run:

```bash
npm run dev
```

To start both development server and run Tauri for Desktop development, run:

```bash
npm run tauri dev
```

> [!NOTE]
> This command will make the Rust package manager (cargo) to download and build all the required packages from `src-tauri/Cargo.lock`. First run may take a while since these packages are not cached on your machine yet.

To build the Tauri app for distribution, run:

```bash
npm run tauri build
```

### Where the app keeps its data

The desktop app stores everything in the OS app-data directory, not in the repository:

| Data                                    | Default location              | Override           |
| --------------------------------------- | ----------------------------- | ------------------ |
| SQLite database                         | `<app-data-dir>/aerial.db`    | `AAP_DB_PATH`      |
| Imported images (copied from originals) | `<app-data-dir>/library/`     | `AAP_LIBRARY_ROOT` |
| Map Explorer files (orthos, photos)     | `<app-data-dir>/map_storage/` | `AAP_STORAGE_DIR`  |
| Plugin run outputs (masks, overlays)    | `<app-data-dir>/plugin_runs/` | none               |

Dashboard exports go to the path picked in the Save As dialog, or to your Downloads folder. Plugin run folders that no saved result uses are removed after 7 days.

## Dealing with Dependencies

> [!WARNING]
> **STOP!** If you do really want to do something with this project dependencies, you MUST:
>
> 1. Identify what dependencies you want to add. Check if they are compatible with current tech stack.
> 2. Notify [Project Lead](https://github.com/muhammadzaini213) or [Module 1 Lead](https://github.com/andinaufal120) that you want to add dependencies.
> 3. `git pull`, and create a new branch (e.g. `chore/add-react-router`, `chore/bump-eslint`) from `main`.
> 4. Update/add dependencies (steps described below), commit, push, and open a Pull Request (PR) against `main` immediately.
> 5. Notify [Project Lead](https://github.com/muhammadzaini213) or [Module 1 Lead](https://github.com/andinaufal120) that you have completed your work and one of them will merge your PR onto main.
> 6. Checkout to another local branch (such as `main`), and run `git pull` immediately.
>
> Dependency-related branches are intended to be **very short-lived** (i.e. must be merged and deleted under 1 day after creating the branch). Chaos forces us to put dependencies guideline under the root README instead on CONTRIBUTING.md.

To **ADD NEW** Node dependencies, run:

```bash
npm install package-1 package-2 ... package-n
```

For Rust dependencies (crates), run:

```bash
cargo add --manifest-path src-tauri/Cargo.toml package-1 package-2 ... package-n
```

To bump dependency versions (i.e. manually update dependencies), run:

```bash
# For Node.js dependencies:
npm update

# And for Rust dependencies:
cargo update
```

> [!TIP]
> Dependencies update is usually handled by bot or the Module 1 as repository maintainers, so you as developers don't have to.

## Available Scripts

| Task                            | Command                                           |
| ------------------------------- | ------------------------------------------------- |
| Start dev server                | `npm run dev`                                     |
| Run Tauri desktop app           | `npm run tauri dev`                               |
| Build the Vite app              | `npm run build`                                   |
| Build the Tauri app             | `npm run tauri build`                             |
| Run ESLint                      | `npm run lint`                                    |
| Run Rust linting (clippy)       | `npm run lint:rust`                               |
| Fix ESLint issues               | `npm run lint:fix`                                |
| Check Prettier formatting       | `npm run format:check`                            |
| Check Rust formatting (rustfmt) | `npm run format:rust:check`                       |
| Fix Prettier formatting issues  | `npm run format`                                  |
| Fix Rust formatting issues      | `npm run format:rust`                             |
| Run frontend unit tests         | `npm run test:unit`                               |
| Run backend tests               | `cargo test --manifest-path src-tauri/Cargo.toml` |
| Build every Rust plugin         | `npm run plugins:build`                           |
| Pack installable plugin zips    | `npm run plugins:pack`                            |
| Bump the app version            | `npm run version:bump -- <x.y.z\|patch\|minor>`   |
| Generate Rust docs              | see below                                         |

To run a single test file or test:

```bash
npx vitest run src/modules/module-09/plotAnalytics.test.ts
```

```bash
cargo test --manifest-path src-tauri/Cargo.toml <test_name_filter>
```

> [!NOTE]
> Vitest is not part of the pre-commit hook or CI. Run `npm run test:unit` yourself when you change code that has a `*.test.ts` next to it.

Each plugin under `plugins/` is its own crate, tested with
`cargo test --manifest-path plugins/<dir>/Cargo.toml`. Build every plugin and copy each binary to the
path in its `plugin.yaml` `runtime.entrypoint` with `npm run plugins:build`.

The released app ships without plugins. Users install them as `.zip` files from the Plugin Manager:
`npm run plugins:build && npm run plugins:pack` writes one installable archive per plugin to
`plugins/dist/<id>-<version>-<os>-<arch>.zip`. Model weights are not bundled; the plugin lists them
under `assets:` and the user confirms the download in the Plugin Manager.

### Generating Rust Documentation

The backend uses rustdoc for API documentation. To generate and open the docs locally:

```bash
cargo doc --manifest-path src-tauri/Cargo.toml --document-private-items --open
```

- `--document-private-items` includes private functions, structs, and modules (useful during development).
- Output is written to `src-tauri/target/doc/aerial_analytics_platform_lib/index.html`.
- CI does not build or publish rustdoc — this is a local-only tool.

## Continuous Integration

Every push and pull request targeting `main` runs the [CI workflow](.github/workflows/ci.yml) via GitHub Actions:

- **Lint & format (JS/TS)**: ESLint (`npm run lint`) and Prettier (`npm run format:check`).
- **Lint, format & test (Rust)**: rustfmt (`npm run format:rust:check`), Clippy (`npm run lint:rust`),
  `cargo test --manifest-path src-tauri/Cargo.toml` and `cargo test --manifest-path crates/aap-geo/Cargo.toml`
  on `ubuntu-24.04`.
- **Build (Linux)**: verifies the Vite build (`npm run build`) and a Tauri build without bundling
  (`npm run tauri build -- --no-bundle`) succeed on `ubuntu-24.04`.
- **Build (Windows)**: the same build on `windows-latest`. It is informational and does not block a merge.

Plugin crates under `plugins/` and the Vitest suite are not built or tested in CI.

The build jobs only run once both lint jobs pass. The CI workflow does not publish anything; releases
are built by the **Release** workflow when a `v*` tag is pushed (see
[CONTRIBUTING.md § Releases](CONTRIBUTING.md#releases)).

## Project Structure

```bash
.
├── .github/                      # GitHub community health files
│   ├── actions/                  # Reusable CI actions (e.g. install-tauri-linux-deps)
│   ├── ISSUE_TEMPLATE/
│   │   ├── bug_report.yml
│   │   ├── config.yml
│   │   ├── drone_profile.yml     # Share a drone metadata recipe
│   │   └── feature_request.yml
│   ├── pull_request_template.md
│   └── workflows/
│       ├── ci.yml                # CI pipeline: lint, format, tests and build
│       ├── linux-release.yml     # "Release": builds and attaches installers on a v* tag
│       ├── version-bump.yml      # Manual: bumps every version field and opens a PR
│       ├── build-plugin-zips-*.yml # Manual: plugin zips for macOS / Windows
│       ├── auto-merge.yml        # `automerge` label → GitHub auto-merge
│       └── pages.yml             # Project website (site/)
├── crates/
│   └── aap-geo/                  # Shared WGS84 geometry crate (backend + every Rust plugin)
├── docs/                         # Project documentation
│   ├── dev/                      # Development notes
│   ├── images/                   # Screenshots used by the README and the PDFs
│   ├── modules/                  # Comprehensive module architectural documentation
│   │   └── module_3/             # Module 3 (Map Explorer) dual-language docs (en/ & id/)
│   ├── technical/                # Technical Reference PDF and its ReportLab source
│   ├── user-guide/               # User Guide PDF
│   ├── README.md                 # Documentation index
│   └── README_m1.md              # Module 1 notes
├── CONTRIBUTING.md               # Contribution guidelines
├── eslint.config.js              # JavaScript/TypeScript linting rules
├── index.html                    # HTML entry point for the web app
├── LICENSE.md                    # GNU GPL v3.0 License
├── package.json                  # Node.js dependencies and scripts
├── package-lock.json             # Locked versions of npm dependencies
├── plugins/                      # Analytical plugins (Module 2: Extension System), one plugin.yaml each
│   ├── rgb-vegetation-detection/ # Vegetation detection plugin (Rust binary)
│   ├── rgb-landcover-classification/  # Land-cover classification plugin (Rust binary, optional ONNX)
│   ├── vegetation_coverage_analytics/ # Vegetation coverage + zonation plugin (Rust)
│   ├── vegetation_condition_analysis/ # Vegetation condition plugin (Rust)
│   ├── tree_detection/           # Tree detection plugin (Rust + DeepForest via ONNX)
│   └── template/                 # Canonical starter template for new plugins (Rust binary)
├── public/                       # Static assets served directly
│   ├── tauri.svg
│   └── vite.svg
├── README.md                     # Project documentation
├── packaging/                    # Linux desktop entry, AppStream metainfo and Flatpak packaging
├── scripts/                      # Repository tooling
│   ├── bump-version.mjs          # Bumps every version field (`version:bump`)
│   ├── gen_projection_golden.py  # Generates golden data for projection tests
│   └── plugins.mjs               # Builds and packs every plugin (`plugins:build`, `plugins:pack`)
├── schemas/                      # YAML schemas for plugin contracts
│   ├── plugin.schema.yaml        # plugin.yaml manifest schema
│   ├── execution_payload.schema.yaml
│   └── execution_result.schema.yaml
├── SECURITY.md                   # Vulnerability reporting policy
├── src/                          # React frontend application source
│   ├── main.tsx                  # Application entry point
│   ├── App.tsx                   # Root React component → AppShell
│   ├── shell/                    # App shell, sidebar, module routing
│   │   ├── AppShell.tsx
│   │   ├── Sidebar.tsx
│   │   └── modules.ts           # Module registry for sidebar navigation
│   ├── modules/                  # Per-module page components
│   │   ├── module-01/            # Image & Project Manager page
│   │   ├── module-02/            # Plugin System page
│   │   ├── module-03/            # Map Explorer (Leaflet, AOI, layers; atomic-design tree)
│   │   ├── module-09/            # Area & Plot Analytics: Plots tab panel (mounted in Map Explorer)
│   │   ├── module-10/            # Temporal Change Analysis page
│   │   └── module-11/            # Dashboard & Reporting page (plot comparison, export preview, HTML report)
│   ├── features/
│   │   └── background-tasks/     # Background task list UI
│   ├── component_plugin_manager/ # Plugin manager UI components
│   ├── components/               # Shared UI — only for components used by 2+ features
│   ├── hooks/                    # Shared React hooks
│   ├── lib/                      # Pure helper functions (no React, no Tauri)
│   │   └── i18n/                 # Typed English/Indonesian UI dictionary
│   ├── types/                    # Types shared across features
│   └── vite-env.d.ts             # Vite type definitions
├── src-tauri/                    # Rust backend and Tauri desktop configuration
│   ├── build.rs                  # Rust build script
│   ├── Cargo.toml                # Rust project manifest
│   ├── Cargo.lock                # Locked Rust dependency versions
│   ├── capabilities/             # ACL permissions — plugin/core only (custom commands are auto-allowed)
│   │   └── default.json
│   ├── rustfmt.toml              # Rust code formatting rules
│   ├── tauri.conf.json           # Tauri app config (devUrl: localhost:1420)
│   ├── icons/                    # App icons for each platform
│   ├── gen/schemas/              # Generated JSON schemas (do not edit by hand)
│   └── src/
│       ├── main.rs               # Binary entry point (calls lib::run())
│       ├── lib.rs                # Crate docs (module index) + run(): DB setup, migrations, command registry
│       ├── commands/             # #[tauri::command] fns — thin, no business logic
│       │   ├── session.rs        # Flight session CRUD commands
│       │   ├── import.rs         # Image import
│       │   ├── image_preview.rs  # Image previews and thumbnails
│       │   ├── project.rs        # Project CRUD
│       │   ├── publish.rs        # Publish plugin runs to the map
│       │   ├── plots.rs          # Plot CRUD, indicators, plot layer
│       │   ├── temporal.rs       # Module 10 temporal change analysis commands
│       │   ├── dashboard.rs      # Module 11 dashboard + exports
│       │   ├── plugins.rs        # Module 2 plugin jobs, registry and lifecycle
│       │   ├── background_tasks.rs # List/cancel/retry background tasks
│       │   ├── aoi_analysis.rs   # Clip an orthomosaic to an AOI for plugin runs
│       │   ├── e2e_tests.rs      # Command tests against a temp SQLite + library (test-only)
│       │   └── mod.rs
│       ├── models/               # Serde structs/enums shared with the frontend
│       │   ├── session.rs        # Flight session types
│       │   ├── image.rs          # Image import and image metadata types
│       │   ├── background_task.rs # Background task snapshots
│       │   └── mod.rs
│       ├── services/
│       │   └── background_tasks.rs # In-memory background task registry
│       ├── modules/
│       │   ├── module_01/        # Image import, metadata, sessions, blur detection, thumbnails, schema (Diesel ORM)
│       │   ├── module_03/        # Map Explorer backend: AOI, annotations, geometry, layers, ortho, photos, spatial results (Diesel ORM)
│       │   ├── module_09/        # Plots + per-plot indicators
│       │   ├── module_10/        # Temporal change analysis
│       │   └── module_11/        # Dashboard aggregation, exports, HTML report
│       ├── plugin_manager.rs     # Plugin manager entry (no mod.rs)
│       ├── plugin_manager/       # Plugin discovery, lifecycle, execution, error isolation
│       │   ├── executor/         # Async subprocess supervision
│       │   ├── registry/         # Plugin discovery, plugin.yaml validation, health checks
│       │   ├── lifecycle/        # Install, remove, enable/disable, plugin_state.yaml
│       │   ├── models/           # Plugin DTOs
│       │   ├── payload.rs        # Execution payload assembly
│       │   ├── result_handler.rs # Result parsing and run history
│       │   ├── result_store.rs   # Latest plugin results per image (SQLite)
│       │   ├── error.rs          # Plugin error types
│       │   └── DOCS/             # Detailed plugin system design docs
│       ├── map_controller.rs     # Facade re-exporting modules/module_03 for old call sites
│       └── plot.rs               # GeoJSON plot import and validation
├── test-data/                    # Test data files
├── commitlint.config.js          # Commitlint config (Conventional Commits)
├── eslint.config.js              # ESLint 9 flat config (TS/TSX)
├── .prettierrc.json              # Prettier config
├── .husky/                       # Git hooks (pre-commit, commit-msg)
├── index.html                    # HTML entry point for the web app
├── package.json                  # Node.js dependencies and scripts
├── package-lock.json             # Locked npm dependency versions
├── tsconfig.json                 # TypeScript config (strict mode)
├── tsconfig.node.json            # TypeScript config for Vite
├── vite.config.ts                # Vite bundler and dev server (port 1420)
├── AGENTS.md                     # AI agent instructions
├── CONTRIBUTING.md               # Contribution guidelines
├── SECURITY.md                   # Vulnerability reporting policy
└── LICENSE.md                    # GNU GPL v3.0 License
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) before working on development. Use the
[issue templates](.github/ISSUE_TEMPLATE) to report bugs or request features.

## Security

See [SECURITY.md](SECURITY.md) for how to report vulnerabilities.

## Copyright & License

Copyright © 2026 Lambdaz.

This software project is licensed under the GNU General Public License v3.0 or later. See [LICENSE.md](LICENSE.md).
