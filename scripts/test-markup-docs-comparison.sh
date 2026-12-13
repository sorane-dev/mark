#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
set -euo pipefail

cd "$(dirname "$0")/.."
docs_cli=${SORANE_DOCS_BIN:?Set SORANE_DOCS_BIN to the soraneDocs CLI executable}
sites_cli=${SORANE_MARKUP_BIN:?Set SORANE_MARKUP_BIN to the sorane-render executable}
fixtures="$PWD/tests/fixtures/compatibility"
output=${1:?Specify a directory for the comparison images and HTML}
mkdir -p "$output"
output=$(cd "$output" && pwd)
for name in packet boxes unicode-boxes ascii-junctions japanese; do
  "$docs_cli" --export png --out-dir "$output" --width 1000 "$fixtures/$name.md"
  "$sites_cli" "$fixtures/$name.md" > "$output/$name.sites.html"
  test -s "$output/$name-01.png"
  test -s "$output/$name.sites.html"
done
printf 'Generated Docs PNG and Sites HTML for packet, boxes, unicode-boxes, ascii-junctions and japanese in %s\n' "$output"
