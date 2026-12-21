#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Measure horizontal table rules on rasterized, text-independent PDF proofs."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess

# Page, SHA-256, public source. Never fetch documents in a normal build.
REFERENCES = {
    "gazette-two": (1, "f1ddbe4f3ee29ba99693b262aa63fe37f2d2bfff5acae7c81e5cf564118a3557",
                    "https://www.kanpo.go.jp/20261221/20261221h01853/pdf/20261221h018530002.pdf"),
    "continuous": (2, "5175c87987c6d65da89d23555978ab4cbb993b971073b4d9cbfca39bc51325bf",
                   "https://www.mhlw.go.jp/content/001399501.pdf"),
}


# First table rule locations, fractions of page dimensions at 1800 px.
# Remeasure using --reference when updating these fixtures.
BASELINES = {
    "gazette-two": dict(top=.082222, divider=.286111, bottom=.489444,
                        left=.077044, right=.697327, upper_share=.500682),
    "continuous": dict(top=.090556, divider=.508333, bottom=.925556,
                       left=.127258, right=.813826, upper_share=.500333),
}


def measure(path, page):
    pixels = subprocess.check_output([
        "pdftoppm", "-f", str(page), "-singlefile", "-scale-to", "1800", "-gray", str(path.resolve())
    ])
    magic, dimensions, maximum, data = pixels.split(b"\n", 3)
    width, height = map(int, dimensions.split())
    if magic != b"P5" or maximum != b"255" or len(data) != width * height:
        raise ValueError("unexpected pdftoppm output")
    # Long dark runs, excluding running heads and full-width page separators.
    rules = []
    for y in range(height):
        row = data[y * width:(y + 1) * width]
        for m in re.finditer(rb"[\x00-\xbf]+", row):
            if not 0.22 * width < len(m[0]) < 0.81 * width:
                continue
            if rules and y - rules[-1][0] <= 2:
                continue
            rules.append((y, m.start(), m.end()))
    # First table on the page. The two edges and central rule should
    # terminate at approximately the same coordinates.
    for i, (top, left, right) in enumerate(rules):
        aligned = [y for y, l, r in rules[i:] if abs(left-l) + abs(right-r) < width * .02]
        if len(aligned) >= 3 and aligned[2] - top > .2 * height:
            _, mid, bottom = aligned[:3]
            return dict(top=top/height, divider=mid/height, bottom=bottom/height,
                        left=left/width, right=right/width,
                        upper_share=(mid-top)/(bottom-top))
    raise ValueError(f"No three aligned table rules on {path} page {page}: {rules}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile", choices=REFERENCES)
    parser.add_argument("--reference", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    page, digest, url = REFERENCES[args.profile]
    ref = BASELINES[args.profile]
    if args.reference:
        if hashlib.sha256(args.reference.read_bytes()).hexdigest() != digest:
            parser.error("reference checksum mismatch for " + url)
        ref = measure(args.reference, page)
    proof = measure(args.candidate, 1)
    delta = {k: round((proof[k]-v)*100, 3) for k, v in ref.items()}
    # Text length determines the left edge. Report it without gating it.
    limits = dict(top=1, divider=1, bottom=1, right=2, upper_share=.5)
    failures = [k for k, limit in limits.items() if abs(delta[k]) > limit]
    print(json.dumps(dict(source=url, page=page, reference=ref, candidate=proof,
                          delta_pp=delta, limits_pp=limits, failures=failures), indent=2))
    return int(bool(failures))


if __name__ == "__main__":
    raise SystemExit(main())
