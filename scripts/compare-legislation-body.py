#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Reflow a Japanese bill and compare its PDF columns with the printed source."""
import argparse
import hashlib
import html
import json
import subprocess
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASELINE = ROOT / "tests/fixtures/typesetting/bill-body.json"
CSS = ROOT / "assets/jp-diet-bill.css"
SOURCE = "https://www.mhlw.go.jp/content/001399498.pdf"
DIGEST = "0a0723dbb63dcc3126b9958efd54755523ad786d99882f221dbb0ba0d71853cd"

# Editorial grouping for this particular PDF. The numbers are the source
# columns to JOIN, never instructions to wrap a candidate line or page.
GROUPS = [
    ("heading", 1), ("article", 2), ("change", 3), ("change", 2),
    ("change", 1), ("change", 2), ("change", 1), ("change", 2),
    ("subhead", 1), ("quoted", 3), ("change", 1), ("article", 1),
    ("change", 2), ("supplement", 1), ("caption", 1), ("article", 2),
    ("caption", 1), ("article", 2), ("item", 2), ("item", 2),
    ("article", 1), ("item", 2), ("caption", 1), ("article", 1),
    ("change", 1), ("change", 1), ("change", 1), ("change", 1),
    ("reason", 1), ("body", 2),
]


LABOUR_SOURCE = "https://www.mhlw.go.jp/content/001438883.pdf"
LABOUR_DIGEST = "8dffd1b67a7cd4ca0eabcd1d473fd95d3f844c29345457eebb48abb530b12b73"
# Continuous excerpt from the first line of p.2 through the first
# three columns of p.4, then the separate statement of reasons on p.29.
LABOUR_GROUPS = [
    ("continued", 2), ("change", 1), ("change", 2), ("change", 2),
    ("chapter", 1), ("quoted-long", 4), ("quoted-item", 2),
    ("quoted-item", 2), ("quoted-item", 2), ("article", 2),
    ("change", 3), ("change", 1), ("change", 1), ("change", 4),
    ("reason", 1), ("body", 5),
]


def pdf_lines(path, reference=False):
    """Collect words in reading order regardless of PDF object order."""
    raw = subprocess.check_output(["pdftotext", "-bbox", str(path.resolve()), "-"])
    pages = []
    for page in ET.fromstring(raw).iterfind(".//{*}page"):
        columns = {}
        for word in page.iterfind(".//{*}word"):
            x = float(word.get("xMin"))
            if reference and not 80 < x < 530:  # alternating folios
                continue
            text = "".join((word.text or "").split())
            if not text:
                continue
            top, bottom = float(word.get("yMin")), float(word.get("yMax"))
            # Poppler gives the vertical CID font in this reference an origin
            # at the column axis, one em before the cell. Our embedded fonts
            # produce ordinary boxes. Compare both in physical page points.
            if reference:
                top += 14.03
                bottom += 14.03
            else:
                x = (x + float(word.get("xMax"))) / 2
            columns.setdefault(round(x), []).append((top, bottom, text, x))
        lines = []
        for key in sorted(columns, reverse=True):
            words = sorted(columns[key])
            text = "".join(w[2] for w in words)
            lines.append((text, words[0][3], words[0][0], words[-1][1]))
        pages.append(lines)
    return pages


def ink_boxes(path, pages, numbers=None):
    boxes = []
    for number, lines in zip(numbers or range(1, len(pages)+1), pages):
        pgm = subprocess.check_output([
            "pdftoppm", "-r", "144", "-gray", "-singlefile", "-f", str(number),
            str(path.resolve())])
        magic, dims, peak, pixels = pgm.split(b"\n", 3)
        width, height = map(int, dims.split())
        if magic != b"P5" or peak != b"255" or len(pixels) != width * height:
            raise ValueError("invalid graymap")
        for _, x, _, _ in lines:
            # 24pt strip around each reference axis, within the 34pt pitch.
            lo, hi = round(2*x)-24, round(2*x)+24
            rows = [y for y in range(height) if min(pixels[y*width+lo:y*width+hi]) < 160]
            if not rows:
                raise ValueError(f"no ink on page {number} at {x}pt")
            boxes.append((rows[0]/2, rows[-1]/2))
    return boxes


def import_pdf(path, labour=False):
    digest = LABOUR_DIGEST if labour else DIGEST
    if hashlib.sha256(path.read_bytes()).hexdigest() != digest:
        raise ValueError("wrong reference PDF, expected " + (LABOUR_SOURCE if labour else SOURCE))
    pages = pdf_lines(path, reference=True)
    if labour:
        pages = [pages[1], pages[2], pages[3][:3], pages[28]]
    expected = [13, 13, 3, 6] if labour else [13, 13, 13, 3, 3]
    if [len(p) for p in pages] != expected:
        raise ValueError("unexpected source columns, check Poppler and PDF fonts")
    lines = [line[0] for page in pages for line in page]
    paragraphs = []
    pos = 0
    for role, n in (LABOUR_GROUPS if labour else GROUPS):
        text = "".join(lines[pos:pos+n])
        pos += n
        # Reinsert the full-width blank after article/item labels and
        # between widely set heading characters, absent from extracted text.
        index = {"item": 1, "article": 3, "quoted": 3, "reason": 1, "supplement": 1,
                 "chapter": 3, "quoted-long": 7, "quoted-item": 1}.get(role)
        if index:
            text = text[:index] + "　" + text[index:]
        paragraphs.append([role, text])
    if pos != len(lines):
        raise ValueError("incomplete paragraph map")
    return {"paragraphs": paragraphs,
            "pages": [[[len(text), round(x, 3), round(y, 3), round(end, 3)]
                       for text, x, y, end in page] for page in pages]}


