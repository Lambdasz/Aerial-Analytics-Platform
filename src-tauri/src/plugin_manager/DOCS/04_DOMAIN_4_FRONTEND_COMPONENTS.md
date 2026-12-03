# Domain 4: Dynamic UI & Form Validation (TypeScript / Blueprint.js Frontend)

> **Module 2: Plugin Architecture & Extension Manager**  
> **Parent Guide**: [README.md](README.md)

---

## 1. Domain Purpose & Overview

Domain 4 bridges the Rust backend with the React 19 + Blueprint.js 6 user interface. It provides:

1. The **Plugin Manager** workspace (`PluginManager.tsx`) for browsing, searching/filtering, toggling, healthchecking, installing/removing plugins, picking image targets from Module 1 sessions, and publishing completed runs to Module 3 layers.
2. The **Schema-Driven Dynamic Form & Validation** utilities (`DynamicParamForm.tsx`, `validation.ts`) driven by `plugin.yaml` `parameters` definitions.
3. Dedicated **Modals & Result Views** for inspecting contracts (`PluginContractModal.tsx`), configuring defaults (`PluginConfigModal.tsx`), executing jobs (`PluginExecutionModal.tsx`), and viewing metrics/artifacts/Raw YAML (`PluginResultCard.tsx`).

---

## 2. Module & Component Inventory

All frontend Module 2 source files live under `src/component_plugin_manager/`, `src/types/plugin.ts`, and `src/modules/module-02/Module02Page.tsx`:

| File / Symbol | Scope | Responsibility |
| :--- | :--- | :--- |
| `src/modules/module-02/Module02Page.tsx` | Page Host | Mounts `<PluginManager />` inside the Module 2 route |
| `src/component_plugin_manager/PluginManager.tsx` (`PluginManager`) | Stateful Container | Loads/reloads installed plugins, runs startup healthchecks, filters by search/category/status, orchestrates ZIP install/remove, hosts the Project -> Session -> Image run-target picker, and publishes runs via `publish_plugin_run` |
| `src/component_plugin_manager/PluginExecutionModal.tsx` (`PluginExecutionModal`) | Stateful Modal | Fetches `get_plugin_details`, renders `DynamicParamForm`, validates inputs, submits `start_plugin_job`, listens to `plugin://progress` & `plugin://completed` (with `get_job_status`/`get_job_result` recovery), and supports `abort_plugin_job` & saving defaults |
| `src/component_plugin_manager/PluginContractModal.tsx` (`PluginContractModal`) | Presentation Modal | Displays unified `plugin.yaml` contract metadata, parameters, inputs, outputs, and formatted Raw YAML inspection (`formatRawYaml`) |
| `src/component_plugin_manager/PluginConfigModal.tsx` (`PluginConfigModal`) | Stateful Modal | Loads plugin parameter schema & `custom_parameters`, validates edits with `validateParams`, and persists defaults via `update_plugin_config` |
| `src/component_plugin_manager/PluginResultCard.tsx` (`PluginResultCard`) | Presentation Card | Formats scalar metrics, lists verified output artifacts with bounds, and exposes Raw YAML output inspection (`formatRawYaml`) |
| `src/component_plugin_manager/DynamicParamForm.tsx` (`DynamicParamForm`, `RenderDynamicInput`) | Presentation Components | Maps `number`, `select`, `boolean`, and `string` `ParameterDefinition` entries to Blueprint.js `<NumericInput>`, `<HTMLSelect>`, `<Switch>`, and `<InputGroup>` controls |
| `src/component_plugin_manager/validation.ts` (`validateParams`) | Pure Function | Validates parameter values against `min`, `max`, `options`, and finite-number rules, returning `ValidationResult<Record<string, unknown>>` |
| `src/component_plugin_manager/pluginCommands.ts` | Typed IPC Client | Typed wrappers for all 13 Module 2 Tauri commands plus `CommandError` type guard and `formatErrorMessage` |
| `src/component_plugin_manager/yamlFormat.ts` / `yamlFormat.test.ts` | Utility + Test | Serializes contract/result objects to Raw YAML via `js-yaml` |
| `src/component_plugin_manager/index.ts` | Barrel Exports | Re-exports component/prop interfaces for consumers |

---

## 3. TypeScript Domain Models (`src/types/plugin.ts`)

- **`ParameterType` & `ParameterDefinition`**: `"number" | "boolean" | "select" | "string"` with `name`, `label`, `type`, `default`, optional `description`, `min`, `max`, `step`, and `options`.
- **`PluginSummary`**: `id`, `name`, `version`, `author`, `category`, `description`, `tags`, `runtime_type`, `enabled`, `source`, `health_status`.
- **`PluginDetailsDto`**: `manifest` (`PluginManifest`), `parameters` (supports bare `ParameterDefinition[]` inline lists from `plugin.yaml` as well as legacy `{ parameters }` shapes), `inputs`, `outputs`, `install_path`, `enabled`, `custom_parameters`.
- **`HealthStatusDto` & `TargetDescriptorDto`**: Match Rust DTOs (`status`, `plugin_id`, `version`, `details`, `error`; `granularity`, `mime_type`, `has_gps`, `has_altitude`, `has_aoi`).
- **`StartJobRequestDto`, `JobHandleDto`, `JobProgress`, `JobStatusDto`**: Execution request, immediate job handle, `plugin://progress` event payload, and tagged status union (`Queued`, `Running`, `Completed`, `Failed`, `Aborted`).
- **`StandardJobResult` & `VerifiedArtifact`**: `job_id`, `execution_time_ms`, `status`, `metrics`, `artifacts` (`file_path`, `format`, `bounds`), `error`.
- **`ValidationResult<T>`**: Discriminated union `{ isValid: true; data: T } | { isValid: false; errors: Record<string, string> }`.

---

## 4. IPC & Validation Flow

- **Contract Parameter Normalization**: `plugin.yaml` defines `parameters` directly as an inline sequence; UI modals normalize both `Array.isArray(details.parameters)` and legacy `{ parameters: [...] }` shapes before hydrating defaults with `details.custom_parameters`.
- **IPC Error Formatting**: All command failures from `commands::plugins` deserialize as `CommandError { code, message }`; `isCommandError` and `formatErrorMessage` in `src/component_plugin_manager/pluginCommands.ts` format structured `[CODE] message` notices for callouts and error banners.
- **Cross-Module Consumer**: Module 9 (`src/modules/module-09/AnalysePlotsDialog.tsx`) imports typed helpers from `src/component_plugin_manager/pluginCommands.ts`.
