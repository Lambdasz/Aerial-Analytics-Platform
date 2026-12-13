# FlatPark package

Draft of the [FlatPark](https://flatpark.org) package for Aerial Analytics Platform. FlatPark
repackages official release downloads (extra-data); it never builds the app from source. These files
become `registry/com.lambdasz.aerial-analytics-platform/` in a fork of
[flatpark/flatpark](https://github.com/flatpark/flatpark).

| File                                                  | Purpose                                                                 |
| ----------------------------------------------------- | ----------------------------------------------------------------------- |
| `flatpark.yml`                                        | FlatPark descriptor (catalog entry, update resolver, policy)            |
| `com.lambdasz.aerial-analytics-platform.yml`          | Flatpak manifest; the release `.deb` is extra-data                      |
| `apply_extra.sh`                                      | Unpacks the `.deb` at install time and keeps only the binary            |
| `aerial-analytics-platform-wrapper`                   | Launcher installed as `/app/bin/aerial-analytics-platform`              |
| `com.lambdasz.aerial-analytics-platform.desktop`      | Desktop entry                                                           |
| `com.lambdasz.aerial-analytics-platform.metainfo.xml` | AppStream metadata; the newest `<release>` is the pinned version        |
| `com.lambdasz.aerial-analytics-platform.png`          | 512×512 icon (copy of `src-tauri/icons/icon.png`)                       |
| `resolve-update.sh`                                   | Prints the latest release `.deb` as JSON for FlatPark's updater         |
| `screenshots/map-explorer.png`                        | Default AppStream screenshot                                            |
| `pin-release.sh`                                      | Local helper, **not** copied into the registry: pins the latest release |

## Steps to submit

1. Publish a release whose assets include the `.deb`: push a `v*` tag; `.github/workflows/linux-release.yml`
   builds the `.deb` and AppImage and attaches them.
2. Pin it: `./pin-release.sh` (fills `url`, `sha256`, `size` and the metainfo `<release>`).
3. Fork `flatpark/flatpark`, create branch `add/com.lambdasz.aerial-analytics-platform`, and copy every file
   above except `pin-release.sh` and this README into `registry/com.lambdasz.aerial-analytics-platform/`.
4. From the fork's root, validate and test-build:

   ```bash
   flatpak install flathub org.flatpak.Builder
   node scripts/read-descriptor.mjs registry/com.lambdasz.aerial-analytics-platform/flatpark.yml
   node scripts/audit-descriptor.mjs registry/com.lambdasz.aerial-analytics-platform/flatpark.yml
   ./scripts/check-apply-extra.sh com.lambdasz.aerial-analytics-platform
   FLATPARK_VERIFY_KEEP=1 ./scripts/publish.sh --verify com.lambdasz.aerial-analytics-platform
   flatpak --user run com.lambdasz.aerial-analytics-platform
   ```

5. Test the app for real: import photos from Pictures and from a card, open the map (tiles load),
   export a report to Downloads, quit, start again and check the data is still there.
6. Open the PR. Title: `feat(aerial-analytics-platform): add Aerial Analytics Platform, drone imagery analysis
(com.lambdasz.aerial-analytics-platform)`. Body sections: What, Packaging, Sandbox, Tested, Screenshots,
   Flathub, Prior requests. Say you are the app's developer.

## Status

Submitted as [flatpark/flatpark#2040](https://github.com/flatpark/flatpark/pull/2040) (fork branch
`add/com.lambdasz.aerial-analytics-platform` on `Lambdasz/flatpark`). The files here mirror that branch's
`registry/com.lambdasz.aerial-analytics-platform/`; change them in both places.

- The app ships without analysis plugins. Users install a plugin's `.zip` from the Plugin Manager
  (into the app's data folder), and a plugin with model weights downloads them there on request.
  Tree detection runs on ONNX Runtime without Python and was tested inside the Flatpak.
- `catalog.upstream_approved: true` is set, with a row in FlatPark's `docs/reference/upstream-approvals.md`
  citing the PR, so the metainfo bugtracker and help links point at this repo's issues.
- The default screenshot (`screenshots/map-explorer.png`, a PNG copy of
  `docs/images/screenshots/map-explorer.webp`, since AppStream takes PNG or JPEG only) is linked from
  this repo's `main` branch.
- After a release, `./pin-release.sh` pins it here; FlatPark's updater (`resolve-update.sh`) pins it in the
  registry once the package is merged. Do not change the release URL by hand: the `.deb` file name carries
  the version too.
