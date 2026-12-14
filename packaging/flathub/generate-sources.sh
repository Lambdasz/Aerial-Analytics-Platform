#!/usr/bin/env bash
# Regenerates the two offline dependency source files Flathub needs.
# Run from this directory after bumping the pinned tag in the manifest.
set -euo pipefail
cd "$(dirname "$0")"

repo_root="$(cd ../.. && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

git clone --depth=1 https://github.com/flatpak/flatpak-builder-tools.git "$work/tools"
python3 -m venv "$work/venv"
"$work/venv/bin/pip" install -q aiohttp tomlkit "$work/tools/node"

python3 "$work/tools/cargo/flatpak-cargo-generator.py" \
  "$repo_root/src-tauri/Cargo.lock" -o cargo-sources.json

"$work/venv/bin/flatpak-node-generator" npm \
  "$repo_root/package-lock.json" -o node-sources.json

echo "Wrote $(pwd)/cargo-sources.json and $(pwd)/node-sources.json"
