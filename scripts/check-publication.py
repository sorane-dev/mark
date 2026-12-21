#!/usr/bin/env python3
"""Check final Markdown, HTML, SVG, or PDF for known private values."""

import argparse
import base64
import html
from html.parser import HTMLParser
from pathlib import Path
import re
import subprocess
import sys
import unicodedata
from urllib.parse import unquote, unquote_to_bytes

SVG_DATA_URL = re.compile(
    r'data:image/svg\+xml(?P<params>(?:;[^;,\s"\'<>]+)*),(?P<data>[^\s"\'<>()]+)',
    re.IGNORECASE,
)


class TextNodes(HTMLParser):
    def __init__(self, markup):
        super().__init__(convert_charrefs=True)
        self.nodes = []
        self.feed(markup)
        self.close()

    def handle_data(self, data):
        self.nodes.append(data)


def normalize(text):
    return unicodedata.normalize("NFC", text)


def markup_surfaces(text):
    yield text
    decoded = html.unescape(text)
    yield decoded
    yield unquote(decoded)
    yield "".join(TextNodes(text).nodes)
    for match in SVG_DATA_URL.finditer(decoded):
        payload = unquote_to_bytes(match["data"])
        if "base64" in match["params"].lower().split(";"):
            payload = base64.b64decode(payload, validate=True)
        svg = payload.decode("utf-8")
        yield html.unescape(svg)
        yield "".join(TextNodes(svg).nodes)


def pdf_command(*args):
    result = subprocess.run(args, capture_output=True, check=False)
    if result.returncode:
        raise ValueError(f"{args[0]} could not inspect this PDF")
    return result.stdout.decode("utf-8")


def surfaces(path):
    suffix = path.suffix.lower()
    if suffix in (".md", ".markdown", ".html", ".htm", ".svg"):
        yield from markup_surfaces(path.read_text(encoding="utf-8-sig"))
    elif suffix == ".pdf":
        text = pdf_command("pdftotext", "-enc", "UTF-8", str(path), "-")
        yield text
        yield unquote(pdf_command("pdfinfo", "-url", str(path)))
        yield pdf_command("pdfinfo", str(path))
        yield pdf_command("pdfinfo", "-meta", str(path))
        yield "".join(text.split())
    else:
        raise ValueError("expected a Markdown, HTML, SVG, or PDF file")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--deny-file", required=True, type=Path, help="UTF-8 file with one private literal per line")
    parser.add_argument("artifacts", type=Path, nargs="+")
    args = parser.parse_args()
    try:
        values = [
            (number, normalize(value))
            for number, value in enumerate(args.deny_file.read_text(encoding="utf-8-sig").splitlines(), 1)
            if value.strip()
        ]
        if not values:
            raise ValueError("the deny file must contain at least one literal")
    except (OSError, ValueError):
        print("Could not read a nonempty UTF-8 deny file.", file=sys.stderr)
        return 2

    status = 0
    for path in args.artifacts:
        try:
            hits = set()
            is_pdf = path.suffix.lower() == ".pdf"
            for surface in surfaces(path.resolve()):
                text = normalize(surface)
                hits.update(
                    number for number, value in values
                    if value in text or (is_pdf and "".join(value.split()) in text)
                )
            if hits:
                lines = ", ".join(map(str, sorted(hits)))
                print(f"{path}: matched deny-file line(s) {lines}", file=sys.stderr)
                status = max(status, 1)
            else:
                print(f"{path}: passed")
        except (OSError, ValueError):
            print(f"{path}: could not complete the inspection", file=sys.stderr)
            status = 2
    return status


if __name__ == "__main__":
    sys.exit(main())
