## Summary

<!-- Describe what this PR changes and why. -->

## Related issues

<!-- e.g. Closes #123 -->

## Type of change

- [ ] `build` — changes to the build system or external dependencies
- [ ] `chore` — maintenance tasks that don't affect src or test files
- [ ] `ci` — changes to CI configuration or scripts
- [ ] `docs` — documentation only
- [ ] `feat` — a new feature
- [ ] `fix` — a bug fix
- [ ] `perf` — a performance improvement
- [ ] `refactor` — a code change that neither fixes a bug nor adds a feature
- [ ] `revert` — reverts a previous commit
- [ ] `style` — formatting/style only, no code logic change
- [ ] `test` — adding or correcting tests

## How this was tested

<!-- Describe how you verified this change: the automated tests you ran (`npm run test:unit`,
`cargo test --manifest-path src-tauri/Cargo.toml`, a plugin's `cargo test`) and the manual steps in
the app (e.g. `npm run tauri dev`, imported a session and reproduced X). Manual verification is
expected for every user-facing change. -->

## Checklist

- [ ] This PR is atomic — one logical change, nothing unrelated bundled in.
- [ ] Commit message(s) follow [Conventional Commits](https://www.conventionalcommits.org/).
- [ ] `npm run lint` passes.
- [ ] `npm run lint:rust` passes.
- [ ] `npm run format:check` passes.
- [ ] `npm run format:rust:check` passes.
- [ ] Tests for the code I touched pass (`npm run test:unit`, `cargo test`, or the plugin's own tests).
- [ ] New UI text goes through `src/lib/i18n/`, in both English and Indonesian.
- [ ] No `allow-*` entry was added to `src-tauri/capabilities/default.json` for a custom command
      (custom commands are auto-allowed; an unknown entry breaks the build).
- [ ] Documentation (README.md, AGENTS.md, etc.) is updated if this change affects what they describe.