def masked(data):
    # Only line-breaking classes are needed in offline CI.
    keep = "　、。「」（）っ２３４―・『』"
    return {"paragraphs": [[role, "".join(c if c in keep else "字" for c in text)]
                           for role, text in data["paragraphs"]], "pages": data["pages"]}


def document(paragraphs, embed_css=True):
    style = f"<style>{CSS.read_text(encoding='utf-8')}</style>" if embed_css else ""
    body = "\n".join(f'<p class="{html.escape(role)}">{html.escape(text)}</p>'
                     for role, text in paragraphs)
    return ('<!doctype html><html lang="ja"><meta charset="utf-8"><title>組版照合用</title>'
             + style + '<body>\n' + body + '\n</body></html>\n')


def compare(data, pages, labour=False):
    expected = data["pages"]
    source = "".join(text for _, text in data["paragraphs"]).replace("　", "")
    actual = "".join(line[0] for page in pages for line in page)
    failures = []
    if actual != source:
        failures.append("text")
    if len(expected) != len(pages):
        failures.append("page_count")
    errors = dict(axis=[], pitch=[], start=[], end=[], mean_advance=[])
    details = []
    for number, (ref, page) in enumerate(zip(expected, pages), 1):
        lengths = [len(line[0]) for line in page]
        expected_lengths = [line[0] for line in ref]
        details.append(dict(page=number, reference=expected_lengths, candidate=lengths))
        if expected_lengths != lengths:
            failures.append(f"page_{number}_line_breaks")
            continue
        for i, ((n, x, top, bottom), (_, cx, start, end)) in enumerate(zip(ref, page)):
            errors["axis"].append(abs(x - cx))
            errors["start"].append(abs(top - start))
            errors["end"].append(abs(bottom - end))
            if i:
                errors["pitch"].append(abs((ref[i-1][1] - x) - (page[i-1][1] - cx)))
            if n > 1:
                errors["mean_advance"].append(abs((bottom - top) - (end - start)) / (n - 1))
    limits = dict(axis=.60 if labour else .25, pitch=.25, start=.5, end=.5, mean_advance=.25)
    maxima = {name: max(values, default=None) for name, values in errors.items()}
    for name, maximum in maxima.items():
        if maximum is None or maximum > limits[name]:
            failures.append(name)
    return dict(source=LABOUR_SOURCE if labour else SOURCE, nonspace_characters=len(actual),
                lines_per_page=[len(p) for p in pages],
                characters_per_page=[sum(len(line[0]) for line in p) for p in pages],
                max_error_pt={k: round(v, 4) if v is not None else None for k, v in maxima.items()},
                limits_pt=limits, failures=failures, line_lengths=details)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--font", required=True)
    parser.add_argument("--labour", action="store_true", help="check the second bill excerpt")
    parser.add_argument("--reference", type=Path, help="use the original bill instead of masked text")
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/sorane-typeset")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    fixture = BASELINE.with_name("labour-body.json") if args.labour else BASELINE
    baseline = json.loads(fixture.read_text(encoding="utf-8"))
    data = import_pdf(args.reference, args.labour) if args.reference else baseline
    if masked(data)["paragraphs"] != baseline["paragraphs"]:
        parser.error("source or punctuation differs from the reference fixture")
    args.output.mkdir(parents=True, exist_ok=True)
    name = fixture.stem + ("" if args.reference else "-masked")
    manuscript = args.output / (name + ".html")
    pdf = args.output / (name + ".pdf")
    manuscript.write_text(document(data["paragraphs"]), encoding="utf-8")
    # The editable proof embeds CSS; exercise the actual named profile on plain HTML.
    plain = document(data["paragraphs"], embed_css=False)
    subprocess.run([args.binary, "--from", "html", "--profile", "jp-diet-bill",
                    "--font-regular", args.font, "-", "-o", pdf],
                   input=plain.encode(),
                   check=True)
    report = compare(data, pdf_lines(pdf), args.labour)
    if args.labour:
        report["reference_pages"] = [2, 3, 4, 29]
    report["masked"] = not args.reference
    report["font"] = Path(args.font).name
    if args.reference and not report["failures"]:
        ref_ink = ink_boxes(args.reference, data["pages"], report.get("reference_pages"))
        actual_ink = ink_boxes(pdf, data["pages"])
        err = max(abs(a-b) for ref, out in zip(ref_ink, actual_ink)
                  for a, b in zip(ref, out))
        report["max_error_pt"]["ink_edges"] = err
        report["limits_pt"]["ink_edges"] = 2.0
        if err > report["limits_pt"]["ink_edges"]:
            report["failures"].append("ink_edges")
    result = json.dumps(report, indent=2) + "\n"
    (args.output / (name + ".json")).write_text(result, encoding="utf-8")
    print(result, end="")
    return int(bool(report["failures"]))


if __name__ == "__main__":
    sys.exit(main())
