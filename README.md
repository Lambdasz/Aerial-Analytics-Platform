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
* [Documentation](#documentation)
* [Development](#development)
* [Contributing](#contributing)
* [Privacy](#privacy)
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
      <img src="docs/images/screenshots/dashboard.webp" alt="Analytics summary with session, image, plot and plugin counts and a plot comparison chart">
      <p><b>Dashboard</b> (Module 11). Project totals, plot comparison, charts and a searchable result explorer.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/screenshots/html-report.webp" alt="Export preview of the printable HTML report">
      <p><b>Exports and reports</b> (Module 11). CSV, GeoJSON, JSON, or a print-ready HTML report.</p>
    </td>
  </tr>
</table>

## Modules

The release includes the modules below. Modules 4 and 5 are analysis plugins, installed separately
as `.zip` files.

| #   | Module                                 | What it does                                                         |
| --- | -------------------------------------- | -------------------------------------------------------------------- |
| 1   | Aerial Image & Project Manager         | Projects, flight sessions, photo import, metadata, GSD, blur scores  |
| 2   | Plugin System & Extension Manager      | Install, enable, health-check and run plugins in isolation           |
| 3   | Aerial Image Map Explorer              | Map with photos, orthomosaics, AOIs, annotations and plugin results  |
| 4   | RGB Vegetation Detection               | Vegetation masks from RGB photos (plugin)                            |
| 5   | Vegetation Coverage Analytics          | Coverage and zonation (plugin)                                       |
| 9   | Area & Plot Analytics                  | Plots, geodesic area and per-plot indicators (Plots tab in Module 3) |
| 11  | Aerial Analytics Dashboard & Reporting | Dashboard, exports and a printable HTML report                       |

## Download

### Linux (Flatpak)

On Linux (x86_64 and ARM64), from
[Flathub](https://flathub.org/apps/io.github.Lambdasz.Aerial-Analytics-Platform):

```bash
# add Flathub once, if it is not set up yet
flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo

flatpak install flathub io.github.Lambdasz.Aerial-Analytics-Platform
flatpak run io.github.Lambdasz.Aerial-Analytics-Platform
flatpak update io.github.Lambdasz.Aerial-Analytics-Platform

# uninstall; --delete-data also removes everything the app stored
flatpak uninstall --delete-data io.github.Lambdasz.Aerial-Analytics-Platform
```

### Windows (winget)

On Windows 10 and 11:

```powershell
winget install Lambdasz.AerialAnalyticsPlatform
winget upgrade Lambdasz.AerialAnalyticsPlatform
winget uninstall Lambdasz.AerialAnalyticsPlatform
```

The installer is not code-signed, so Windows SmartScreen may warn on the first run: choose
**More info → Run anyway**.

### macOS (Homebrew)

With [Homebrew](https://brew.sh), from the project's own tap:

```bash
# trust the tap once
brew trust lambdasz/tap

brew install --cask lambdasz/tap/aerial-analytics-platform
brew upgrade --cask aerial-analytics-platform
brew uninstall --cask aerial-analytics-platform
```

The app is not notarized, so macOS blocks the first launch until you choose **Open Anyway** under
System Settings → Privacy & Security.

### Plugins

The app ships without analysis plugins. Each plugin lives in its own repository, which attaches
its `.zip` files to its releases; install one from the **Plugin Manager**. A plugin that needs
model weights downloads them there when you confirm.

| Plugin                       | Repository                                                                                                             |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| RGB Vegetation Detection (4) | [Aerial-Plugin-RGB-Vegetation-Detection](https://github.com/Lambdasz/Aerial-Plugin-RGB-Vegetation-Detection)           |
| Vegetation Coverage (5)      | [Aerial-Plugin-Vegetation-Coverage-Analytics](https://github.com/Lambdasz/Aerial-Plugin-Vegetation-Coverage-Analytics) |
| Starter for a new plugin     | [Aerial-Plugin-Template](https://github.com/Lambdasz/Aerial-Plugin-Template)                                           |

## Documentation

| Document                                                                                      | For                                                                                         |
| --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| [User Guide](docs/user-guide/Aerial-Analytics-Platform-User-Guide.pdf) (PDF)                  | Using the app: projects, plugins, the map, plots and reports, step by step with screenshots |
| [Technical Reference](docs/technical/Aerial-Analytics-Platform-Technical-Reference.pdf) (PDF) | Architecture, data model, the plugin contract and every module                              |
| [Development Guide](docs/development.md)                                                      | Setting up, scripts, tests and CI                                                           |
| [docs/README.md](docs/README.md)                                                              | Index of all documentation in the repository                                                |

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
project structure. [CONTRIBUTING.md](CONTRIBUTING.md) covers branches, commits, review, releases and the rules for
adding or updating dependencies.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) before working on development. Use the
[issue templates](.github/ISSUE_TEMPLATE) to report bugs or request features.

## Privacy

The app has no account and no telemetry. See [PRIVACY.md](PRIVACY.md) for what it stores, where,
and when it goes online.

## Security

See [SECURITY.md](SECURITY.md) for how to report vulnerabilities.

## Copyright & License

Copyright © 2026 Lambdaz.

This software project is licensed under the GNU General Public License v3.0 or later. See [LICENSE](LICENSE).
