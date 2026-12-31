#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
set -euo pipefail

output=${1:?Usage: wasm/build.sh OUTPUT_DIRECTORY [CARGO_TARGET_DIRECTORY]}
crate=$(cd "$(dirname "$0")/.." && pwd)
target=${2:-${CARGO_TARGET_DIR:-"$crate/target"}}
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

build_module() {
  local module=$1 features=$2
  cargo build --locked --manifest-path "$crate/Cargo.toml" -p sorane-mark \
    --target-dir "$target" --target wasm32-unknown-unknown --profile wasm-release --lib \
    --no-default-features --features "$features"
  wasm-bindgen --target web --out-dir "$scratch/$module" \
    "$target/wasm32-unknown-unknown/wasm-release/sorane_mark.wasm"
  if command -v wasm-opt >/dev/null 2>&1; then
    wasm-opt -Oz --enable-bulk-memory --enable-sign-ext --enable-mutable-globals --enable-nontrapping-float-to-int \
      "$scratch/$module/sorane_mark_bg.wasm" -o "$scratch/$module/sorane_mark_bg.wasm"
  fi
}

build_module core wasm
build_module lite wasm-lite
for module in diagrams maps plantuml specifications browser-mockups calendars canvases rdf terminals references grammars; do
  build_module "$module" "wasm-fences,$module"
done

mkdir -p "$scratch/themes"
cp "$crate/assets/themes/light.yaml" "$crate/assets/themes/dark.yaml" \
  "$crate/assets/themes/dads.yaml" "$crate/assets/themes/carbon.yaml" \
  "$scratch/themes/"
cp "$crate/wasm/loader.mjs" "$crate/wasm/loader.d.mts" \
  "$crate/wasm/lite.mjs" "$crate/wasm/lite.d.mts" \
  "$crate/wasm/element.mjs" "$crate/wasm/element.d.mts" \
  "$crate/wasm/README.md" \
  "$crate/LICENSE-APACHE" "$crate/LICENSE-MIT" "$scratch/"
node "$crate/wasm/emit-manifest.mjs" "$scratch"
cat "$crate/assets/sorane-mark.css" "$crate/assets/sorane-mark-stix-print.css" > "$scratch/sorane-mark.css"
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$crate/Cargo.toml" | head -n 1)
cat > "$scratch/package.json" <<EOF
{
  "name": "@sorane/mark",
  "version": "${version:-1.4.0}",
  "description": "WebAssembly Markdown renderer with Sorane extensions and split diagram modules",
  "homepage": "https://sorane.dev",
  "repository": {
    "type": "git",
    "url": "https://github.com/sorane-dev/mark.git"
  },
  "keywords": [
    "markdown",
    "wasm",
    "web-components",
    "mermaid",
    "plantuml",
    "diagrams",
    "mathml"
  ],
  "license": "MIT OR Apache-2.0",
  "type": "module",
  "sideEffects": false,
  "main": "./loader.mjs",
  "types": "./loader.d.mts",
  "files": [
    "loader.mjs",
    "loader.d.mts",
    "lite.mjs",
    "lite.d.mts",
    "element.mjs",
    "element.d.mts",
    "manifest.json",
    "SHA256SUMS.txt",
    "sorane-mark.css",
    "themes/",
    "README.md",
    "LICENSE-APACHE",
    "LICENSE-MIT",
    "core/",
    "lite/",
    "diagrams/",
    "maps/",
    "plantuml/",
    "specifications/",
    "browser-mockups/",
    "calendars/",
    "canvases/",
    "rdf/",
    "terminals/",
    "references/",
    "grammars/"
  ],
  "exports": {
    ".": {
      "types": "./loader.d.mts",
      "import": "./loader.mjs"
    },
    "./loader": {
      "types": "./loader.d.mts",
      "import": "./loader.mjs"
    },
    "./lite": {
      "types": "./lite.d.mts",
      "import": "./lite.mjs"
    },
    "./element": {
      "types": "./element.d.mts",
      "import": "./element.mjs"
    },
    "./manifest.json": "./manifest.json",
    "./css": "./sorane-mark.css",
    "./themes/*": "./themes/*"
  }
}
EOF
mkdir -p "$output"
cp -R "$scratch/." "$output/"
