#!/usr/bin/env bash
# SPDX-License-Identifier: MIT OR Apache-2.0
# Checks release binaries for leaked build-machine paths (e.g., $HOME, /Users/<name>/,
# C:\Users\<name>\, or .cargo/registry/src) that rustc --remap-path-prefix cannot rewrite.
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "usage: $0 <binary>..." >&2
  exit 2
fi

CHECK_HOME="${HOME:-}" CHECK_CARGO_HOME="${CARGO_HOME:-}" exec python3 -I - "$@" <<'PY'
import os, re, sys

home = os.environ.get("CHECK_HOME", "")
cargo_home = os.environ.get("CHECK_CARGO_HOME", "")

patterns = [
    (rb"/Users/[A-Za-z0-9._ -]+/", "/Users/<name>/"),
    (rb"C:\\Users\\[A-Za-z0-9._ -]+\\", r"C:\Users\<name>\ "),
    (rb"\.cargo/registry/src", ".cargo/registry/src"),
]
if len(home) > 1 and home != "/":
    patterns.append((re.escape(home.encode()), "$HOME"))
if len(cargo_home) > 1 and cargo_home != "/":
    patterns.append((re.escape((cargo_home.rstrip("/") + "/registry/src").encode()), "$CARGO_HOME/registry/src"))

compiled = [(re.compile(p), label) for p, label in patterns]
CHUNK, KEEP = 64 << 20, 256
found = 0

for path in sys.argv[1:]:
    if not os.path.isfile(path):
        print(f"check-binary-paths: {path}: not found", file=sys.stderr)
        sys.exit(2)
    with open(path, "rb") as fh:
        tail, base = b"", 0
        while True:
            block = fh.read(CHUNK)
            if not block:
                break
            data = tail + block
            data_base = base - len(tail)
            for rx, label in compiled:
                for m in rx.finditer(data):
                    if m.end() > len(tail) or not tail:
                        found += 1
                        a = max(0, m.start() - 30)
                        b = min(len(data), m.end() + 30)
                        ctx = data[a:b].decode("latin-1").replace("\0", "\\0")
                        print(f"{path}: offset {data_base + m.start()} ({label}): ...{ctx}...", file=sys.stderr)
            tail, base = data[-KEEP:], base + len(block)

if found:
    print(f"check-binary-paths: found {found} leaked path(s)", file=sys.stderr)
    sys.exit(1)
print("check-binary-paths: none found")
PY
