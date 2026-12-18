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
[![License: GPL-3.0](https://img.shields.io/badge/License-GPL--3.0-D2691E?style=for-the-badge&logo=opensourceinitiative&logoColor=white)](LICENSE)

## Table of Contents

<!-- prettier-ignore-start -->
<!-- TOC -->
* [Screenshots](#screenshots)
* [Modules](#modules)
* [Download](#download)
* [Development](#development)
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

## Modules

The platform is split into eleven modules. Modules 4–8 are analysis plugins, installed separately
as `.zip` files.

| #   | Module                                 | What it does                                                                                                                               |
| --- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | Aerial Image & Project Manager         | Projects, flight sessions, photo import, metadata, GSD, blur scores                                                                        |
| 2   | Plugin System & Extension Manager      | Install, enable, health-check and run plugins in isolation                                                                                 |
| 3   | Aerial Image Map Explorer              | Map with photos, orthomosaics, AOIs, annotations and plugin results                                                                        |
| 4   | RGB Vegetation Detection               | Vegetation masks from RGB photos (plugin)                                                                                                  |
| 5   | Vegetation Coverage Analytics          | Coverage and zonation (plugin)                                                                                                             |
| 6   | RGB Vegetation Condition Analysis      | Visible vegetation condition from RGB colour (plugin, [own repo](https://github.com/Lambdasz/Aerial-Plugin-Vegetation-Condition-Analysis)) |
| 7   | Tree Detection & Counting              | Tree detection with a DeepForest ONNX model (plugin, [own repo](https://github.com/Lambdasz/Aerial-Plugin-Tree-Detection))                 |
| 8   | RGB Land-Cover Classification          | Land-cover segmentation with an ONNX model (plugin, [own repo](https://github.com/Lambdasz/Aerial-Plugin-RGB-Landcover-Classification))    |
| 9   | Area & Plot Analytics                  | Plots, geodesic area and per-plot indicators (Plots tab in Module 3)                                                                       |
| 10  | Simple Temporal Change Analysis        | Compare two flights over the same area                                                                                                     |
| 11  | Aerial Analytics Dashboard & Reporting | Dashboard, exports and a printable HTML report                                                                                             |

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

To build the app yourself, see [Development](#development).

### Where the app keeps your data

The desktop app stores everything in the OS app-data directory, not in the repository:

| Data                                    | Default location              | Override           |
| --------------------------------------- | ----------------------------- | ------------------ |
| SQLite database                         | `<app-data-dir>/aerial.db`    | `AAP_DB_PATH`      |
| Imported images (copied from originals) | `<app-data-dir>/library/`     | `AAP_LIBRARY_ROOT` |
| Map Explorer files (orthos, photos)     | `<app-data-dir>/map_storage/` | `AAP_STORAGE_DIR`  |
| Plugin run outputs (masks, overlays)    | `<app-data-dir>/plugin_runs/` | none               |

Dashboard exports go to the path picked in the Save As dialog, or to your Downloads folder. Plugin run folders that no saved result uses are removed after 7 days.

## Development

You need the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) (system libraries,
Rust and Node.js 24). Then:

```bash
git clone https://github.com/Lambdasz/Aerial-Analytics-Platform.git
cd Aerial-Analytics-Platform
npm ci              # always npm ci, never npm install
npm run tauri dev   # first run builds the Rust dependencies and takes a while
```

The [Development Guide](docs/development.md) covers the tech stack, every script, tests, CI and the
project structure. [CONTRIBUTING.md](CONTRIBUTING.md) covers branches, commits, review and releases.

### Dependencies

> [!WARNING]
> **STOP!** If you do really want to do something with this project dependencies, you MUST:
>
> 1. Identify what dependencies you want to add. Check if they are compatible with current tech stack.
> 2. Notify [Project Lead](https://github.com/muhammadzaini213) or [Module 1 Lead](https://github.com/andinaufal120) that you want to add dependencies.
> 3. `git pull`, and create a new branch (e.g. `chore/add-react-router`, `chore/bump-eslint`) from `main`.
> 4. Update/add dependencies (commands in the [Development Guide](docs/development.md#dealing-with-dependencies)), commit, push, and open a Pull Request (PR) against `main` immediately.
> 5. Notify [Project Lead](https://github.com/muhammadzaini213) or [Module 1 Lead](https://github.com/andinaufal120) that you have completed your work and one of them will merge your PR onto main.
> 6. Checkout to another local branch (such as `main`), and run `git pull` immediately.
>
> Dependency-related branches are intended to be **very short-lived** (i.e. must be merged and deleted under 1 day after creating the branch). Chaos forces us to put dependencies guideline under the root README instead on CONTRIBUTING.md.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) before working on development. Use the
[issue templates](.github/ISSUE_TEMPLATE) to report bugs or request features.

## Security

See [SECURITY.md](SECURITY.md) for how to report vulnerabilities.

## Copyright & License

Copyright © 2026 Lambdaz.

This software project is licensed under the GNU General Public License v3.0 or later. See [LICENSE](LICENSE).
