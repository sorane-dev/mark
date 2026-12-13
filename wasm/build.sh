#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
set -euo pipefail

output=${1:?Usage: wasm/build.sh OUTPUT_DIRECTORY [CARGO_TARGET_DIRECTORY]}
crate=$(cd "$(dirname "$0")/.." && pwd)
if [ -f "$crate/../Cargo.toml" ]; then
  default_target="$crate/../target"
else
  default_target="$crate/target"
fi
target=${2:-${CARGO_TARGET_DIR:-"$default_target"}}
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

build_module() {
  local module=$1 features=$2
  cargo build --locked --manifest-path "$crate/Cargo.toml" -p sorane-markup \
    --target-dir "$target" --target wasm32-unknown-unknown --release --lib \
    --no-default-features --features "$features"
  wasm-bindgen --target web --out-dir "$scratch/$module" \
    "$target/wasm32-unknown-unknown/release/sorane_markup.wasm"
}

build_module core wasm
for module in diagrams maps plantuml specifications browser-mockups calendars canvases rdf terminals references grammars; do
  build_module "$module" "wasm-fences,$module"
done

cp "$crate/wasm/loader.mjs" "$crate/wasm/loader.d.mts" \
  "$crate/LICENSE-APACHE" "$crate/LICENSE-MIT" "$scratch/"
printf '%s\n' '{"type":"module"}' > "$scratch/package.json"
mkdir -p "$output"
cp -R "$scratch/." "$output/"
