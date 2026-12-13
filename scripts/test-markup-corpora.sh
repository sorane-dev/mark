#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
set -euo pipefail

cd "$(dirname "$0")/.."
corpora=$(mktemp -d)
trap 'rm -rf "$corpora"' EXIT

fetch() {
  local name="$1" checksum="$2" url="$3"
  curl --fail --silent --show-error --location --retry 2 "$url" --output "$corpora/$name"
  printf '%s  %s\n' "$checksum" "$corpora/$name" | shasum -a 256 -c
}

fetch yaml.tar.gz 797af50e3f9321f9fd40f8457f8f12f56108c1580653456dca2064cd3c298a8a \
  https://codeload.github.com/yaml/yaml-test-suite/tar.gz/6ad3d2c62885d82fc349026c136ef560838fdf3d
fetch toml.tar.gz 0c911f284b19e80300e8905fd4bbb332729a41120b2da79ff206bf5c47809240 \
  https://codeload.github.com/toml-lang/toml-test/tar.gz/ce08da1ddb075d1c7596d663c7fcba9a2ae02c5c
fetch gfm-extensions.txt a2a45e98be9fca95f564f927265a0f63beea6cae5369d1cf4bde44caa51b2a3a \
  https://raw.githubusercontent.com/github/cmark-gfm/7fe8904ee31fa24b772ae565c4908b1394850de6/test/extensions.txt
fetch json.tar.gz 32ab2fb37cc26679dbd9164dbb7053bcef10134643d53cb0cef45de7680dcdcc \
  https://codeload.github.com/nst/JSONTestSuite/tar.gz/1ef36fa01286573e846ac449e8683f8833c5b26a

mkdir "$corpora/yaml" "$corpora/toml" "$corpora/json"
tar -xzf "$corpora/yaml.tar.gz" -C "$corpora/yaml" --strip-components=1
tar -xzf "$corpora/toml.tar.gz" -C "$corpora/toml" --strip-components=1
tar -xzf "$corpora/json.tar.gz" -C "$corpora/json" --strip-components=1
export SORANE_YAML_TEST_SUITE="$corpora/yaml"
export SORANE_TOML_TEST="$corpora/toml"
export SORANE_GFM_EXTENSIONS="$corpora/gfm-extensions.txt"
export SORANE_JSON_TEST_SUITE="$corpora/json/test_parsing"
cargo test --locked -p sorane-mark \
  --test metadata_corpus --test gfm_corpus --test structured_preview -- --ignored --nocapture
