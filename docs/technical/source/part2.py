"""Part II: frontend architecture (chapter 6) and Modules 1-6 (chapters 7-12)."""

import manual_kit as mk

H2, H3, P, ui = mk.H2, mk.H3, mk.P, mk.ui
code = mk.code
_raw = getattr(mk, "code_inline")


def cin(t):
    """Inline code with ReportLab-unsafe characters escaped."""
    return _raw(t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;"))


def chapter_frontend():
    story = mk.chapter(
        "6", "Frontend Architecture",
        "One shell, one registry, one dictionary and one heavy module: how the interface is put "
        "together and where its boundaries are.",
        "Interface")

    story += [H2("The shell and the module registry")]
    story += [P(
        "The application has no router. " + cin("src/App.tsx") + " mounts " +
        cin("src/shell/AppShell.tsx") + ", which reads a single module registry and renders the "
        "selected page inside a persistent chrome: a sidebar on the left, a top bar with the project "
        "switcher and the language switcher, and a task panel that opens over the content when a "
        "background job is running.")]
    story += [P(
        "The registry is " + cin("src/shell/modules.ts") + ", an immutable array of entries, each with "
        "an id, a module number, a URL slug, an i18n label key, an icon and a page component. The "
        "sidebar, the default page, the hash routing (" + cin("#/map-explorer") + ") and the lookup "
        "for an unknown hash all derive from that one array, so adding a page is a single edit.")]
    story += [mk.table([
        ["Slug", "Page component", "Brief module"],
        [cin("image-project-manager"), cin("Module01Page"), "Module 1"],
        [cin("plugin-system"), cin("Module02Page"), "Module 2"],
        [cin("map-explorer"), cin("Module03Page"), "Module 3 (and Module 9 as its Plots tab)"],
        [cin("temporal-change"), cin("Module10Page"), "Module 10"],
        [cin("dashboard-reporting"), cin("Module11Page"), "Module 11"],
        [cin("examples"), cin("shell/example"), "Placeholder page, labelled Module 7 in the registry"],
    ], [26, 28, 46])]
    story += [P(
        "Two registries therefore exist and they differ. Module 9 has no sidebar entry because its "
        "official surface is the <b>Plots</b> tab inside the Map Explorer; Module 7 has a sidebar "
        "entry that is an example page, not a tree-detection screen, because Module 7 is a plugin "
        "whose output is inspected on the map and in the dashboard: chapter 13 covers the plugin, "
        "which never needed a screen of its own.")]

    story += [H2("Module 3: an atomic-design tree")]
    story += [P(
        "The Map Explorer is 146 files and the only part of the interface organised as a design "
        "system. The levels are the usual ones and the rule is one-directional: a higher level may "
        "import a lower one, never the reverse.")]
    story += [mk.table([
        ["Level", "Directory", "Contents"],
        ["Atoms", cin("atoms/"), "Buttons, chips, legend rows, measurement readouts"],
        ["Molecules", cin("molecules/"), "Toolbars, layer rows, popups, small forms"],
        ["Organisms", cin("organisms/"), "Panels: layers, AOIs, annotations, photos, results"],
        ["Templates", cin("templates/"), "Page composition and layout regions"],
        ["Pages", cin("pages/"), "The assembled Map Explorer screen"],
        ["Support", cin("services/") + ", " + cin("store/") + ", " + cin("hooks/") + ", " +
         cin("lib/") + ", " + cin("types/"), "IPC wrappers, Leaflet state, pure geometry helpers"],
    ], [14, 30, 56])]
    story += [P(
        "State is not global. The map keeps its own store, and a module page owns its data and passes "
        "it down. That is why Module 9 can live inside Module 3's sidebar without either becoming a "
        "dependency of the other: the Plots tab is mounted as a panel and speaks to the backend "
        "through its own command wrapper.")]

    story += [H2("Localisation")]
    story += [P(
        "English is the default language and Indonesian is complete; both are first-class. The "
        "mechanism is a typed dictionary rather than an i18n library, which buys compile-time "
        "completeness at the cost of a build step when a key is added.")]
    story += mk.bullets([
        "Messages live in " + cin("src/lib/i18n/locales/en/<ns>.ts") + " as flat " +
        cin("\"ns.area.key\"") + " entries. The namespaces are " + cin("common") + ", " +
        cin("shell") + ", " + cin("tasks") + ", " + cin("plugins") + ", " + cin("m01") + ", " +
        cin("m03") + ", " + cin("m09") + ", " + cin("m10") + ", " + cin("m11") + " and " +
        cin("errors") + ".",
        "Each Indonesian file is typed " + cin("Translation<typeof en>") + ", so a missing key fails " +
        cin("tsc") + " instead of silently falling back. Both languages are added in the same change.",
        "Components call " + cin("const { t } = useI18n()") + "; non-React code (toasts, Leaflet "
        "popups, pure helpers) calls " + cin("translate(key, vars)") + ", and the component that "
        "renders it still subscribes with " + cin("useI18n()") + " so it re-renders on a language "
        "change.",
        "Numbers, dates and times go through " + cin("formatNumber") + ", " + cin("formatDate") +
        ", " + cin("formatDateTime") + " and " + cin("formatTime") + ", with " + cin("intlTag") +
        " resolving to " + cin("en-GB") + " or " + cin("id-ID") + ". A hard-coded locale string is a "
        "defect.",
        "The choice is stored in " + cin("localStorage") + " under " + cin("aap_locale") + ". Backend "
        "errors, the task titles Rust sends and plugin-supplied text from a manifest are not "
        "translated; the interface maps what it can and shows the rest verbatim.",
    ])
    story += [P(
        "Module 11 is the one place where the backend produces prose: its HTML report takes " +
        cin("lang") + " and reads its phrases from " + cin("modules/module_11/report_text.rs") + ". "
        "Both tables must stay complete, and §17.4 explains why that file is the only exception.")]

    story += [H2("Talking to Rust")]
    story += [P(
        "Every module owns a " + cin("*Commands.ts") + " file (" + cin("projectCommands.ts") + ", " +
        cin("sessionCommands.ts") + ", " + cin("plotCommands.ts") + ", " + cin("module10Commands.ts") +
        ", " + cin("module11Commands.ts") + ", and Module 3's service layer). Components never call " +
        cin("invoke") + " directly. The wrapper is where the camelCase argument names, the return "
        "types and the error shape live, so a renamed Rust command breaks one file rather than "
        "twelve components.")]
    story += [P(
        "Long work is never faked. A command that returns immediately with a job id is polled or "
        "observed through an event; a command that scores images returns nothing but starts a "
        "background task the sidebar shows. The interface has exactly one place where progress "
        "appears, and it is fed by the same registry on both sides.")]

    story += [H2("Shared code, and when it becomes shared")]
    story += [P(
        cin("src/components/") + " holds 24 files, " + cin("src/lib/") + " holds 34 and " +
        cin("src/hooks/") + " holds 3. The rule is that a component moves into " +
        cin("components/") + " when a second feature needs it, not before; the same applies to a "
        "helper. " + cin("src/lib/") + " is the only place where pure functions are allowed to "
        "accumulate, and it holds the parsers, formatters and geometry helpers that have unit tests.")]
    return story


def chapter_module1():
    story = mk.chapter(
        "7", "Aerial Image and Project Manager",
        "Projects, flight sessions and the imported images themselves, with the metadata, the "
        "integrity checks and the sharpness score that everything else depends on.",
        "Module 1 · Aerial image and project manager")

    story += [H2("What it does")]
    story += [P(
        "Module 1 is the only module that creates rows other modules read. It organises work as a "
        "project holding flight sessions, each session holding images, and it treats an image as an "
        "asset rather than a file path: on import the file is <i>copied</i> into an application-owned "
        "library, its bytes are hashed, its metadata is read from the copy, and every later operation "
        "refers to the copy. The user's original folder may be moved or deleted without breaking "
        "anything.")]
    story += [mk.code([
        "Project",
        "├── Session 1  (name, status, optional capture range)",
        "│   ├── Image 1  (JPEG)  ← paired DNG, same stem",
        "│   ├── Image 2  (DNG, analysis_ready = 0 unless a JPEG sibling exists)",
        "│   └── Image n",
        "└── Session 2",
    ])]

    story += [H2("Where the code lives")]
    story += mk.bullets([
        cin("modules/module_01/metadata_extractor.rs") + " — EXIF and XMP DJI extraction: camera, "
        "GPS, acquisition time, dimensions, format sniffing, completeness checks and the pre-flight "
        "projection a plugin receives.",
        cin("modules/module_01/jpeg_integrity.rs") + " — a marker walk plus a block count for every "
        "scan; progressive files must have delivered every coefficient at full precision. Import "
        "runs it on the bytes it already read for hashing and rejects a failure as " +
        cin("DamagedImage") + ".",
        cin("modules/module_01/dng_preview.rs") + " — reads the JPEG a DNG already stores, so a DNG "
        "can be displayed without a raw decoder.",
        cin("modules/module_01/image_importer.rs") + " — the pure import plan: per-file "
        "classification, name-conflict policy, project-scope duplicate detection, incomplete "
        "metadata flags, retroactive JPEG/DNG sibling matching.",
        cin("modules/module_01/import_io.rs") + " — the shell: copy into the library, read metadata, "
        "write rows, link pairs, warm thumbnails, and remove copies when a session is deleted.",
        cin("modules/module_01/blur_detection.rs") + ", " + cin("blur_queue.rs") + ", " +
        cin("blur_task.rs") + " — Laplacian-variance scoring, the pending queue and its worker pool.",
        cin("modules/module_01/flight_session.rs") + ", " + cin("orm/") + " — transactions, schema, "
        "crash-safe image migration, Diesel queries.",
        cin("commands/session.rs") + ", " + cin("commands/import.rs") + ", " +
        cin("commands/image_preview.rs") + ", " + cin("commands/project.rs") + ", " +
        cin("commands/background_tasks.rs") + " — IPC.",
    ])

    story += [H2("Import, step by step")]
    story += mk.steps([
        "The file dialog returns paths; folder imports recurse up to six levels, skipping hidden "
        "folders and symlinked directories while accepting symlinked files.",
        "Each file is classified by its bytes, not its extension. JPEGs are integrity-checked; DNGs "
        "are read for metadata and preview; anything else is reported as unsupported.",
        "A candidate is checked against the session for name conflicts and against the project for a "
        "duplicate content hash. The policy is a report (skip, with the owning session named) or an "
        "automatic suffix.",
        "Accepted files are copied to " +
        cin("<library>/projects/<project>/sessions/<session>/images/<name>") + ", and the row stores "
        "the copy's absolute path plus the source path for provenance.",
        "A JPEG and a DNG with the same stem become siblings through " + cin("raw_sibling_id") + ". "
        "Pairing is not limited to one import call: a candidate with no partner in the batch is "
        "matched against unpaired images already in the session, so two separate later imports still "
        "link.",
        "Every new JPEG is queued in " + cin("blur_queue") + ". Import does not score anything.",
        "A detached thread warms one thumbnail per copy, so the session list is a cache read the "
        "first time it is opened.",
    ])
    story += [P(
        "The import report is the interface's contract with the user. It names files that were "
        "skipped, folders that were skipped, damaged metadata, duplicates and their owner, and images "
        "that are stored but not <i>analysis ready</i>. A DNG without a same-stem JPEG is the last "
        "case: Module 1 does not decode raw pixels, so the row exists, the preview works, and no "
        "plugin may analyse it.")]

    story += [H2("Sharpness: why it is a queue")]
    story += [P(
        "Blur detection is Laplacian variance over a grayscale buffer, computed on a copy downscaled "
        "to a 1280 px long edge when the source is larger. It is never upscaled, because "
        "interpolation would smooth away the edges the operator measures and report a small image as "
        "falsely blurry; a source already below the cap is left unscored instead.")]
    story += [P(
        "Only JPEGs are scored: no raw decoder exists in the core. A DNG inherits its sibling's score, "
        "and a standalone DNG is counted as a deliberate skip that the task panel reports rather than "
        "silently dropping. The " + cin("blur_queue") + " side table exists because " +
        cin("blur_score IS NULL") + " is ambiguous: it also means <i>too small</i>, "
        "<i>undecodable</i> or <i>imported before scoring existed</i>. A queue makes "
        "<i>pending</i> a distinct state, so a restart resumes exactly the unfinished work and a "
        "cancelled task leaves its remaining ids behind.")]
    story += [P(
        "The flag itself is session-relative. When a scoring run ends, " +
        cin("reclassify_session_blur") + " recomputes " + cin("is_blurry") + " for every scored image "
        "in the session from that session's mean and standard deviation, falling back to an absolute "
        "floor only while the session has too few scored images for a baseline. The consequence is "
        "that the flag does not depend on import order or on where a batch boundary fell, which a "
        "per-image threshold at insert time would have made it.")]

    story += [H2("Commands")]
    story += [mk.table([
        ["Group", "Commands"],
        ["Import", cin("import_images") + ", " + cin("get_analysis_input") + ", " +
         cin("get_duplicate_matches")],
        ["Preview", cin("preview_image") + ", " + cin("thumbnail_image") + ", " +
         cin("thumbnail_source_image")],
        ["Projects", cin("create_project") + ", " + cin("list_projects") + ", " +
         cin("get_project") + ", " + cin("update_project") + ", " + cin("delete_project") + ", " +
         cin("count_images_by_project") + ", " + cin("get_project_image_stats")],
        ["Sessions", cin("create_session") + ", " + cin("get_session") + ", " +
         cin("get_sessions_by_project") + ", " + cin("update_session_name") + ", " +
         cin("update_session_status") + ", " + cin("delete_session") + ", " +
         cin("recalculate_session_date_range")],
        ["Images", cin("get_images_by_session") + ", " + cin("get_image_metadata") + ", " +
         cin("assign_image_to_session") + ", " + cin("delete_image") + ", " +
         cin("move_image_to_session") + ", " + cin("copy_image_to_session")],
        ["Sharpness", cin("list_background_tasks") + ", " + cin("cancel_background_task") + ", " +
         cin("retry_blur_task") + ", " + cin("clear_finished_background_tasks")],
    ], [12, 88])]

    story += [H2("Status and limits")]
    story += mk.bullets([
        "Capture date ranges are derived from dated images and are absent when no image in the "
        "session has a known capture time.",
        "Deletion is trashed, not removed: " + cin("delete_image") + " requires a confirmation flag "
        "and moves the library copy into the trash batch.",
        "No raw decoding: DNG metadata and the embedded preview are supported, pixel access is not. "
        "This is a scope decision, not a bug, and it is the reason " +
        cin("analysis_ready") + " exists.",
        "Duplicate detection works within a project. Two projects may legitimately hold the same "
        "photograph.",
        "Blur scoring is a heuristic for relative sharpness inside one session; it is not a measure "
        "of absolutes across flights, and the interface should not present it as a grade.",
    ])
    story += [H2("Verification")]
    story += [P(
        "The import planner, the pairing rules, the integrity checker and the schema migration are "
        "covered by unit tests; the command surface is exercised by " +
        cin("commands/e2e_tests.rs") + ", which drives the " + cin("*_impl") + " functions against a "
        "temporary directory and a real SQLite file, with no Tauri runtime. The drift test " +
        cin("plugin_copies_match_this_check") + " fails CI if the JPEG checker in the plugins diverges "
        "from the core copy.")]
    return story


def chapter_module2():
    story = mk.chapter(
        "8", "Plugin System and Extension Manager",
        "The supervisor as a module in its own right: what it stores, what it refuses, and what a "
        "user sees when an analysis is installed, configured and run.",
        "Module 2 · Plugin system and extension manager")

    story += [H2("Four domains, one boundary")]
    story += [P(
        "Chapter 5 described the contract a plugin implements. This chapter describes the code that "
        "enforces it, which " + cin("plugin_manager/") + " splits into four domains with a written "
        "design document each under " + cin("plugin_manager/DOCS/") + ".")]
    story += [mk.table([
        ["Domain", "Modules", "Responsibility"],
        ["Discovery and registry", cin("registry/"), "Read manifests, validate against the schema, "
         "index by id and capability, answer compatibility queries, run health checks"],
        ["Lifecycle and state", cin("lifecycle/"), "Zip installation with Zip-Slip protection, "
         "removal, enable/disable, " + cin("plugin_state.yaml") + " persistence and the pure planners "
         "behind them"],
        ["Execution supervisor", cin("executor/"), "Request validation, payload assembly, async "
         "subprocess, timeout, progress throttling, cancellation, result parsing"],
        ["Result handling", cin("result_store.rs") + ", " + cin("result_handler.rs"),
         "Parse " + cin("result.yaml") + ", keep run history, persist latest metrics per image"],
        ["Interface", cin("src/component_plugin_manager/"), "Plugin list, detail view with the "
         "rendered manifest, configuration form, manifest formatting"],
    ], [22, 26, 52])]
    story += [P(
        "The supervisor is also the boundary that makes the core trustworthy. A plugin directory "
        "contains a manifest the core has validated, an entrypoint the core starts in its own "
        "process, and nothing else the core trusts. A plugin cannot open the database, cannot call a "
        "Tauri command, and cannot see another plugin's payload.")]

    story += [H2("What a user does")]
    story += mk.steps([
        "Open the plugin manager. The list shows every discovered plugin with its name, version, "
        "category, description and status; demo plugins appear disabled on first run.",
        "Read the detail view. The manifest is rendered as a structured contract: inputs, outputs, "
        "parameters and the runtime it needs.",
        "Install a plugin from a " + cin(".zip") + " if it is not in the directory. Extraction is "
        "confined to the target folder and the manifest is validated before registration.",
        "Health-check it. The result is a status and, when unhealthy, the reason — missing weights, a "
        "missing ONNX feature, a missing Python package.",
        "Configure it. Parameters declared in the manifest become a form; saved overrides live in " +
        cin("plugin_state.yaml") + " and take precedence over the manifest defaults.",
        "Enable it. Disabled plugins are hidden from the map and plot analysis menus but are not "
        "uninstalled.",
        "Run it on an image, a session or an area of interest. Progress arrives as phase updates; the "
        "job can be aborted from the same panel.",
        "Publish the result to make it part of the project's stored data.",
    ])

    story += [H2("Failure modes and what isolation buys")]
    story += [mk.table([
        ["Failure", "Detected by", "Effect"],
        ["Manifest invalid or missing", "Registry validation", "Plugin not registered; the directory "
         "is skipped with a reason"],
        ["Entrypoint missing", "Health check", "Unhealthy; run is refused before a process starts"],
        ["Bad parameter type or range", "Request validation", cin("INVALID_PARAMETERS") + " before "
         "execution"],
        ["Undeclared MIME type", "Request validation", cin("UNSUPPORTED_MIME_TYPE")],
        ["Plugin exits non-zero", "Supervisor", "Job fails with the plugin's stderr tail; the window "
         "is unaffected"],
        ["Plugin hangs", "Timeout", "Process tree killed, job marked aborted"],
        ["User cancels", cin("abort_plugin_job"), "Process tree killed, run folder removed"],
        ["Result YAML unreadable", "Result handler", "Structured error; no partial row is written"],
    ], [26, 24, 50])]

    story += [H2("Demo plugins and defaults")]
    story += [P(
        "A manifest tagged " + cin("demo") + " is registered disabled. Two plugins carry that tag: " +
        cin("mock_rust") + " (id " + cin("tree-canopy-density") + "), which returns fixed sample "
        "metrics against any input, and " + cin("template") + ", the canonical starter. The rule "
        "exists so a fresh checkout never shows fabricated analysis as if it were real, while still "
        "exercising the whole pipeline in a demo. A saved state entry still wins: a user who "
        "deliberately enables a demo plugin gets it back enabled on the next start.")]

    story += [H2("Status and limits")]
    story += mk.bullets([
        "Implemented end to end: discovery, safe install, lifecycle persistence, health checks, "
        "validation, isolated execution, progress, cancellation and result storage.",
        "Installation is a local archive, not a registry download. There is no signature check and no "
        "version resolution: the archive is trusted as delivered by the user, which is acceptable for "
        "a course deliverable and is the first thing to harden before a public plugin ecosystem.",
        "WASM is a declared runtime type in the schema and the manifest model, but no shipped plugin "
        "uses it; the executor's tested path is the subprocess.",
        "Health checks are only as honest as the plugin's implementation; the platform cannot verify "
        "the claim, only the process exit code and the reported status.",
    ])
    return story


def chapter_module3():
    story = mk.chapter(
        "9", "Aerial Image Map Explorer",
        "The geospatial workspace: imagery on a map, areas of interest, annotations, layers, "
        "measurement and the orthomosaic ingest that makes single-image plugins usable on a whole "
        "flight.",
        "Module 3 · Aerial image map explorer")

    story += [H2("What it does")]
    story += [P(
        "Module 3 is the largest subsystem in the project: 146 frontend files and 39 registered "
        "commands behind a Leaflet map. It answers four questions at once — where was this photograph "
        "taken, what areas has the analyst drawn, what layers are visible, and what did analysis find "
        "there — and it keeps the answers in SQLite through Diesel rather than in files.")]
    story += [P(
        "It is also the host of the analysis loop. An area of interest drawn on the map can be clipped "
        "from an orthomosaic (" + cin("prepare_aoi_ortho_clip") + ") and handed to any compatible "
        "plugin, which is how a plugin that understands one image becomes a tool for a whole flight.")]

    story += [H2("Backend structure")]
    story += mk.bullets([
        cin("modules/module_03/orm_schema.rs") + " — Diesel table definitions for " + cin("aoi") +
        ", " + cin("annotation") + ", " + cin("layer") + ", " + cin("photo") + ", " +
        cin("sp_result") + " and " + cin("sp_result_feature") + ".",
        cin("modules/module_03/db_io.rs") + " — the process-wide Diesel connection: WAL mode, foreign "
        "keys enabled, reached through " + cin("with_db_connection") + " and " +
        cin("with_global_db_connection") + ".",
        cin("modules/module_03/ortho_source/") + " — GeoTIFF inspection, import jobs, tiling, the "
        "single-instance lock and the storage reconciliation that runs only on the primary instance.",
        cin("modules/module_03/spatial_result/") + " — the spatial result contract: features, "
        "measurements, manual edits and dependent counting before deletion.",
        cin("modules/module_03/annotation/") + ", " + cin("layer/") + ", " + cin("geometry/") + " — "
        "the remaining feature modules, each with its own " + cin("*_ipc_cmd.rs") + ".",
        cin("storage_utils::get_storage_root()") + " — resolves " + cin("AAP_STORAGE_DIR") + ", then "
        "the root set at startup, then an OS temporary fallback.",
    ])
    story += [P(
        "The Diesel connection is a second connection to the same database file described in section "
        "4.3, and the reason for it is scale: Module 3's reads and writes are typed and frequent, and "
        "its tables gain fields more often than the rest of the schema. The cost is that Module 3 "
        "code must never use the shared rusqlite connection, and must never assume the two see the "
        "same open transaction. WAL mode makes the practical difference small.")]

    story += [H2("Raster and file handling")]
    story += [P(
        "An orthomosaic is a GeoTIFF; the map cannot render one directly. Import reads the header "
        "(" + cin("inspect_geotiff_header") + "), starts a background job " +
        "(" + cin("start_import_ortho_job") + "), derives tiles and records the source so the map can "
        "request only what it displays. Import jobs are cancellable, their status is pollable, and "
        "the storage layer is reconciled at startup: a tile set whose source row is gone is removed, "
        "a source whose tiles are incomplete is re-imported, and a second application instance is "
        "never allowed to run that reconciliation.")]
    story += [P(
        "Photographs are a separate concept from analysis images. " + cin("photo") + " rows hold "
        "geotagged pictures placed as markers; they are not imported into the Module 1 library and no "
        "plugin analyses them. Keeping the two apart prevents a site photograph from appearing in a "
        "session's image count.")]

    story += [H2("Frontend structure")]
    story += [P(
        "Section 6.2 gave the atomic-design levels. Three consequences of the design are worth "
        "stating for a developer touching this module. First, Leaflet is initialised once in " +
        cin("leaflet-setup.ts") + " so plugins and marker clustering are registered before any map "
        "mounts. Second, drawing tools (Leaflet-Geoman) are owned by one organism and report geometry "
        "upwards; the store decides whether the geometry becomes an area of interest, an annotation "
        "or a plot. Third, every Leaflet popup is HTML built outside React, so its text goes through "
        "the non-React translation path described in section 6.3.")]

    story += [H2("Commands")]
    story += [mk.table([
        ["Group", "Commands"],
        ["Measurement", cin("measure_distance") + ", " + cin("measure_area") + ", " +
         cin("measure_perimeter")],
        ["Areas of interest", cin("create_aoi_cmd") + ", " + cin("save_aoi") + ", " +
         cin("save_new_aoi_cmd") + ", " + cin("get_saved_aois") + ", " +
         cin("delete_saved_aoi")],
        ["Annotations", cin("create_annotation_cmd") + ", " + cin("get_saved_annotations") + ", " +
         cin("get_annotation_by_id") + ", " + cin("update_annotation_cmd") + ", " +
         cin("delete_annotation_cmd")],
        ["Layers", cin("get_saved_layers")],
        ["Spatial results", cin("save_spatial_result") + ", " + cin("get_saved_spatial_results") +
         ", " + cin("get_saved_spatial_results_summary") + ", " +
         cin("update_saved_spatial_result") + ", " + cin("delete_saved_spatial_result") + ", " +
         cin("count_spatial_result_dependents") + ", " + cin("check_spatial_result_manual_edits")],
        ["Orthomosaics", cin("list_ortho_images") + ", " + cin("get_ortho_image") + ", " +
         cin("import_ortho_image") + ", " + cin("start_import_ortho_job") + ", " +
         cin("get_import_job_status") + ", " + cin("cancel_import_job") + ", " +
         cin("delete_ortho_image") + ", " + cin("get_ortho_cascade_summary") + ", " +
         cin("inspect_geotiff_header") + ", " + cin("get_instance_status")],
        ["Photos", cin("get_photos") + ", " + cin("import_photo")],
        ["Storage and analysis", cin("get_storage_root_path") + ", " +
         cin("prepare_aoi_ortho_clip")],
    ], [20, 80])]
    story += [P(
        "These 39 commands are the legacy exception in section 3.2: they are registered from " +
        cin("modules/module_03/*/*_ipc_cmd.rs") + " rather than from " + cin("commands/") + ". A new "
        "Map Explorer command should still be written where its siblings are, so the module stays "
        "coherent, but a new <i>cross-module</i> command belongs in " + cin("commands/") + ".")]

    story += [H2("Status and limits")]
    story += mk.bullets([
        "Fully implemented and persisted: AOI, annotations, geometry and measurement, layers, "
        "orthomosaic ingest, photos and spatial results.",
        "The asset protocol scope is " + cin("$APPDATA/map_storage/**") + ", so a webview can only "
        "load rasters the application placed there. Files outside it need a different route.",
        "The Vite middleware that serves a repository-local " + cin("map_storage") + " exists for " +
        cin("npm run dev") + " without Tauri; it is not the production path.",
        "Orthomosaic import is heavy and therefore asynchronous: a cancelled job leaves no partial "
        "layer visible, and the reconciliation at startup is what repairs an interrupted run.",
        "Measurement is geodesic over WGS 84; it does not correct for terrain elevation.",
    ])
    story += [H2("Documentation")]
    story += [P(
        "This is the one module with its own documentation tree: " + cin("docs/modules/module_3/en/") +
        " and its Indonesian mirror, covering project structure, backend pipeline, frontend pipeline, "
        "the IPC mapping and the spatial result specification. Both languages are maintained at "
        "parity, which is a rule stated in " + cin("docs/README.md") + ". A change to the module's "
        "contract belongs there as well as in the rustdoc entry in " + cin("lib.rs") + ".")]
    return story


def chapter_module4():
    story = mk.chapter(
        "10", "RGB Vegetation Detection",
        "The first analysis plugin and the one the rest of the vegetation work builds on: three "
        "indices, one threshold, a mask and the statistics that make it citable.",
        "Module 4 · RGB vegetation detection")

    story += [H2("What it does")]
    story += [P(
        "The plugin separates vegetation from everything else using colour alone. It computes an RGB "
        "vegetation index per pixel, thresholds it, and produces three outputs: a binary mask, a "
        "tinted overlay for the map, and statistics — coverage share, vegetated pixel count and the "
        "mean colour of the vegetated pixels. Footprints fall back to an assumed 60° horizontal field "
        "of view when the image carries no focal length, so an artefact can still be georeferenced "
        "approximately and drawn in the map rather than appearing as a floating rectangle.")]
    story += [H2("The three indices")]
    story += [mk.table([
        ["Method", "Formula", "Behaviour"],
        ["ExG (excess green)", "2g – r – b, normalised channels",
         "Default. Strong on healthy turf and canopy; sensitive to exposure in deep shade"],
        ["ExR (excess red)", "1.4r – g",
         "Separates senescent and built surfaces from green cover; used as a cross-check"],
        ["VARI (visible atmospherical resistant index)", "(g – r) / (g + r – b)",
         "Normalises against brightness, so it holds up better on hazy or unevenly lit frames"],
    ], [22, 34, 44])]
    story += [P(
        "The method is a parameter, not a build variant, so one binary serves all three and a "
        "comparison between methods is a comparison between two stored runs of the same plugin.")]

    story += [H2("Parameters")]
    story += [mk.table([
        ["Parameter", "Type", "Meaning"],
        [cin("method"), "select: " + cin("exg") + ", " + cin("exr") + ", " + cin("vari"),
         "Which index to threshold"],
        [cin("threshold_value"), "number, optional",
         "Cut point for the index. Empty (or " + cin("auto") + ") uses the method's default; the "
         "defaults are what make a first run possible without tuning"],
    ], [24, 30, 46])]
    story += [P(
        "The parameter set is deliberately the smallest of the five analysis plugins. Everything "
        "downstream — coverage, condition, temporal comparison — consumes this plugin's mask or its "
        "coverage figure, so changing the threshold changes all of them, and a run records the "
        "parameters that produced it.")]

    story += [H2("Contract and artefacts")]
    story += mk.bullets([
        "Crate: " + cin("plugins/rgb-vegetation-detection/") + ", a Rust binary plugin with " +
        cin("bin/main") + " as its entrypoint.",
        "Artefacts: the binary mask (PNG), the tinted overlay (PNG) and, when bounds are known, a "
        "GeoJSON footprint.",
        "Metrics: coverage share, vegetated pixel count, mean R/G/B of vegetated pixels, method and "
        "threshold actually used.",
        "Validation: the request is checked against the embedded manifest, and the JPEG integrity "
        "check described in section 5.4 runs before any pixel is read.",
        "Health: reports healthy when the binary and its manifest are intact; there is no external "
        "model to miss.",
    ])
    story += [H2("Status and limits")]
    story += mk.bullets([
        "Implemented, unit-tested, and used as the reference plugin for the contract — Modules 5, 6, "
        "9 and 10 all read its masks.",
        "A single global threshold cannot be right for a frame that mixes deep shadow and open sun; "
        "that is a property of RGB thresholds, not of this implementation, and it is the reason "
        "Module 6 reports condition classes rather than a single coverage number.",
        "The 60° fallback is an assumption. A run whose footprint was derived that way should be read "
        "as approximate in area terms.",
    ])
    return story


def chapter_module5():
    story = mk.chapter(
        "11", "Vegetation Coverage Analytics",
        "From a mask to numbers a report can use: coverage share, area in square metres, a three-tier "
        "classification, a zonation grid and a per-plot ranking.",
        "Module 5 · Vegetation coverage analytics")

    story += [H2("What it does")]
    story += [P(
        "The brief asks for coverage estimation, area calculation, classification, zonation, plot "
        "analysis and multi-plot comparison. The plugin answers all six from one input — a vegetation "
        "mask — and adds the thing a percentage alone cannot give: where the coverage sits. Its "
        "zonation layer subdivides the frame into an N×N grid, measures each cell, and returns a "
        "GeoJSON layer the Map Explorer can display with WGS 84 bounds.")]
    story += [H2("Input modes")]
    story += [P(
        "The mask may be produced by the plugin itself or supplied by an earlier run. " +
        cin("mask_source") + " decides: " + cin("auto") + " computes the mask with an RGB index "
        "(ExG, ExR or VARI, default ExG), " + cin("file") + " reads a mask an earlier plugin wrote. "
        "The second mode is what makes a chain possible — detect once, then quantify the same mask "
        "with several grid sizes without paying for detection again.")]

    story += [H2("Parameters")]
    story += [mk.table([
        ["Parameter", "Meaning"],
        [cin("mask_source"), cin("auto") + " (compute) or " + cin("file") + " (reuse a mask)"],
        [cin("mask_path"), "Path of the mask when the source is a file"],
        [cin("method"), "Index used when computing: " + cin("exg") + ", " + cin("exr") + ", " +
         cin("vari")],
        [cin("threshold_value"), "Index cut point; empty means the method's default"],
        [cin("gsd_m"), "Ground sample distance in metres per pixel. Without it, area in square metres "
         "is unavailable and only shares are reported"],
        [cin("grid_size"), "Cells per side of the zonation grid"],
        [cin("low_threshold"), "Upper bound of the low coverage class, in percent"],
        [cin("medium_threshold"), "Upper bound of the medium class; above it is high"],
        [cin("plots"), "Plot definitions to evaluate, so one run can compare several areas"],
    ], [24, 76])]

    story += [H2("Outputs")]
    story += mk.bullets([
        "Coverage share and vegetated area, with the GSD used stated explicitly.",
        "A class per unit (low, medium, high) from the two thresholds, and a class share for the "
        "whole frame.",
        "A zonation GeoJSON layer, one feature per grid cell, carrying its own coverage and class so "
        "the map can colour it.",
        "Per-plot coverage when plots are supplied, with average, highest and lowest ranking across "
        "them.",
    ])
    story += [H2("Why GSD matters")]
    story += [P(
        "A percentage is scale-free; an area is not. The plugin therefore refuses to invent a GSD. "
        "When " + cin("gsd_m") + " is absent it still reports shares and zonation, and the area fields "
        "are absent rather than wrong. In plot analysis the value normally arrives from the Module 9 "
        "analysis context or from the image's own geometry, which is the only way a comparison "
        "between two flights at different altitudes stays meaningful.")]
    story += [H2("Status and limits")]
    story += mk.bullets([
        "Implemented with a modular functional layout (" + cin("types") + ", " + cin("indices") +
        ", " + cin("coverage") + ", " + cin("geo") + ", " + cin("zonation") + ", " + cin("plots") +
        ", " + cin("pipeline") + ") and unit tests per module.",
        "Classification thresholds are absolute percentages by default. A user comparing a sparse "
        "orchard with a dense plantation should set them per project rather than accept the "
        "defaults.",
        "The zonation grid is regular in pixel space; on a large frame with strong perspective the "
        "cells are not equal in ground area, which is acceptable for a relative map and not for a "
        "survey.",
    ])
    return story


def chapter_module6():
    story = mk.chapter(
        "12", "RGB Vegetation Condition Analysis",
        "Greenness, colour statistics, three condition classes, and the yellowing and browning masks "
        "that make stress visible without a multispectral sensor.",
        "Module 6 · RGB vegetation condition analysis")

    story += [H2("What it does")]
    story += [P(
        "Coverage says how much vegetation there is. Condition asks how it looks. The plugin computes "
        "VARI greenness over the vegetated pixels, describes their colour in RGB and HSL, sorts them "
        "into three vigour classes, and produces two tinted RGBA masks — one for chlorosis "
        "(yellowing) and one for necrosis (browning) — plus a grid zonation and a ranked per-plot "
        "summary.")]
    story += [P(
        "The honest framing matters here. These classes are <i>visible</i> condition derived from "
        "colour; they are not a chlorophyll measurement, a water-stress index or a diagnosis. The "
        "plugin's own report text and this chapter say so, because a user who reads <i>severe</i> as "
        "an agronomic verdict will act on the wrong information.")]

    story += [H2("How the classes are formed")]
    story += mk.steps([
        "Select the vegetation pixels: from a Module 4 mask (" + cin("module4") + " mode), from a "
        "mask file (" + cin("file") + "), or by the plugin's own ExG threshold (" + cin("auto") +
        ").",
        "Filter by brightness so that near-black shadow and blown highlights do not vote on colour.",
        "Compute VARI greenness per pixel and collect RGB and HSL statistics over the selected set.",
        "Split the set at two greenness thresholds into vigorous, moderate and severe classes.",
        "Mark yellowing pixels by hue window and minimum saturation, and browning pixels by a red-blue "
        "vegetation index and a red-to-green ratio.",
        "Aggregate everything — class shares, mask areas, grid cells, per-plot values — into one "
        "result.",
    ])

    story += [H2("Parameters")]
    story += [mk.table([
        ["Parameter", "Meaning"],
        [cin("mask_source"), cin("auto") + ", " + cin("module4") + " or " + cin("file")],
        [cin("module4_method"), "Index used to re-derive the mask from Module 4's method"],
        [cin("module4_threshold"), "Threshold for that re-derivation"],
        [cin("mask_path"), "Mask file when the source is " + cin("file")],
        [cin("exg_threshold"), "ExG cut point for the " + cin("auto") + " mask"],
        [cin("min_brightness") + ", " + cin("max_brightness"), "Brightness window for included "
         "pixels"],
        [cin("threshold_vigorous"), "Upper greenness cut: above it, vigorous"],
        [cin("threshold_moderate"), "Lower greenness cut: below it, severe"],
        [cin("yellowing_hue_min") + ", " + cin("yellowing_hue_max"), "Hue window for yellowing"],
        [cin("yellowing_sat_min"), "Minimum saturation for a yellowing vote"],
        [cin("browning_min_rbvi"), "Red-blue vegetation index floor for browning"],
        [cin("browning_r_g_ratio"), "Red-to-green ratio floor for browning"],
    ], [28, 72])]
    story += [P(
        "Fourteen parameters is the largest surface of the five analysis plugins, and the reason is "
        "that two visual judgements (greenness and discolouration) each need a colour-space window. "
        "The defaults are calibrated on the public Aukerman Park imagery used for the project's "
        "figures; a different sensor or season needs a new calibration, and that is a documented "
        "task, not a bug report.")]

    story += [H2("Outputs and architecture")]
    story += [P(
        "Outputs are class shares for the whole frame and per grid cell, a condition zonation GeoJSON "
        "layer, two RGBA masks, and a per-plot table with a ranking. The crate is organised as a "
        "non-mutating MVC — " + cin("models") + ", " + cin("utils") + ", " + cin("domain") + ", " +
        cin("views") + ", " + cin("controllers") + " and external " + cin("tests/") + " — with fixed "
        "arity of at most two parameters per function, which is the crate's own statement of the "
        "brief's functional requirement.")]
    story += [H2("Status and limits")]
    story += mk.bullets([
        "Implemented and unit-tested; integrates directly with Module 4 in " + cin("module4") +
        " mode, which is the intended production path.",
        "Yellowing and browning are colour heuristics. A dry road and a senescent lawn share hue; the "
        "brightness window and the ratio floors reduce the confusion but do not remove it, and no "
        "claim of species-level or disease-level diagnosis is made.",
        "The class boundaries are fixed constants per run. Comparing two seasons with the same "
        "constants is correct; comparing two runs with different constants is not, and the stored run "
        "parameters are what make that checkable.",
    ])
    return story
