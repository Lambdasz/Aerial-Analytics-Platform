# Technical Reference

`Aerial-Analytics-Platform-Technical-Reference.pdf` is the printable technical reference. The
diagrams cover analyst use cases, plugin execution across process boundaries, and the path from
imported imagery to published results and reporting.

The current file is edition 1.0 (December 2026). Its imprint names the commit it describes; rebuild
the PDF after a change that alters the architecture, the dependency set or the module status.

## Rebuild

The ReportLab source is kept in [`source/`](source/), including the house-style library and Python modules. From the repository root, run:

```sh
python3 -m venv /tmp/aap-docs-venv
/tmp/aap-docs-venv/bin/pip install reportlab pillow
/tmp/aap-docs-venv/bin/python docs/technical/source/build.py
```

The build expects the Noto Serif, Lato and DejaVu fonts installed at the Debian/Ubuntu paths configured in `source/manual_kit.py`. It reads the cover image from `docs/images/screenshots/dashboard.webp` and writes the PDF into this directory.
