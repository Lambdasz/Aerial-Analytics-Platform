# Aerial Analytics Platform Documentation

Documentation for the **Aerial Analytics Platform** (Tauri 2 + React 19 desktop application for
aerial image analysis).

## Start here

| Section                                   | Description                                                                              | Target Path                                                                                                       |
| :---------------------------------------- | :--------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------- |
| **Overview & Download**                   | What the app does, screenshots, modules, download and data locations                     | [`README.md`](../README.md)                                                                                       |
| **Development Guide**                     | Tech stack, setup, scripts, tests, CI and the annotated project structure                | [`development.md`](development.md)                                                                                |
| **Contributing Guidelines**               | Development workflow, branching, commit convention, tests and gates                      | [`CONTRIBUTING.md`](../CONTRIBUTING.md)                                                                           |
| **Agent Instructions**                    | Rules and boundaries for AI coding assistants                                            | [`AGENTS.md`](../AGENTS.md)                                                                                       |
| **Security Policy**                       | Reporting vulnerabilities and isolation model                                            | [`SECURITY.md`](../SECURITY.md)                                                                                   |
| **Code of Conduct**                       | Community expectations and enforcement                                                   | [`CODE_OF_CONDUCT.md`](../CODE_OF_CONDUCT.md)                                                                     |
| **Changelog**                             | Release history up to 1.0.0; later releases are on GitHub Releases                       | [`CHANGELOG.md`](../CHANGELOG.md)                                                                                 |
| **User Guide**                            | Printable manual: every page and plugin, with screenshots (PDF)                          | [`user-guide/`](user-guide/Aerial-Analytics-Platform-User-Guide.pdf)                                              |
| **Technical Reference**                   | Architecture, data model, use cases, data flow, plugin swimlane and eleven modules (PDF) | [`technical/README.md`](technical/README.md) / [PDF](technical/Aerial-Analytics-Platform-Technical-Reference.pdf) |
| **Module 03 — Aerial Image Map Explorer** | Full architectural and implementation documentation (Bilingual: EN / ID)                 | [`modules/module_3/README.md`](modules/module_3/README.md)                                                        |
| **Spatial Results Specification**         | Data contract, schema, and storage mechanics (Bilingual: EN / ID)                        | [EN](modules/module_3/en/backend/spatial_result.md) / [ID](modules/module_3/id/backend/spatial_result.md)         |
| **Plugin system design**                  | Discovery, lifecycle, execution supervisor, frontend and configuration (six documents)   | [`src-tauri/src/plugin_manager/DOCS/`](../src-tauri/src/plugin_manager/DOCS/README.md)                            |
| **Module docs**                           | Requirements and engineering rules for Module 3 and Module 9                             | [`src/modules/`](../src/modules)                                                                                  |

## Module Index

The platform has eleven modules. Module 03 owns the spatial view and the persistence behind it;
Module 09 is its **Plots** tab, and Modules 4–8 are plugins.

- [Module 03 — Aerial Image Map Explorer](modules/module_3/README.md)
  - Interactive Leaflet explorer
  - Area of Interest (AOI) polygon management
  - Spatial detection and classification result inspection
  - Orthomosaic GeoTIFF and raster tiling
  - Disk-backed single-instance storage subsystem (`map_storage/`)

## Markdown inventory

The Markdown files in the repository, grouped by area (PDFs are listed above).

| Area               | Files                                                                                                                                                                                                                                              | Purpose                                                          |
| :----------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- |
| Root and community | `README.md`, `CONTRIBUTING.md`, `AGENTS.md`, `CLAUDE.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `CHANGELOG.md`, `LICENSE`, `.github/pull_request_template.md`                                                                                       | Project overview, contribution rules, policy and release history |
| Documentation      | `docs/README.md`, `docs/development.md`, `docs/README_m1.md`, `docs/technical/README.md`, `docs/user-guide/source/README.md`, `docs/dev/ai-collab.md`, `docs/huggingface-org-card.md`                                                              | This index, Module 1 notes, PDF rebuild notes and model card     |
| Module 03 (docs)   | `docs/modules/module_3/README.md` plus the same ten documents under `en/` and `id/`: `project-structure.md`, `backend/{README,mapping,pipeline,spatial_result,decisions-and-limitations}.md`, `frontend/{README,mapping,pipeline,module-03}.md`    | Bilingual architecture and implementation handbook               |
| Module pages       | `src/modules/module-09/REQUIREMENTS.md`                                                                                                                                                                                                            | Module 9 requirements                                            |
| Plugins            | `plugins/{rgb-landcover-classification,rgb-vegetation-detection,template,tree_detection,vegetation_condition_analysis,vegetation_coverage_analytics}/README.md`, `plugins/tree_detection/CONTRACT.md`, `plugins/tree_detection/training/README.md` | Runtime, contract, build and training notes for each plugin      |
| Plugin system      | `src-tauri/src/plugin_manager/DOCS/README.md` and `01_DOMAIN_1_DISCOVERY_REGISTRY.md` … `05_SYSTEM_INTEGRATION_AND_CONFIG.md`                                                                                                                      | Deep design documentation for the plugin manager                 |
| Packaging          | `packaging/flatpark/README.md`, `packaging/flathub/README.md`                                                                                                                                                                                      | Notes for the FlatPark and Flathub Flatpak packaging             |

## Language Policy

All architecture documents within `docs/modules/module_3/` are strictly maintained with identical
structure and parity across two languages:

- **English**: [`docs/modules/module_3/en/`](modules/module_3/en/project-structure.md)
- **Bahasa Indonesia**: [`docs/modules/module_3/id/`](modules/module_3/id/project-structure.md)
