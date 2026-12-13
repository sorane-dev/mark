#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
set -euo pipefail

cd "$(dirname "$0")/.."
corpus=$(mktemp)
trap 'rm -f "$corpus"' EXIT
curl --fail --silent --show-error --location --retry 2 \
  https://spec.commonmark.org/0.31.2/spec.json --output "$corpus"
printf '%s  %s\n' d431b29d97b6f73e69d547109cf5081578fac931e72afe95639ebe766c1b2a20 "$corpus" | shasum -a 256 -c
SORANE_COMMONMARK_SPEC="$corpus" cargo test --locked \
  -p sorane-mark --test commonmark -- --ignored --nocapture
