# User Guide source

`build.py` produces `../Aerial-Analytics-Platform-User-Guide.pdf` with ReportLab, in the house style
of the printed manual (A4, navy and rust, Noto Serif and Lato, numbered figures and running heads).

## Rebuild

```sh
python3 -m venv /tmp/aap-guide-venv
/tmp/aap-guide-venv/bin/pip install reportlab pillow
/tmp/aap-guide-venv/bin/python docs/user-guide/source/build.py <shots-dir> <cover-image> <output.pdf>
```

- `<shots-dir>` holds the screenshots named in `build.py` (`03_project_overview.png`,
  `10_plugin_manager.png`, …), taken at 1536×960 from the running application.
- `<cover-image>` is the cover photograph.
- The build needs the Noto Serif, Noto Sans Display, Lato and DejaVu Sans Mono fonts.

## Current state

The committed PDF is edition 1.5 (version 2.12.11), in the English interface and the light theme
throughout. It covers the batch Run Plugin dialog, background tasks, areas of interest, plots
and the export preview. Drone profiles and plot promotion still have no section of their own.

## Taking the screenshots

The screenshot set is not in the repository. It was taken headless, with no screen or clicks
from a person:

- `Xvfb :99 -screen 0 1536x960x24`, then `npx vite --port 1420` and the debug build of the app
  with `DISPLAY=:99`.
- Point `XDG_DATA_HOME`, `XDG_CONFIG_HOME` and `XDG_CACHE_HOME` at a scratch folder, so the app
  starts with an empty database and never touches your own data.
- Run the app inside `dbus-run-session` with its own `xdg-desktop-portal` and
  `xdg-desktop-portal-gtk`, so the file dialogs open on `:99` and not on your desktop.
- Xvfb has no window manager, so size the app window yourself (python-xlib
  `window.configure(x=0, y=0, width=1536, height=960)`). The GTK file dialog only takes key
  presses after `set_input_focus` on its window; the simplest way to reach the photo folder is a
  bookmark line (`file:///path/to/photos photos`) in `$XDG_CONFIG_HOME/gtk-3.0/bookmarks`, then
  click it in the dialog's sidebar and press Select.
- Drive the app with XTEST input (for example python-xlib) and capture with
  `import -display :99 -window root <name>.png`.
- The photographs are six JPEGs from the OpenDroneMap `odm_data_aukerman` dataset
  (DSC00229–DSC00235, without DSC00231). `m4_result.png` is composed from DSC00235 and the
  vegetation mask the RGB plugin wrote for it (ExG, threshold 0.10).

The figure names in `build.py` are the list of files the build expects. Figures with numbered
markers or crops use pixel positions in the 1536×960 shots, so check them when the layout changes.
