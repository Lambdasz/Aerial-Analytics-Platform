//! # Plugin System & Extension Manager (Module 2)
//!
//! Provides a plugin-based architecture so that analytical capabilities can be
//! installed, registered, configured, executed, enabled, disabled, and removed
//! without modifying the core platform.
//!
//! ## Architecture
//!
//! ```text
//! ┌──────────────┐      ┌───────────────────┐      ┌──────────────┐
//! │   Frontend   │─────▶│ commands::plugins │─────▶│  payload.rs  │
//! │  (React/TS)  │◀─────│    (IPC cmds)     │◀─────│  (preflight) │
//! └──────────────┘      └─────────┬─────────┘      └──────────────┘
//!                                 │
//!                 ┌───────────────┼───────────────┐
//!                 ▼               ▼               ▼
//!          ┌────────────┐  ┌────────────┐  ┌────────────┐
//!          │  registry  │  │  executor  │  │ lifecycle  │
//!          │ (discover) │  │  (spawn)   │  │ (install)  │
//!          └────────────┘  └────────────┘  └────────────┘
//!                 │               │               │
//!                 ▼               ▼               ▼
//!          ┌────────────┐  ┌────────────┐  ┌────────────┐
//!          │   models   │  │            │  │  error.rs  │
//!          │   (DTOs)   │  │            │  │  (types)   │
//!          └────────────┘  └────────────┘  └────────────┘
//! ```
//!
//! ## Submodules
//!
//! Tauri IPC command wrappers live in `commands::plugins`, delegating to the
//! domain modules below:
//!
//! | Submodule | Responsibility |
//! |-----------|----------------|
//! | [`error`] | Domain error types and [`CommandError`](error::CommandError) DTO |
//! | [`models`] | Pure data models, DTOs, and `plugin.schema.yaml`-conforming types |
//! | [`registry`] | Domain 1: `plugin.yaml` discovery, registry indexing, compatibility queries, and health checks |
//! | [`lifecycle`] | Domain 2: plugin installation, removal, enable/disable, and `plugin_state.yaml` persistence |
//! | [`executor`] | Domain 3: async subprocess supervision, timeout enforcement, progress streaming, and result validation |
//! | [`batch`] | Pure batch planner and sequential async runner for Project / Session / Image multi-plugin execution |
//! | [`payload`] | Compatibility shim for Module 1 (`ImageMetadata`, preflight checks, and `payload.yaml` assembly) |
//! | [`result_handler`] | Compatibility shim for Module 9 (`ExecutionResult`, `result.yaml` parsing, and run history) |
//! | [`result_store`] | Impure SQLite persistence for per-image plugin metrics and artifact paths (`plugin_image_result`) |
//!
//! ## Purity Boundary
//!
//! Each domain separates a **Pure Core** (`registry`, `lifecycle`, and `executor` pure submodules, plus [`models`]) from an
//! **Imperative Shell** ([`registry`], [`lifecycle`], [`executor`], [`result_store`]):
//!
//! - **Pure Cores** (`registry` pure submodules, `lifecycle` pure submodules, `executor` pure submodules) contain
//!   deterministic validation, state transitions, DTO transforms, and parallel
//!   parsing with zero I/O, clock, RNG, or Tauri state access.
//! - **Imperative Shells** (`registry`, `lifecycle`, `executor`, `result_store`)
//!   own filesystem I/O, ZIP extraction, async Tokio subprocesses, SQLite queries,
//!   and `RwLock` synchronization, delegating domain logic to their cores while
//!   `commands::plugins` handles the Tauri IPC boundary.
//!
//! ## Fault Isolation
//!
//! A failing plugin **must not** crash the core app. All subprocess operations
//! are async (Tokio) and the Tauri main thread is never blocked.
pub mod assets;
pub mod batch;
pub(crate) mod batch_dependencies;
pub mod error;
pub mod executor;
pub mod lifecycle;
pub mod models;
pub mod payload;
pub mod registry;
pub mod result_handler;
pub mod result_store;
