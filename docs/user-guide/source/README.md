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
  `10_plugin_manager.png`, …), taken at 1200×800 from the running application.
- `<cover-image>` is the cover photograph.
- The build needs the Noto Serif, Noto Sans Display, Lato and DejaVu Sans Mono fonts.

## Current state

The committed PDF is edition 1.3. This source already carries the edition 1.4 text changes: the
cover series line, the current commit in the imprint, the GPL-3.0 licence and the sections for
drone profiles, background tasks, plot promotion and the export preview.

The screenshot set is not in the repository. Edition 1.4 cannot be rebuilt until the shots are
taken from the running app with realistic data; the figure names in `build.py` are the list of
files the build expects.
