# Aerial Analytics Platform Documentation

Documentation for the **Aerial Analytics Platform** (Tauri 2 + React 19 desktop application for
aerial image analysis).

## Start here

| Section                                   | Description                                                                              | Target Path                                                                                                       |
| :---------------------------------------- | :--------------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------------------- |
| **System Overview & Getting Started**     | Architecture, setup, data locations and project structure                                | [`README.md`](../README.md)                                                                                       |
| **Contributing Guidelines**               | Development workflow, branching, commit convention, tests and gates                      | [`CONTRIBUTING.md`](../CONTRIBUTING.md)                                                                           |
| **Agent Instructions**                    | Rules and boundaries for AI coding assistants                                            | [`AGENTS.md`](../AGENTS.md)                                                                                       |
| **Security Policy**                       | Reporting vulnerabilities and isolation model                                            | [`SECURITY.md`](../SECURITY.md)                                                                                   |
| **Code of Conduct**                       | Community expectations and enforcement                                                   | [`CODE_OF_CONDUCT.md`](../CODE_OF_CONDUCT.md)                                                                     |
| **Changelog**                             | Release history from the first skeleton to 1.0.0                                         | [`CHANGELOG.md`](../CHANGELOG.md)                                                                                 |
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

Every Markdown file in the repository (61 files; PDFs are listed above).

| Area               | Files                                                                                                                                                                                                                                                                                                                            | Purpose                                                          |
| :----------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- |
| Root and community | `README.md`, `CONTRIBUTING.md`, `AGENTS.md`, `CLAUDE.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, `CHANGELOG.md`, `LICENSE.md`, `.github/pull_request_template.md`                                                                                                                                                                  | Project overview, contribution rules, policy and release history |
| Documentation      | `docs/README.md`, `docs/README_m1.md`, `docs/technical/README.md`, `docs/user-guide/source/README.md`, `docs/dev/ai-collab.md`, `docs/huggingface-org-card.md`                                                                                                                                                                   | This index, Module 1 notes, PDF rebuild notes and model card     |
| Module 03 (docs)   | `docs/modules/module_3/README.md` plus the same ten documents under `en/` and `id/`: `project-structure.md`, `backend/{README,mapping,pipeline,spatial_result,decisions-and-limitations}.md`, `frontend/{README,mapping,pipeline,module-03}.md`                                                                                  | Bilingual architecture and implementation handbook               |
| Module pages       | `src/modules/module-03/README.md`, `src/modules/module-03/REQUIREMENTS.md`, `src/modules/module-03/RULES_MAP_FR.md`, `src/modules/module-03/docs/{AUDIT_PERUBAHAN_DAN_ANALISIS_DAMPAK,LAPORAN_REVISI_MODUL_03,PEMETAAN_FUNGSI_BAWAAN_RUST,README_UMUM,README_modul3,REKAP_REFACTOR}.md`, `src/modules/module-09/REQUIREMENTS.md` | Frontend rules, requirements and revision reports                |
| Plugins            | `plugins/{rgb-landcover-classification,rgb-vegetation-detection,template,tree_detection,vegetation_condition_analysis,vegetation_coverage_analytics}/README.md`, `plugins/tree_detection/CONTRACT.md`, `plugins/tree_detection/training/README.md`                                                                               | Runtime, contract, build and training notes for each plugin      |
| Plugin system      | `src-tauri/src/plugin_manager/DOCS/README.md` and `01_DOMAIN_1_DISCOVERY_REGISTRY.md` … `05_SYSTEM_INTEGRATION_AND_CONFIG.md`                                                                                                                                                                                                    | Deep design documentation for the plugin manager                 |
| Packaging          | `packaging/flatpark/README.md`                                                                                                                                                                                                                                                                                                   | Notes for the Flatpak packaging helper (a separate fork)         |

## Language Policy

All architecture documents within `docs/modules/module_3/` are strictly maintained with identical
structure and parity across two languages:

- **English**: [`docs/modules/module_3/en/`](modules/module_3/en/project-structure.md)
- **Bahasa Indonesia**: [`docs/modules/module_3/id/`](modules/module_3/id/project-structure.md)
