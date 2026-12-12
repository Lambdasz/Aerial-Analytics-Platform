#!/bin/sh
set -eu

# Runs offline at install time inside org.gnome.Platform. The release .deb is a
# plain FHS tree built by `tauri build`; only usr/bin/aerial-analytics-platform
# is kept, at the fixed path the wrapper runs. The desktop file, icon and
# metainfo come from the manifest at build time, not from this payload.

extra_root="${EXTRA_ROOT:-/app/extra}"
cd "$extra_root"

[ -f aerial-analytics-platform.deb ] || { echo "missing extra-data: aerial-analytics-platform.deb" >&2; exit 1; }

rm -rf stage aerial-analytics-platform
mkdir stage
# The runtime has no ar/dpkg; bsdtar reads the .deb ar container directly.
# --no-same-owner: system installs run this as root with capabilities dropped.
bsdtar -xOf aerial-analytics-platform.deb 'data.tar*' | bsdtar --no-same-owner -xf - -C stage
[ -f stage/usr/bin/aerial-analytics-platform ] || { echo "binary not found in .deb" >&2; exit 1; }
mv stage/usr/bin/aerial-analytics-platform aerial-analytics-platform
rm -rf stage aerial-analytics-platform.deb
chmod +x aerial-analytics-platform
