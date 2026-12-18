# Privacy

Aerial Analytics Platform is a desktop app that works on your own computer. It has no account, no
server of its own, no telemetry and no analytics: your photos, results and settings stay on your
machine unless you choose to share something yourself.

## What the app stores, and where

Everything is kept in the operating system's app-data directory, not in the folder you imported
from:

| Data                                    | Default location                | Override           |
| --------------------------------------- | ------------------------------- | ------------------ |
| SQLite database                         | `<app-data-dir>/aerial.db`      | `AAP_DB_PATH`      |
| Imported images (copied from originals) | `<app-data-dir>/library/`       | `AAP_LIBRARY_ROOT` |
| Map Explorer files (orthos, photos)     | `<app-data-dir>/map_storage/`   | `AAP_STORAGE_DIR`  |
| Plugin run outputs (masks, overlays)    | `<app-data-dir>/plugin_runs/`   | none               |
| Installed plugins and their settings    | `<app-data-dir>/plugins/`       | none               |
| Downloaded plugin model files           | `<app-data-dir>/plugin_assets/` | none               |

`<app-data-dir>` is:

- Linux: `~/.local/share/com.lambdasz.aerial-analytics-platform/`
- Linux (Flatpak): under `~/.var/app/io.github.Lambdasz.Aerial-Analytics-Platform/`
- Windows: `%APPDATA%\com.lambdasz.aerial-analytics-platform\`
- macOS: `~/Library/Application Support/com.lambdasz.aerial-analytics-platform/`

Imported photos are copied into the library; the originals are only read, never changed. Dashboard
exports go to the path you pick in the Save As dialog, or to your Downloads folder. Plugin run
folders that no saved result uses are removed after 7 days by default (30 days or never can be
chosen under **Run Storage** in the Plugin Manager). Removed files go to a `.trash` folder in the
library first and are purged after 30 days.

The Flatpak from Flathub has direct access only to your Downloads folder (for exports). Photos in
any other folder, including removable drives, are opened through the system file dialog, which gives
the app access to just the files you pick.

## Network connections

The app connects to the internet only for:

- **Map tiles** in the Map Explorer, from OpenStreetMap and Esri (ArcGIS World Imagery and World
  Street Map). Like any web map, these servers see your IP address and which map area is loaded.
- **Plugin model files**, which a plugin lists in its `plugin.yaml` (for example on Hugging Face or
  GitHub Releases). They are downloaded only after you confirm the download in the Plugin Manager.

The app itself never uploads your photos or analysis results.

## Sharing you start yourself

- **Drone metadata profiles:** the app builds a request you copy and paste into an LLM of your
  choice. Position, serial-number and owner tags are replaced by `<redacted>` before you copy it.
  Sharing a finished profile opens a GitHub issue form in your browser; nothing is sent until you
  submit it there.
- **Plugins** you install from `.zip` files run on your computer with the same access as the app.
  Install plugins only from sources you trust.

## Removing your data

Uninstalling the app does not always remove its data. Delete `<app-data-dir>` to remove
everything. For the Flatpak:

```bash
flatpak uninstall --delete-data io.github.Lambdasz.Aerial-Analytics-Platform
```

## Questions

Open an issue on [GitHub](https://github.com/Lambdasz/Aerial-Analytics-Platform/issues). Security
problems go through [SECURITY.md](SECURITY.md).
