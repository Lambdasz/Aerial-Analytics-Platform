# Contributing to Aerial Analytics Platform

This document covers the workflow, conventions, and quality gates you'll need to know before opening a pull request.

## Table of Contents

- [Getting Started](#getting-started)
- [Development Workflow](#development-workflow)
- [Branching](#branching)
- [Dependencies](#dependencies)
- [Commit Conventions](#commit-conventions)
- [Code Style & Quality Gates](#code-style--quality-gates)
- [Architecture Notes](#architecture-notes)
- [Keeping Docs in Sync](#keeping-docs-in-sync)
- [Pull Requests](#pull-requests)
- [Releases](#releases)
- [Reporting Bugs & Requesting Features](#reporting-bugs--requesting-features)

## Getting Started

Follow the [Development Guide](docs/development.md#getting-started) to install the Tauri system
dependencies, Rust/cargo, and Node.js/npm, then clone the repo.

Once cloned, install JS dependencies with:

```bash
npm ci
```

> [!CAUTION]
> ALWAYS use `npm ci` (clean install), NOT `npm install`, so you get the lockfile-locked versions and
> avoid merge conflicts on `package-lock.json`.

## Development Workflow

- `npm run dev` — Vite dev server only (web, no Tauri).
- `npm run tauri dev` — full desktop dev (Vite + Tauri/Rust). The first run downloads and builds all
  Rust dependencies from `src-tauri/Cargo.lock`, so it can take a while.
- `npm run build` — typecheck + Vite build (web).
- `npm run tauri build` — build the distributable desktop app.

## Branching

Branch off `main` using the same `<type>/<short-kebab-description>` pattern used throughout this repo
(e.g. `chore/scaffold-project`, `feat/plugin-loader`), where `<type>` matches one of the commit types
below.

## Dependencies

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
> Dependency-related branches are intended to be **very short-lived** (i.e. must be merged and deleted under 1 day after creating the branch).

## Commit Conventions

All commits and pull requests MUST be **atomic** — one logical change per commit/PR, nothing unrelated
bundled in.

Commit messages MUST follow [Conventional Commits](https://www.conventionalcommits.org/), enforced by
commitlint (`.husky/commit-msg`, `commitlint.config.js`):

```
<type>[optional scope]: <description>

[optional body]

[optional footer(s)]
```

- A blank line is REQUIRED before the body (if present) and before the footer(s) (if present).
- `<type>` MUST be one of: `build`, `chore`, `ci`, `docs`, `feat`, `fix`, `perf`, `refactor`, `revert`,
  `style`, `test`.
- The `body-max-line-length` rule is disabled, so wrap body text however reads best.

## Code Style & Quality Gates

| Task                            | Command                     |
| ------------------------------- | --------------------------- |
| Run ESLint                      | `npm run lint`              |
| Fix ESLint issues               | `npm run lint:fix`          |
| Run Rust linting (clippy)       | `npm run lint:rust`         |
| Check Prettier formatting       | `npm run format:check`      |
| Fix Prettier formatting issues  | `npm run format`            |
| Check Rust formatting (rustfmt) | `npm run format:rust:check` |
| Fix Rust formatting issues      | `npm run format:rust`       |

The `.husky/pre-commit` hook runs, in order: `lint`, `lint:rust`, `format:check`, `format:rust:check`.
**All four MUST pass to commit.** Before committing, it's easiest to just run:

```bash
npm run lint:fix
npm run format
npm run format:rust
```

Frontend unit tests use Vitest: run `npm run test:unit`, or one file with
`npx vitest run src/modules/module-09/plotAnalytics.test.ts`. Rust tests use
`cargo test --manifest-path src-tauri/Cargo.toml` and
`cargo test --manifest-path crates/aap-geo/Cargo.toml`; a Rust plugin is tested with
`cargo test --manifest-path plugins/<dir>/Cargo.toml`.

These four checks, plus `cargo test` for `src-tauri` and `crates/aap-geo`, and a Vite/Tauri build on
Ubuntu, are enforced in CI (`.github/workflows/ci.yml`) on every push and pull request to `main`.
Vitest and the plugin crates are not run by CI, so run them yourself when you touch tested code.
Bypassing the pre-commit hook (e.g. with `--no-verify`) only skips the local check; the PR will still
fail CI if the gates don't pass.

## Architecture Notes

See [the Development Guide § Project Structure](docs/development.md#project-structure) for the full annotated directory
tree, including planned-but-not-yet-created directories. The notes below cover where new code
belongs within that layout — keep both docs up to date as the layout evolves.

- `src/` is the React frontend (entry: `src/main.tsx`, root component: `src/App.tsx`). It talks to the
  Rust backend via Tauri's `invoke` (`@tauri-apps/api`), which calls `#[tauri::command]` functions.
- `src-tauri/src/lib.rs` is the Rust backend entry point (`run()`), where commands are registered via
  `invoke_handler(tauri::generate_handler![...])` and plugins via `.plugin(...)`.
- Custom Tauri commands are auto-allowed, so a new command needs no capability entry. Never add an
  `allow-*` entry for a command you wrote: an unknown entry fails the Tauri build script.
  `src-tauri/capabilities/default.json` lists plugin and core permissions only (`opener:default`,
  `dialog:default`, …).
- The Vite dev server port is fixed at `1420` (`strictPort: true`) and MUST match `devUrl` in
  `src-tauri/tauri.conf.json`.
- The project favors **functional programming principles** where practical (a stated project goal) —
  prefer pure functions and immutable data over mutation and side effects when designing new modules.
- This project uses a plugin-based architecture for analytical capabilities. A failing plugin
  (including one that shells out to or embeds Python) **MUST NOT** crash the core app — keep that
  boundary in mind when touching plugin-related code.

**Where new code goes:**

- **New Tauri command** → a file in `src-tauri/src/commands/`, registered in the
  `invoke_handler(tauri::generate_handler![...])` list in `src-tauri/src/lib.rs`. Two steps; no
  capability entry.
- **Command bodies MUST stay thin** — parse/validate input, call into `modules/module_NN/`, map
  errors. Logic that could be unit-tested belongs in the module, not in a `#[tauri::command]`
  function.
- **New data model (struct/enum)** → `src-tauri/src/models/`. If it crosses the IPC boundary, derive
  `Serialize`/`Deserialize` and add the matching TS type next to the caller
  (`src/features/<feature>/types.ts`, or `src/types/` once 2+ features need it).
- **New helper function** → the owning `src-tauri/src/modules/module_NN/` (Rust), `crates/aap-geo/`
  for shared WGS84 geometry, or `src/lib/` (TypeScript). Prefer pure functions and immutable data —
  functional programming is a stated project goal.
- **New UI** → start inside `src/features/<feature>/`. Promote a component/hook to the shared
  `src/components/`, `src/hooks/`, `src/lib/`, or `src/types/` only once a second feature needs it.
- **Analysis plugins live in `plugins/`**, each one its own crate with a `plugin.yaml`. The manager
  that discovers, installs and runs them is `src-tauri/src/plugin_manager/`. Separate repositories
  under the Lambdasz organisation mirror each plugin's source and publish its release `.zip`. A
  failing plugin MUST NOT crash the core app, so all plugin execution MUST stay behind that
  boundary.

## Keeping Docs in Sync

All documentation (`README.md`, `AGENTS.md`, `CONTRIBUTING.md`, and any future docs) MUST be kept up to
date as the code changes. If your change affects a documented command, architecture, or behavior,
update the relevant doc in the **same** change.

## Pull Requests

- Keep PRs atomic — one logical change, nothing unrelated bundled in.
- Fill in the pull request template, including how you tested the change.
- Make sure all four pre-commit checks pass locally before pushing.
- Link related issues (e.g. `Closes #123`).

`main` is protected by a ruleset. A PR can only be merged when:

- the `CI` check passes (the Windows build is informational and does not block);
- it has one approving review, given after the last push (a new push dismisses earlier approvals);
- every review thread is resolved.

PRs are merged with **squash merge** only, and force pushes to `main` are blocked. Adding the
`automerge` label to a PR from a branch in this repository turns on GitHub auto-merge: it is merged
as soon as the rules above are met. Removing the label turns it off again.

## Releases

Versions follow [Semantic Versioning](https://semver.org/). To bump the version, run the
**Version bump** workflow (Actions → Version bump → Run workflow) with a version (`x.y.z`, or
`major` / `minor` / `patch`) and an optional release note. It updates every version field
(`package.json`, `package-lock.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`,
`src-tauri/Cargo.lock`, the Hugging Face card badge) and, with a note, adds a `<release>` entry to the
AppStream metainfo, then opens a PR. Locally, `npm run version:bump -- <version> ["note"]` does the
same without committing.

After the bump PR is merged, push a `v<version>` tag. The **Release** workflow
(`.github/workflows/linux-release.yml`) builds the `.deb`, `.AppImage`, the Windows installer and a universal macOS `.dmg` and
attaches them to the GitHub Release; it fails if the tag does not match the app version. Plugin zips
are built separately (`npm run plugins:pack`, or the manual **Build plugin zips** workflows for
macOS and Windows).

## Reporting Bugs & Requesting Features

Use the issue templates (Bug Report / Feature Request) when opening a new issue — they'll prompt you
for the details maintainers need to triage.

For security vulnerabilities, **do not** open a public issue — see [SECURITY.md](SECURITY.md) instead.
