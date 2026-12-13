#!/usr/bin/env bash
# Pins the manifest and metainfo to the latest GitHub release's .deb (for the
# first FlatPark submission; afterwards FlatPark's updater does this itself).
# Not part of the FlatPark package: do not copy it into registry/.
set -euo pipefail
cd "$(dirname "$0")"

id="com.lambdasz.aerial-analytics-platform"
json="$(./resolve-update.sh)"
version="$(jq -r .version <<<"$json")"
date="$(jq -r .releaseDate <<<"$json")"
url="$(jq -r '.sources[0].url' <<<"$json")"

tmp="$(mktemp)"
trap 'rm -f "$tmp"' EXIT
curl -fsSL -o "$tmp" "$url"
sha="$(sha256sum "$tmp" | cut -d' ' -f1)"
size="$(stat -c %s "$tmp")"

sed -i -E \
  -e "s#^( +url: ).*#\1$url#" \
  -e "s#^( +sha256: ).*#\1$sha#" \
  -e "s#^( +size: ).*#\1$size#" \
  -e "/Placeholder until a release/d" \
  "$id.yml"
sed -i -E "s#<release version=\"[^\"]*\" date=\"[^\"]*\"#<release version=\"$version\" date=\"$date\"#" \
  "$id.metainfo.xml"
echo "pinned $version ($date): $size bytes, sha256 $sha"
