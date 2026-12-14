# Flathub package

Source-build [Flathub](https://flathub.org) manifest for Aerial Analytics Platform
(`io.github.Lambdasz.Aerial-Analytics-Platform`). Unlike `packaging/flatpark/`, this
builds the app from the tagged source tree — Flathub does not accept `extra-data`
for free-software apps.

| File                                                        | Purpose                                                    |
| ----------------------------------------------------------- | ---------------------------------------------------------- |
| `io.github.Lambdasz.Aerial-Analytics-Platform.yml`          | Flatpak manifest (git source + Rust/Node vendored sources) |
| `io.github.Lambdasz.Aerial-Analytics-Platform.desktop`      | Desktop entry (name matches the app-id)                    |
| `io.github.Lambdasz.Aerial-Analytics-Platform.metainfo.xml` | AppStream metadata                                         |
| `io.github.Lambdasz.Aerial-Analytics-Platform.png`          | 512×512 icon (copy of `src-tauri/icons/icon.png`)          |
| `flathub.json`                                              | Flathub CI config (x86_64 only for now)                    |
| `cargo-sources.json`                                        | Vendored crates (generated from `src-tauri/Cargo.lock`)    |
| `node-sources.json`                                         | Vendored npm packages (generated from `package-lock.json`) |
| `generate-sources.sh`                                       | Regenerates the two vendored-source JSON files             |

## Vendored sources

`cargo-sources.json` and `node-sources.json` are generated for the pinned tag
(`v2.9.4`) so the offline build works. Regenerate them after bumping the tag:

```bash
cd packaging/flathub
./generate-sources.sh          # needs python3 + git + network
```

- `cargo-sources.json` — `flatpak-cargo-generator.py` from `src-tauri/Cargo.lock`
  (path dependency `crates/aap-geo` and its deps are included in that lock file).
- `node-sources.json` — `flatpak-node-generator.py` from `package-lock.json`.

## Validate and test-build

```bash
flatpak install flathub org.flatpak.Builder org.gnome.Platform//51 org.gnome.Sdk//51 \
  org.freedesktop.Sdk.Extension.rust-stable org.freedesktop.Sdk.Extension.node22

flatpak run org.flatpak.Builder --force-clean --sandbox \
  --repo=repo --install-deps-from=flathub --ccache builddir \
  io.github.Lambdasz.Aerial-Analytics-Platform.yml

flatpak build-bundle repo aerial-analytics-platform.flatpak \
  io.github.Lambdasz.Aerial-Analytics-Platform

flatpak --user run io.github.Lambdasz.Aerial-Analytics-Platform
```

Then test the real app: import photos from Pictures and from a card, open the map
(tiles load), export a report to Downloads, quit, restart and check the data
persisted.

## Submitting

1. Bump the `tag` / `commit` in the manifest and the `<release>` in the metainfo.
2. Regenerate the vendored sources (`./generate-sources.sh`).
3. Fork `flathub/flathub` and make a PR branch.
4. Copy every file in this directory except `README.md` and `generate-sources.sh`
   into the fork root, then push the branch. Flathub builds on a PR to
   `new-pr`; add `cargo-sources.json` and `node-sources.json` to the PR.

## Notes

- The app ships without analysis plugins. Users install plugin `.zip` files from the
  Plugin Manager into the app data folder; a plugin that needs model weights
  downloads them there on request.
- `--no-bundle` stops `tauri build` from producing deb/rpm/AppImage; Flatpak only
  needs the binary.
- `HUSKY=0` stops `npm ci` from installing the git hooks during the build.
