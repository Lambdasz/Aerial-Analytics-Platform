"""Part I: front matter, foundations (architecture, data, plugin system)."""

import manual_kit as mk
from diagrams import plugin_execution_diagram

_raw = getattr(mk, "code_inline")


def cin(t):
    """Inline code with ReportLab-unsafe characters escaped."""
    return _raw(t.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;"))


H2, H3, P, ui = mk.H2, mk.H3, mk.P, mk.ui


def front_matter():
    return mk.cover_and_front_matter(imprint=[
        "<b>Aerial Analytics Platform — Technical Reference</b><br/>Edition 1.0, December 2026",
        "This edition describes the repository as of commit <i>488912d</i> on the <i>main</i> branch "
        "(<i>chore(legacy): remove legacy json in map_storage</i>), read from the source tree on "
        "6 December 2026. Everything here was taken from code, manifests and schema constants rather "
        "than from earlier prose, so a discrepancy between this document and a running build means "
        "the code has moved on.",
        "The module list, the lecturer's three requirements and the technology constraint quoted in "
        "chapter 1 are reproduced from the project brief. Implementation status, file paths, command "
        "names, table columns and parameter names were read from the working tree.",
        "No screenshots are used: a technical reference documents structure and contracts, and every "
        "claim made here can be checked against a file path or a command name.",
        "Licence: MIT. Copyright © 2026 Lambdaz. Typeset with ReportLab in the project's "
        "guidebook house style; the build script and its sources stay outside the repository so the "
        "tree carries only the document.",
    ])


def chapter_intro():
    story = mk.chapter(
        "1", "The Platform and Its Requirements",
        "What the platform is for, what the brief demands of it, and how this document is arranged.",
        "Before you begin")

    story += [H2("What the platform does")]
    story += [P(
        "The Aerial Analytics Platform is a desktop application that processes and analyses RGB aerial "
        "imagery captured by standard consumer drones. Its subject matter is ordinary red-green-blue "
        "photography: no multispectral sensor, no thermal band, no LiDAR. Every analytical claim the "
        "platform makes is therefore a claim about visible colour, position and geometry, and the "
        "software is built so that each such claim is traceable to an image, a plugin, a parameter set "
        "and a stored result.")]
    story += [P(
        "The application is a single Tauri 2 program: a Rust core that owns the database, the files "
        "and the plugin processes, and a React 19 interface rendered in the platform's webview. "
        "Analysis is not compiled into the core. Capabilities arrive as <i>plugins</i>, each declared "
        "by one manifest, executed as an isolated child process and read back through a file "
        "contract. The core therefore remains stable while the analytical surface grows, which is the "
        "central architectural claim of the project.")]

    story += [H2("The brief in one page")]
    story += [P(
        "The project brief fixes three things: the lecturer's requirements, the technology "
        "constraint, and eleven modules with their possible features. They are reproduced here "
        "because the rest of this document is organised around them.")]
    story += [H3("Lecturer's main task")]
    story += mk.bullets([
        "Ensure that the project and its outcomes are <i>verifiable</i>.",
        "Ensure that <i>functional thinking</i> has been properly implemented throughout the "
        "development process.",
        "Ensure that the project is <i>ready for open source development</i>.",
    ])
    story += [H3("Technology constraint")]
    story += [P(
        "Blueprint.js for the interface and light computation, Tauri as the desktop shell, and "
        "Python where artificial intelligence requires it. The implementation honours all three: "
        "Blueprint.js supplies the component library and the interaction logic, Tauri 2 owns the "
        "process and the IPC boundary, and Python is present only where a model needs it, inside "
        "plugins, never in the core.")]
    story += [P(
        "Table 1.1 maps each requirement to the mechanism that satisfies it and to the chapter that "
        "documents it. It is the shortest honest answer to the question of how the project meets its "
        "own grading criteria.")]
    story += [mk.table([
        ["Requirement", "Mechanism in the codebase", "Chapter"],
        ["Verifiable outcomes",
         "Copy-on-import keeps every analysed file; results are persisted per image inside one SQLite "
         "database; each export records the parameters and the plugin that produced it; tests "
         "exercise the pure cores and the command implementations against a temporary database.", "3, 4, 19"],
        ["Functional thinking",
         "Blocking I/O sits in <i>shell</i> modules; decisions are pure functions that return plans "
         "and are unit-tested without a filesystem; commands stay thin; plugins receive a payload "
         "and return a value.", "3, 5, 19"],
        ["Open-source readiness",
         "MIT licence, CONTRIBUTING and SECURITY policies, Conventional Commits enforced by a hook, "
         "four formatting and lint gates, cross-platform CI, no credentials in the tree, and a "
         "plugin contract that a stranger can implement without reading the core.", "3, 5, 19"],
    ], [22, 60, 8])]

    story += [H2("How this document is organised")]
    story += [P(
        "The document has three parts. Part I describes the platform as a system: its technology, its "
        "repository, its architecture, its data model and its plugin contract. Part II takes the "
        "eleven modules of the brief one at a time and states, for each, what the code actually does, "
        "which files own it, which data it reads and writes, and where it stops. Part III covers "
        "verification, known limitations and the reference appendices.")]
    story += [mk.table([
        ["Part", "Chapters", "Contents"],
        ["Foundations", "1–6", "Requirements, technology, repository and layering, data model, plugin "
         "system, frontend architecture"],
        ["Modules", "7–17", "Modules 1 to 11 of the brief, one chapter each"],
        ["Verification", "18–19", "Cross-module data flow, tests, quality gates, open issues"],
        ["Appendices", "A–D", "Command reference, schema reference, file locations, glossary"],
    ], [16, 12, 62])]
    story += [P(
        "Part II keeps the brief's numbering: chapter 7 is Module 1, chapter 17 is Module 11, and "
        "section numbers inside a chapter restart at each chapter opener (section 7.3 is the third "
        "section of the Module 1 chapter). The appendix tables use the brief's module numbers, never "
        "chapter numbers, when naming a module.")]

    story += [H2("Conventions")]
    story += mk.bullets([
        "File paths, command names, table names, column names, environment variables and plugin "
        "parameters are set in " + cin("monospace") + " exactly as they appear in the tree.",
        "Interface labels are printed in a bold sans face through " + ui("ui()") + " only where the "
        "document refers to something a user sees; most of this document refers to code, not to "
        "screens.",
        "Numbers with units are written out: 1280 px, 7 days, 60°. A range uses the word <i>to</i>.",
        "Cross-references are by chapter and section number: “see section 5.4”, never “see above”.",
        "A sentence that says <i>implemented</i> means a registered command and a stored table exist; "
        "a sentence that says <i>tested</i> means a test asserts it. Chapter 19 lists the places "
        "where the two differ.",
    ])
    return story


def chapter_technology():
    story = mk.chapter(
        "2", "Technology and Platform",
        "The stack, why each piece is there, and the processes the application creates when it runs.",
        "Implementation constraints")

    story += [H2("The stack")]
    story += [P(
        "Every entry in Table 2.1 is pinned in " + cin("package.json") + " or " +
        cin("src-tauri/Cargo.toml") + "; the versions are the ones the lockfiles resolve "
        "at this commit, not the ranges alone.")]
    story += [mk.table([
        ["Layer", "Technology", "Role"],
        ["Interface", "React 19, TypeScript 6 (strict)", "Screens, state, formatting"],
        ["Components", "Blueprint.js 6", "Controls, dialogs, tables, toasts, theming"],
        ["Map", "Leaflet 1.9, react-leaflet 5, Leaflet-Geoman, marker clustering",
         "Imagery, AOI drawing, annotations, layers"],
        ["Bundler", "Vite 8, port 1420 (strict)", "Dev server, production assets"],
        ["Desktop shell", "Tauri 2 (Rust 2021)", "Window, IPC, asset protocol, dialogs, opener"],
        ["Database", "SQLite via rusqlite 0.32 (bundled) and Diesel 2.4", "One file, two connection "
         "owners: rusqlite for shared reads and transactions, Diesel for Module 1 routines and all "
         "Module 3 persistence"],
        ["Imagery", "image 0.25, tiff 0.9, png 0.17, jpeg-decoder 0.3.2, kamadak-exif 0.6",
         "Decoding, EXIF/XMP, GeoTIFF inspection, thumbnails"],
        ["Execution", "Tokio (process, time, sync, fs), rayon, libc", "Plugin subprocesses, blur "
         "worker threads, cooperative cancellation"],
        ["Plugins", "Rust binaries; Python only for model bridges", "Analysis, one crate per plugin"],
        ["Testing", "cargo test (579 tests), Vitest 5 (7 files)", "Rust unit, doc and command tests; "
         "pure TypeScript helpers"],
        ["Quality", "ESLint 9, Clippy (-D warnings), Prettier 3, rustfmt, Husky 9, commitlint 20",
         "Four pre-commit gates, Conventional Commits"],
    ], [15, 40, 45])]

    story += [H2("Why these choices")]
    story += [P(
        "Tauri rather than Electron is a size and security decision. The shell is a Rust binary that "
        "uses the platform webview, so a build is a few megabytes rather than a bundled browser, and "
        "the only capabilities the webview holds are the ones declared in " +
        cin("capabilities/default.json") + ". Custom commands are auto-allowed; the file "
        "lists plugin and core permissions only, because an unknown " + cin("allow-*") +
        " entry fails the Tauri build script.")]
    story += [P(
        "SQLite rather than a server database follows from the deployment model: a desktop "
        "application that must work offline, on a student laptop, with the database as one portable "
        "file. " + cin("rusqlite") + " is compiled with the " +
        cin("bundled") + " feature, so no system SQLite is required. Diesel is used where "
        "typed queries pay for themselves: Module 1's routine reads and all of Module 3's "
        "persistence, including its WAL-mode connection.")]
    story += [P(
        "Python enters only through plugins. Module 7 needs a deep-learning model that has no "
        "practical Rust equivalent, so its Rust binary starts " +
        cin("bridge/deepforest_bridge.py") + " for inference and treats the bridge as an "
        "implementation detail. Module 8's earlier Python implementation survives as training and "
        "ONNX-export tooling next to the shipped Rust binary. No core code path imports Python.")]
    story += [P(
        "Blueprint.js carries light computation as the brief asks: table sorting, dialog state, form "
        "handling and toast bookkeeping live in the interface, while anything that touches a file, "
        "the database or a subprocess lives in Rust. Chapter 6 draws that boundary in detail.")]

    story += [H2("Processes and threads")]
    story += [P(
        "One application start creates a predictable set of execution contexts. Knowing them explains "
        "why some operations report progress and others simply block.")]
    story += [mk.table([
        ["Context", "Created by", "Work it does"],
        ["Main thread", "Tauri", "Window, IPC dispatch, managed state"],
        ["Webview", "Tauri", "React rendering; calls commands over IPC"],
        ["Blocking pool", cin("tauri::async_runtime"), "File-touching commands moved off the "
         "async runtime: thumbnails, image previews, deletion, import copies"],
        ["Tokio runtime", "Tauri async runtime", "Plugin subprocess supervision, timeouts, progress "
         "streaming, export tasks"],
        ["Scoped workers", cin("blur_task"), "Up to four threads scoring one session's "
         "queued JPEGs, with a cancel flag checked between images"],
        ["Startup threads", cin("lib.rs::run"), "Library orphan sweep and stale plugin-run "
         "sweep, both off the startup path"],
        ["Plugin process", "Module 2 executor", "One child per job, plus its own children (the "
         "DeepForest bridge in Module 7)"],
    ], [18, 30, 52])]
    story += [P(
        "A plugin that crashes or hangs cannot take the window with it: the supervisor owns the "
        "child, keeps its stdin and stdout, enforces the timeout and can kill the process group. This "
        "is the property the brief calls <i>error isolation</i> and it is structural, not defensive "
        "coding sprinkled through the core.")]

    story += [H2("Build, run and test")]
    story += [P(
        "The scripts below are the whole of the developer surface; " + cin("AGENTS.md") +
        " repeats them because agents forget them. " + cin("npm ci") + " is mandatory over "
        "npm install: the lockfile is the single source of dependency truth and a drifted lockfile "
        "blocks a pull request.")]
    story += [mk.table([
        ["Task", "Command"],
        ["Install dependencies", cin("npm ci")],
        ["Web-only development", cin("npm run dev") + " (Vite on 127.0.0.1:1420)"],
        ["Desktop development", cin("npm run tauri dev")],
        ["Type-check and bundle", cin("npm run build") + " (tsc then vite build)"],
        ["Distributable build", cin("npm run tauri build")],
        ["Frontend unit tests", cin("npm run test:unit")],
        ["Backend tests", cin("cargo test --manifest-path src-tauri/Cargo.toml")],
        ["Plugin crate tests", cin("cargo test --manifest-path plugins/<dir>/Cargo.toml")],
        ["Rust API documentation", cin("cargo doc --manifest-path src-tauri/Cargo.toml "
                                                  "--document-private-items --open")],
    ], [26, 74])]
    story += [P(
        "The first desktop start compiles several hundred crates and takes minutes; later starts are "
        "seconds. Five plugin crates build independently of the application and are not part of its "
        "build, which is deliberate: a broken plugin must never block the platform.")]

    story += [H2("Quality gates")]
    story += [P(
        "The pre-commit hook runs four gates in order and refuses the commit if one fails: " +
        cin("lint") + " (ESLint over the whole tree), " + cin("lint:rust") +
        " (Clippy on all targets with <i>-D warnings</i>), " + cin("format:check") +
        " (Prettier) and " + cin("format:rust:check") + " (rustfmt). The commit message is "
        "then validated by commitlint against Conventional Commits, whose allowed types are " +
        cin("build, chore, ci, docs, feat, fix, perf, refactor, revert, style, test") +
        ".")]
    story += [P(
        "CI repeats the gates and adds work the hook cannot do: rustfmt, Clippy and " +
        cin("cargo test") + " on Ubuntu 24.04, then a Vite build and a Tauri build with " +
        cin("--no-bundle") + " on Ubuntu and Windows. The build matrix runs only after "
        "both lint jobs pass. Plugin crates and Vitest are not built in CI, so a plugin or a pure "
        "TypeScript helper can be committed broken; running them is the developer's own "
        "responsibility, and section 19.3 treats that as a gap rather than a feature.")]
    return story


def chapter_repository():
    story = mk.chapter(
        "3", "Repository, Layering and IPC",
        "How the tree is divided, which layer owns which decision, and how the two halves of the "
        "application talk to each other.",
        "Architecture")

    story += [H2("The tree")]
    story += [P(
        "Two source roots matter: " + cin("src/") + " for the interface (44,178 lines of "
        "TypeScript and TSX) and " + cin("src-tauri/src/") + " for the core (59,265 lines "
        "of Rust). The plugin crates under " + cin("plugins/") + " add 20,559 lines of "
        "Rust and are separate compilation units.")]
    story += [mk.code([
        "src/                     React interface",
        "  shell/                 AppShell, Sidebar, module registry, language switcher",
        "  modules/module-NN/     One directory per module page (01, 02, 03, 09, 10, 11)",
        "    module-03/           Atomic-design tree: atoms/ … templates/, services/, store/",
        "  features/              Cross-module features (background task list)",
        "  component_plugin_manager/  Plugin manager UI (manifest formatting, dialogs)",
        "  components/ hooks/ lib/ types/   Shared code",
        "  lib/i18n/              Typed dictionary, en/ and id/ namespaces",
        "src-tauri/src/           Rust core",
        "  lib.rs                 Crate docs (module index), AppState, run(), command registry",
        "  commands/              Every #[tauri::command] of the core, one file per domain",
        "  modules/module_NN/     Business logic per module",
        "  plugin_manager.rs      Plugin supervisor entry (never plugin_manager/mod.rs)",
        "  plugin_manager/        registry/, lifecycle/, executor/, models/, DOCS/",
        "  models/                Serde types that cross the IPC boundary",
        "  services/              Background task registry",
        "  map_controller.rs      One-line facade: pub use modules::module_03::*",
        "plugins/                 One crate per plugin, each with plugin.yaml and src/",
        "schemas/                 YAML schemas for manifests, payloads and results",
        "docs/                    Module 3 documentation (en/ and id/), user guide, this reference",
    ])]

    story += [H2("Layering and the purity boundary")]
    story += [P(
        "The codebase answers the brief's <i>functional thinking</i> requirement with a rule about "
        "where decisions live. A decision is a pure function of its inputs: it reads no file, opens no "
        "connection, starts no process. Doing the thing is an imperative shell that calls the "
        "decision and then acts on the result. The naming convention makes the boundary visible in "
        "the tree: " + cin("*_core") + ", " + cin("*_planner") + " and " +
        cin("*_validation") + " are pure; " + cin("*_io") + " and the "
        "supervisor modules are not.")]
    story += [mk.table([
        ["Layer", "Owns", "Must not"],
        ["Module logic (" + cin("modules/module_NN") + ")", "Parsing, decisions, "
         "transactions, persistence, file work", "Register commands; know about Tauri"],
        ["Commands (" + cin("commands/*.rs") + ")", "Parameter parsing, state access, "
         "error mapping, moving blocking work off the async runtime", "Contain business rules"],
        ["Plugin manager", "Discovery, lifecycle, execution, result persistence", "Be required by a "
         "plugin at runtime (a plugin never calls back into the core)"],
        ["Interface modules", "Screens, local state, IPC wrappers in " + cin("*Commands.ts"),
         "Call " + cin("invoke") + " outside those wrappers"],
        ["Shared helpers (" + cin("src/lib") + ")", "Pure formatting, geometry, parsing",
         "Touch React, Tauri or the DOM"],
    ], [26, 43, 31])]
    story += [P(
        "Three examples show the rule in use. " + cin("plan_db_location") + " decides "
        "where the database lives from three inputs and returns an enum describing a decision the "
        "caller still has to carry out; the tests for it need no filesystem. " +
        cin("plan_job_sweep") + " decides which plugin run folders are stale and returns "
        "them, while the sweep itself deletes. " + cin("aggregate_slice_metrics") +
        " merges the metrics of per-slice plugin runs with a fold that is trivial to test.")]
    story += [P(
        "Two legacy shapes are grandfathered and must not be copied. Module 3 registers its commands "
        "from " + cin("modules/module_03/*/*_ipc_cmd.rs") + " rather than from " +
        cin("commands/") + ", and " + cin("greet") + " sits inline in " +
        cin("lib.rs") + ". The rule for new code is one line: a command function goes in " +
        cin("commands/") + " and is registered in " + cin("invoke_handler") +
        ". Adding a capability entry is not part of it.")]

    story += [H2("Shared state")]
    story += [P(
        "Commands receive state through Tauri's manager rather than through globals. There are four "
        "managed values and one process-wide connection, and the difference between them is the "
        "part newcomers get wrong.")]
    story += [mk.table([
        ["State", "Type", "Used by"],
        [cin("AppState.plugins"), cin("Arc<RwLock<PluginRegistry>>"),
         "Every plugin command; discovery at startup"],
        [cin("AppState.jobs"), cin("Arc<RwLock<ActiveJobTracker>>"),
         "Job start, poll, abort, result retrieval"],
        [cin("AppState.db"), cin("Arc<Mutex<Connection>>"),
         "Modules 1, 9, 10, 11 and the result store: one shared rusqlite connection"],
        [cin("AppState.library_root"), cin("Arc<PathBuf>"),
         "Import, deletion, sweeps, thumbnails: the app-owned image root"],
        [cin("BackgroundTasks"), "Own managed struct",
         "Long-running work that the sidebar shows: blur scoring and dashboard exports"],
        [cin("SessionStore"), "Own managed struct",
         "Module 1 routine queries over Diesel, opening the same database file"],
        ["Module 3 ORM", cin("process-wide Diesel connection in db_io"),
         "All Map Explorer persistence, reached through " +
         cin("with_db_connection")],
    ], [24, 40, 36])]
    story += [P(
        "Two connections to one SQLite file are intentional and safe because Module 3 runs in WAL "
        "mode and every write is short. The rule that follows: Module 3 code never uses " +
        cin("AppState.db") + ", and a command that needs a compound transaction outside "
        "Module 3 uses the shared rusqlite connection rather than opening a third one.")]

    story += [H2("Startup sequence")]
    story += [P(
        "The order in " + cin("run()") + " is the difference between a working library and "
        "a wiped one, so it is written down here as a sequence rather than discovered by reading "
        "1,500 lines.")]
    story += mk.steps([
        "Resolve the app-data directory; fail loudly if it cannot be resolved. Every path below is "
        "absolute for this reason.",
        "Initialise the Module 3 storage root (" + cin("map_storage") + ") and the plugin "
        "run root (" + cin("plugin_runs") + ").",
        "Acquire the single-instance lock in " + cin("map_storage/.app.lock") + ". Only the "
        "primary instance runs startup cleanup and storage reconciliation; a second instance opens "
        "read-only in spirit and skips both.",
        "Decide the database location with " + cin("plan_db_location") + ": an existing "
        "&lt;app-data&gt;/aerial.db wins, " + cin("AAP_DB_PATH") + " overrides everything, a "
        "legacy " + cin("./aerial.db") + " in the working directory is copied (never "
        "moved), otherwise the app-data location starts fresh.",
        "Open the shared rusqlite connection and run the additive migrations: Module 1 schema, Module 9 "
        "plots, Module 9 indicators, Module 10 comparisons, plugin results, then Module 3's Diesel "
        "schema.",
        "Resolve " + cin("library_root") + " (" + cin("AAP_LIBRARY_ROOT") +
        " or &lt;app-data&gt;/library) and register the managed state.",
        "Start two detached threads: the stale plugin-run sweep and the library orphan sweep. A large "
        "library must not delay the window.",
        "Discover plugins from the first existing candidate directory (" + cin("plugins") +
        ", ../plugins, ../../plugins), load " + cin("plugin_state.yaml") + ", and apply the "
        "saved enabled/disabled state.",
        "Register every command from " + cin("generate_handler!") + " — 115 of them at this "
        "commit — and resume queued blur work if this is the primary instance.",
    ])
    story += [P(
        "A failure in any schema step is logged as a warning and the window still opens. That is a "
        "deliberate choice: Modules 2 to 11 do not need Module 1's tables, and a desktop application "
        "that refuses to start because one migration failed is harder to diagnose than one that "
        "starts and reports.")]

    story += [H2("The IPC contract")]
    story += [P(
        "Commands are ordinary Rust functions with a " + cin("#[tauri::command]") +
        " attribute, registered in one macro. Arguments arrive as JSON; structs that cross the "
        "boundary derive Serde and use camelCase, so Rust's " + cin("image_id") + " is " +
        cin("imageId") + " in the interface. Errors do not travel as strings by accident: "
        "commands return " + cin("Result<T, CommandError>") + ", whose variants carry a "
        "message the interface can show.")]
    story += [P(
        "Three event channels complement request/response. The interface subscribes through " +
        cin("@tauri-apps/api/event") + " and re-renders on each message.")]
    story += [mk.table([
        ["Event", "Emitted by", "Payload carries"],
        [cin("import-progress"), "Module 1 import", "Files examined, copied, skipped and "
         "the current name"],
        [cin("background-task-updated"), "Background task registry",
         "A " + cin("TaskSnapshot") + ": kind, title, phase, processed and total, state"],
        ["Plugin job progress", "Module 2 executor", "The parsed " + cin("PROGRESS:{json}") +
         " line, throttled, plus phase changes"],
    ], [22, 26, 52])]
    story += [P(
        "Blocking work has a house rule: a command marked " + cin("async") + " is one that "
        "cannot afford to block the runtime, so it hands the file work to " +
        cin("tauri::async_runtime::spawn_blocking") + " and awaits the join. " +
        cin("thumbnail_image") + ", " + cin("preview_image") + ", " +
        cin("delete_session") + " and the temporal comparisons follow it. A new command "
        "that reads or writes many files should follow it too.")]
    return story


def chapter_data():
    story = mk.chapter(
        "4", "Data Model and Storage",
        "One database, four directories, and the retention rules that keep an analysed file from "
        "disappearing.",
        "Data")

    story += [H2("Where everything lives")]
    story += [P(
        "Nothing the application needs is written inside the repository. The working tree is source; "
        "the user's data lives under the platform's app-data directory, and three environment "
        "variables move it elsewhere for testing or for a portable install.")]
    story += [mk.table([
        ["Data", "Default location", "Override"],
        ["SQLite database", cin("<app-data>/aerial.db"), cin("AAP_DB_PATH")],
        ["Imported images", cin("<app-data>/library/projects/…"),
         cin("AAP_LIBRARY_ROOT")],
        ["Thumbnail cache", cin("<library>/.thumbs/"), "—"],
        ["Trash batches", cin("<library>/.trash/<unix-seconds>-<pid>/"), "—"],
        ["Map Explorer files", cin("<app-data>/map_storage/"), cin(
            "AAP_STORAGE_DIR")],
        ["Orthomosaic tiles and originals", cin("map_storage/ortho/…"), "via storage root"],
        ["Plugin run folders", cin("<app-data>/plugin_runs/exec_<date>_<id>/"), "—"],
        ["Exports and reports", "Save As path, else the OS Downloads folder, else " +
         cin("map_storage/exports/"), "—"],
    ], [24, 50, 26])]
    story += [P(
        "A database location is not a preference but a consistency requirement. A relative " +
        cin("aerial.db") + " combined with a sweep that deletes unreferenced files is "
        "exactly how a library gets emptied, so the path is resolved absolutely at startup and the "
        "legacy placeholder file is copied rather than adopted in place.")]

    story += [H2("Schema overview")]
    story += [P(
        "Sixteen tables exist at this commit. Each is created with " +
        cin("CREATE TABLE IF NOT EXISTS") + " or an equivalent additive migration, each "
        "belongs to one module, and each is read by at least one downstream consumer.")]
    story += [mk.table([
        ["Table", "Owner", "Holds"],
        [cin("project"), "Module 1", "Project name, description, timestamps"],
        [cin("session"), "Module 1", "Flight session: project, name, optional date range, "
         "status"],
        [cin("image"), "Module 1", "One imported file: path in the library, GPS, capture "
         "time, altitude, size, format, camera, source path, content hash, DNG sibling, blur score and "
         "flag, heading"],
        [cin("blur_queue"), "Module 1", "JPEGs still waiting for a score"],
        [cin("blur_finalize_queue"), "Module 1", "Sessions whose flags still need a "
         "durable re-derivation"],
        [cin("schema_migration"), "Module 1", "Applied migration markers"],
        [cin("plot"), "Module 9", "Named plot boundary with geodesic area and perimeter"],
        [cin("plot_indicator"), "Module 9", "Latest value per plot, plugin and indicator"],
        [cin("temporal_comparison"), "Module 10", "One comparison: sessions, periods, "
         "summary payload"],
        [cin("temporal_comparison_detail"), "Module 10", "Per-location rows of a "
         "comparison"],
        [cin("plugin_image_result"), "Module 2", "Latest metrics and artifact paths per "
         "image and plugin"],
        [cin("aoi"), "Module 3", "Area of interest: geometry, area, perimeter, scope"],
        [cin("annotation"), "Module 3", "Text annotation with geometry and measurements"],
        [cin("layer"), "Module 3", "Layer: category, visibility, opacity, order, payload"],
        [cin("photo"), "Module 3", "Geotagged photograph, not an analysis input"],
        [cin("sp_result"), "Module 3", "Spatial result header; " +
         cin("sp_result_feature") + " holds its features"],
    ], [28, 14, 58])]

    story += [H2("Key tables in detail")]
    story += [P(
        "The image row is the centre of the model: everything downstream refers to an image id, and "
        "the fields below are the ones a report depends on.")]
    story += [mk.table([
        ["Column", "Type", "Meaning"],
        [cin("id"), "TEXT PK", "UUID generated on import"],
        [cin("session_id"), "TEXT", "Owning session"],
        [cin("file_path"), "TEXT", "Absolute path of the copy inside the library"],
        [cin("source_path"), "TEXT", "Where the file came from, for provenance"],
        [cin("content_hash"), "TEXT", "SHA-256 of the bytes, read once at import"],
        [cin("location_lat") + ", " + cin("location_lon"), "REAL",
         "GPS position, null when absent or invalid"],
        [cin("gps_altitude_m"), "REAL", "Altitude above the ellipsoid"],
        [cin("captured_at"), "TEXT", "ISO 8601 acquisition time"],
        [cin("width") + ", " + cin("height"), "INTEGER", "Pixel dimensions"],
        [cin("format"), "TEXT", "Format sniffed from the bytes, not the extension"],
        [cin("make") + ", " + cin("camera_model"), "TEXT", "Camera identification"],
        [cin("raw_sibling_id"), "TEXT", "The DNG paired to this JPEG, or the reverse"],
        [cin("analysis_ready"), "INTEGER", "Whether a plugin can analyse this row"],
        [cin("blur_score"), "REAL", "Laplacian variance, null until scored"],
        [cin("is_blurry"), "INTEGER", "Session-relative flag, re-derived per session"],
        [cin("heading_deg"), "REAL", "Camera heading, used for footprint geometry"],
    ], [26, 14, 60])]
    story += [P(
        "The result table is the contract between analysis and reporting. Its uniqueness constraint "
        "is the whole design: one row per image and plugin means “latest value” is a lookup, not an "
        "aggregation.")]
    story += [mk.code([
        "CREATE TABLE plugin_image_result (",
        "    id TEXT PRIMARY KEY, image_id TEXT NOT NULL, session_id TEXT,",
        "    plugin_id TEXT NOT NULL, execution_id TEXT,",
        "    metrics TEXT NOT NULL,     -- JSON object of numbers and labels",
        "    artifacts TEXT NOT NULL,   -- JSON list of {kind, path, mime}",
        "    created_at TEXT NOT NULL,",
        "    UNIQUE(image_id, plugin_id)",
        ")",
    ])]
    story += [P(
        "Metrics are JSON rather than columns because a plugin's vocabulary is its own: coverage, "
        "tree count, class shares and condition shares have nothing in common except that they are "
        "numbers with names. Storing them as JSON keeps the core schema stable while the plugin "
        "surface grows, and the reporting layer reads the keys it understands.")]
    story += [P(
        "Plot indicators follow the same idea one level up. A pipeline emits an indicator per plot; " +
        cin("plot_indicator") + " stores " + cin("(plot_id, plugin_id, "
        "indicator)") + " with either a numeric value or a text value, so a class name and a "
        "percentage can live in one table without a type trick.")]

    story += [H2("Migrations")]
    story += [P(
        "There is no migration framework in the core. Each module exposes a function that creates its "
        "tables if they do not exist, adds missing columns when a table predates a field, and returns "
        "an error the caller logs. " + cin("run()") + " calls all of them in a fixed "
        "order. A new migration copies the pattern: additive, idempotent, never destructive, and "
        "called from " + cin("run()") + ".")]
    story += [P(
        "The image table has the one genuinely delicate migration in the codebase, because SQLite "
        "cannot add a constraint. The old table is rebuilt as " + cin("image_new") + ", "
        "rows are copied with their computed fields, and the rename happens inside a transaction; the "
        "procedure is written out in " + cin("flight_session") + " with the failure modes "
        "it guards against.")]

    story += [H2("Retention and safety")]
    story += [P(
        "The application deletes files, so the rules for deletion are part of the data model rather "
        "than an implementation detail.")]
    story += mk.bullets([
        "<b>Deletion is a move.</b> Callbacks that remove or replace files move them into " +
        cin("<library>/.trash/<unix-seconds>-<pid>/") + ", keeping the "
        "session-relative path and never overwriting a name. Batches older than 30 days are purged by "
        "the next sweep. " + cin("delete_session") + " attempts a real removal first and "
        "rescues the leftover folder into the current batch only if that fails part-way.",
        "<b>A run folder is deleted only when nothing points at it.</b> The startup sweep removes "
        "execution folders older than 7 days that no " + cin("plugin_image_result") + " row "
        "references, in both the new run root and the OS temp folder where older runs live. Modules "
        "10 and 11 read those artifacts, so a referenced folder is never touched.",
        "<b>Orphaned copies are chased, not guessed.</b> The library sweep compares the files on disk "
        "with the paths in SQLite for sessions that exist, ignores anything younger than the minimum "
        "age so an in-flight import is safe, and trashes what is left.",
        "<b>Thumbnails are cache.</b> They live outside " + cin("projects/") + " under " +
        cin(".thumbs") + ", keyed by source path, mtime and size, so the orphan sweep "
        "never sees them and a changed file invalidates its own entry.",
    ])
    story += [P(
        "The three directories that hold user data are therefore in a defined relationship: the "
        "database is the index, the library and " + cin("map_storage") + " hold files that "
        "the index refers to, and " + cin("plugin_runs") + " holds artefacts that become "
        "referenced only when a run is published. Section 5.6 explains what publishing means for "
        "that last relationship.")]
    return story


def chapter_plugins():
    story = mk.chapter(
        "5", "The Plugin Contract",
        "One manifest, two YAML files and one process boundary: everything an analysis needs and "
        "everything the core promises in return.",
        "Module 2 · Architecture")

    story += [H2("Why a file contract")]
    story += [P(
        "A plugin could have been a shared library with a Rust trait, and the platform would have been "
        "smaller. It would also have been impossible to write a plugin in Python, impossible to crash "
        "one without taking the window down, and impossible to run two versions side by side. The "
        "contract chosen instead is deliberately boring: a directory with a manifest, a process that "
        "reads one YAML file and writes another. Any language that can parse YAML and write a PNG can "
        "be a plugin.")]
    story += [P(
        "The cost is that the core knows nothing about a plugin except what the manifest says. That "
        "asymmetry is what makes " + cin("plugin.yaml") + " the single most important "
        "file in the architecture, and why it is validated against a schema rather than parsed "
        "optimistically.")]

    story += [H2("Anatomy of plugin.yaml")]
    story += [P(
        "Every plugin ships one " + cin("plugin.yaml") + " validated against " +
        cin("schemas/plugin.schema.yaml") + ". The manifest replaced an earlier JSON "
        "layout; discovery now skips any directory that has " + cin("manifest.json") +
        " but no " + cin("plugin.yaml") + ".")]
    story += [mk.table([
        ["Section", "Contents", "Used for"],
        [cin("metadata"), "id, name, version, description, category, tags, author",
         "Registry listing, ordering, demo detection (a " + cin("demo") + " tag starts the "
         "plugin disabled)"],
        [cin("runtime"), "type (" + cin("python") + ", " +
         cin("binary") + ", " + cin("wasm") + "), entrypoint, interpreter, "
         "arguments, timeout", "How to start the process and how long to wait"],
        [cin("parameters"), "Typed form fields: " + cin("number") + ", " +
         cin("string") + ", " + cin("select") + ", " +
         cin("boolean") + " with default, min, max, options",
         "The configuration dialog and pre-flight validation"],
        [cin("inputs"), "Supported MIME types, required inputs",
         "Compatibility filtering before a job starts"],
        [cin("outputs"), "Declared metrics and artifact kinds",
         "Result validation and the wording of the result view"],
    ], [18, 46, 36])]

    story += [H2("The execution protocol")]
    story += [P(
        "A job is a directory. The supervisor writes " + cin("payload.yaml") + " into it, "
        "starts the entrypoint with " + cin("--input <payload.yaml> --output "
        "<result.yaml>") + ", and waits. The payload carries the image path, the project and session "
        "identity, the resolved parameters, contextual values injected by Modules 3 or 9 (for "
        "example image bounds), and the output directory the plugin may write artefacts into.")]
    story += mk.steps([
        "Discovery reads the manifest, resolves the entrypoint and records the plugin in the registry "
        "with its enabled flag.",
        "The interface asks " + cin("query_compatible_plugins") + " for plugins whose "
        "declared MIME types and inputs fit the selected image or area of interest.",
        "The request is validated against the plugin's own contract before any process starts: the "
        "MIME type must be declared (" + cin("UNSUPPORTED_MIME_TYPE") + "), and declared "
        "number, select and boolean parameters must match type, range and options (" +
        cin("INVALID_PARAMETERS") + "). Undeclared keys and string parameters pass through "
        "on purpose, because Modules 3 and 9 inject contextual values such as " +
        cin("image_bounds") + ".",
        "The executor creates the run folder, writes the payload and starts the process asynchronously.",
        "The plugin writes " + cin("PROGRESS:{json}") + " lines to stdout while it works. "
        "The supervisor parses them, throttles them, and forwards phase changes to the interface.",
        "The plugin writes " + cin("result.yaml") + " and exits. A non-zero exit, a "
        "timeout, a missing result or an unparsable result becomes a structured error attributed to "
        "the plugin, never to the core.",
    ])
    story += [plugin_execution_diagram()]
    story += [P(
        "Another invocation form exists for pre-flight: " + cin("--healthcheck") +
        " must answer quickly and report the plugin's real ability to run. A plugin whose model "
        "weights are missing, whose ONNX feature was not compiled in, or whose Python packages are "
        "absent reports <i>unhealthy</i> with a reason. That behaviour is a requirement, not a "
        "courtesy: a plugin that answers healthy and then fails spends the user's time on an image "
        "that was never going to be analysed.")]

    story += [H2("Validation, twice")]
    story += [P(
        "The core validates the request against the manifest. The five RGB plugins go further and "
        "repeat the check inside their own binary, against a " + cin("plugin.yaml") +
        " embedded at build time, because a plugin may also be invoked by hand or by a future caller. "
        "Each of their crates carries an identical " + cin("src/contract_check.rs") +
        " and its " + cin("testdata") + " fixtures.")]
    story += [P(
        "The same duplication protects against damaged input. A JPEG whose picture is incomplete is "
        "rejected before analysis: marking and a block count of every scan must agree, and a "
        "progressive file must have delivered every coefficient to full precision by the end marker, "
        "so data cut short and given a fresh end marker fails. Lossless, hierarchical and "
        "arithmetic-coded files are refused outright rather than misread. The check is the same code "
        "as " + cin("module_01/jpeg_integrity.rs") + ", and a test (" +
        cin("plugin_copies_match_this_check") + ", run by CI) fails if the copies drift.")]

    story += [H2("Lifecycle and state")]
    story += [P(
        "Installation takes a " + cin(".zip") + ", extracts it into " +
        cin("plugins/<id>/") + " with Zip-Slip protection (no entry may resolve outside "
        "the target), validates the manifest, and registers the result. Removal deletes the directory "
        "and its state entry. Enable and disable write " + cin("plugin_state.yaml") +
        " next to the plugin directory, and that file wins over the manifest's default, which is why "
        "a " + cin("demo") + " plugin the user deliberately enabled stays enabled.")]
    story += [mk.table([
        ["Operation", "Command", "Effect"],
        ["Discover", cin("reload_plugins"), "Rescan the directory and rebuild the registry"],
        ["Inspect", cin("get_installed_plugins") + ", " +
         cin("get_plugin_details"), "Summary list, full contract"],
        ["Install / remove", cin("install_plugin") + ", " +
         cin("remove_plugin"), "Directory plus state entry"],
        ["Enable / configure", cin("set_plugin_status") + ", " +
         cin("update_plugin_config"), "Persisted overrides of manifest defaults"],
        ["Health", cin("check_plugin_health"), "Runs " + cin("--healthcheck") +
         " with a short timeout"],
        ["Run", cin("start_plugin_job") + ", " + cin("abort_plugin_job") + ", " +
         cin("get_job_status") + ", " + cin("get_job_result"),
         "Process, progress, cancellation, result"],
    ], [18, 42, 40])]

    story += [H2("Publishing results")]
    story += [P(
        "A finished job is an artefact in a folder. It becomes data when the user publishes it: " +
        cin("publish_plugin_run") + " writes the metrics and artifact paths into " +
        cin("plugin_image_result") + " (replacing any previous row for that image and "
        "plugin), and Modules 10 and 11 then read it without recomputing anything. This is the "
        "reason a published run folder is protected from the retention sweep, and the reason " +
        "downstream modules can be written against a table instead of against each plugin.")]
    story += [P(
        "Artifacts are files, not database blobs: masks, overlays, GeoJSON and PNG previews stay on "
        "disk under the run folder and travel as paths. The interface displays them through the Tauri "
        "asset protocol, whose scope in " + cin("tauri.conf.json") + " is limited to " +
        cin("$APPDATA/map_storage/**") + ", so a webview can only load files the "
        "application put there.")]

    story += [H2("Writing a new plugin")]
    story += mk.steps([
        "Copy " + cin("plugins/template/") + ". It is the canonical starter: a Python "
        "plugin with a complete manifest, a healthcheck and a sample result.",
        "Set " + cin("metadata.id") + " to a kebab-case identifier; the directory name need "
        "not match, but the id must be unique because every result row is keyed by it.",
        "Declare the parameters you accept, with types, defaults and ranges. If the plugin ingests an "
        "image, declare the MIME types in " + cin("inputs") + ".",
        "Implement " + cin("--healthcheck") + " honestly, and the two-argument invocation "
        "to read the payload and write the result.",
        "Write artefacts into the output directory given by the payload, not next to the source image.",
        "Add unit tests for the pure parts and a CLI test for the contract; then build and copy the "
        "binary to the path in " + cin("runtime.entrypoint") + ".",
        "Document the plugin's README with its build step and its parameters — a plugin that cannot be "
        "rebuilt by a stranger is not open-source ready.",
    ])
    return story
