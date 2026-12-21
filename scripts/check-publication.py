#!/usr/bin/env python3
"""Check final Markdown, HTML, SVG, or PDF for known private values."""

import argparse
import base64
import html
from html.parser import HTMLParser
from itertools import chain
from pathlib import Path
from xml.etree import ElementTree
import re
import subprocess
import sys
import unicodedata
from urllib.parse import unquote, unquote_to_bytes, urlsplit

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


TLP_LABELS = ("TLP:CLEAR", "TLP:GREEN", "TLP:AMBER", "TLP:AMBER+STRICT", "TLP:RED")
MAX_PDF_OBJECTS = 100_000


def tagged_pdf_findings(root, array_type, dictionary_type, reference_type):
    mark_info = root.get("/MarkInfo")
    if isinstance(mark_info, reference_type):
        mark_info = mark_info.get_object()
    tree = root.get("/StructTreeRoot")
    if (not isinstance(mark_info, dictionary_type)
            or getattr(mark_info.get("/Marked"), "value", None) is not True
            or tree is None):
        return {"PDF is missing tagged document structure"}

    def direct_object(item):
        return item.get_object() if isinstance(item, reference_type) else item

    def has_alt(item):
        alt = item.get("/Alt")
        return isinstance(alt, str) and bool(alt.strip())

    def figure_wrapper_has_labelled_image(figure):
        # Chromium wraps a labelled image and its caption in a container /Figure.
        children = direct_object(figure.get("/K"))
        if not isinstance(children, array_type):
            return False
        groups = [direct_object(child) for child in children]
        return (all(isinstance(group, dictionary_type) and group.get("/S") in ("/Figure", "/Caption")
                    for group in groups)
                and any(group.get("/S") == "/Figure" and has_alt(group) for group in groups))

    findings = set()
    stack = [(tree, None)]
    seen = set()
    count = 0
    while stack:
        entry, parent = stack.pop()
        if isinstance(entry, reference_type):
            if (entry.idnum, entry.generation) in seen:
                continue
            seen.add((entry.idnum, entry.generation))
            entry = entry.get_object()
        if isinstance(entry, array_type):
            stack.extend((child, parent) for child in reversed(entry))
        elif isinstance(entry, dictionary_type):
            role = entry.get("/S")
            if role in ("/TH", "/TD") and parent != "/TR":
                findings.add("table cell outside a tagged row")
            if role == "/TR" and parent not in ("/Table", "/THead", "/TBody", "/TFoot"):
                findings.add("tagged row outside a table")
            if role == "/Figure" and not (has_alt(entry) or figure_wrapper_has_labelled_image(entry)):
                findings.add("tagged figure without alternate text")
            if role:
                count += 1
            if "/K" in entry:
                stack.append((entry.raw_get("/K"), role or parent))
        if len(seen) > MAX_PDF_OBJECTS:
            raise ValueError("PDF structure inspection limit exceeded")
    if not count:
        findings.add("PDF has an empty structure tree")
    return findings


def pdf_objects(path, allowed_hosts, require_tagged):
    try:
        from pypdf import PdfReader
        from pypdf.generic import (
            ArrayObject, ByteStringObject, DictionaryObject, IndirectObject, TextStringObject,
        )
    except ImportError as error:
        raise ValueError("PDF inspection requires pypdf") from error

    findings = set()
    strings = []
    reader = PdfReader(path)
    if reader.is_encrypted:
        raise ValueError("encrypted PDF cannot be inspected")
    stack = [reader.trailer]
    seen = set()
    root = reader.root_object
    if "/OCProperties" in root:
        findings.add("optional-content layers")
    if "/AcroForm" in root:
        findings.add("interactive form")
    if "/Collection" in root:
        findings.add("embedded collection")

    while stack:
        value = stack.pop()
        if isinstance(value, IndirectObject):
            key = value.idnum, value.generation
            if key in seen:
                continue
            seen.add(key)
            if len(seen) > MAX_PDF_OBJECTS:
                raise ValueError("PDF object inspection limit exceeded")
            stack.append(value.get_object())
        elif isinstance(value, DictionaryObject):
            kind = value.get("/Type")
            action = value.get("/S")
            if kind == "/EmbeddedFile" or "/EmbeddedFiles" in value or "/EF" in value:
                findings.add("embedded file")
            if any(key in value for key in ("/OpenAction", "/JavaScript", "/AA", "/XFA", "/JS")):
                findings.add("active or automatic PDF content")
            if kind == "/Annot" or "/Subtype" in value and "/Rect" in value:
                if value.get("/Subtype") != "/Link":
                    findings.add("non-link annotation")
            if action == "/URI" or "/URI" in value:
                uri = value.get("/URI")
                if isinstance(uri, IndirectObject):
                    uri = uri.get_object()
                if not isinstance(uri, str):
                    findings.add("invalid external link")
                else:
                    dest = urlsplit(uri)
                    if (dest.scheme != "https" or dest.hostname not in allowed_hosts
                            or dest.username is not None or dest.password is not None):
                        findings.add("external link outside the HTTPS allowlist")
            elif isinstance(action, str) and action in {"/Launch", "/GoToR", "/GoToE", "/SubmitForm",
                            "/ImportData", "/JavaScript", "/Rendition", "/RichMediaExecute"}:
                findings.add("external or executable PDF action")
            # Stream dictionaries are inspected without decoding image or content bytes.
            stack.extend(value.values())
        elif isinstance(value, ArrayObject):
            stack.extend(value)
        elif isinstance(value, TextStringObject):
            strings.append(str(value))
            strings.append(unquote(value))
        elif isinstance(value, ByteStringObject):
            strings.append(bytes(value).decode("utf-8", errors="replace"))
            if value.startswith((b"\xfe\xff", b"\xff\xfe")):
                strings.append(bytes(value).decode("utf-16", errors="replace"))

    structure = tagged_pdf_findings(root, ArrayObject, DictionaryObject, IndirectObject) if require_tagged else set()
    return strings, findings, structure


def check_tlp(path, label, restrictions):
    def has_label(words):
        if restrictions is None:
            return label in words
        phrase = f"{label} — {' '.join(restrictions.split())}"
        return phrase in " ".join(words)

    markup = pdf_command("pdftotext", "-bbox", "-enc", "UTF-8", str(path), "-")
    # Some embedded fonts map separator glyphs to XML-forbidden C0 characters.
    markup = re.sub(r"[\x00-\x08\x0b\x0c\x0e-\x1f\ufffe\uffff]", "", markup)
    pages = list(ElementTree.fromstring(markup).iterfind(".//{*}page"))
    if not pages:
        raise ValueError("PDF has no inspectable pages")
    missing = []
    for index, page in enumerate(pages, 1):
        height = float(page.attrib["height"])
        header = []
        footer = []
        for word in page.iterfind(".//{*}word"):
            if float(word.attrib["yMax"]) <= height * 0.10:
                header.append(word.text or "")
            if float(word.attrib["yMin"]) >= height * 0.90:
                footer.append(word.text or "")
        if not (has_label(header) and has_label(footer)):
            missing.append(index)
    return missing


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
    parser.add_argument("--strict-pdf", action="store_true",
                        help="reject attachments, forms, active content, non-link annotations, layers and unapproved external links")
    parser.add_argument("--allow-https-host", action="append", default=[], metavar="HOST",
                        help="allow links to this exact HTTPS host under --strict-pdf (repeatable)")
    parser.add_argument("--require-tagged", action="store_true",
                        help="check for a populated structure tree, tagged table ancestry and figure alt text")
    parser.add_argument("--expected-tlp", choices=TLP_LABELS,
                        help="require this TLP label near the top and bottom of each PDF page")
    parser.add_argument("--expected-tlp-restrictions", metavar="TEXT",
                        help="require this restriction next to the expected TLP label")
    parser.add_argument("artifacts", type=Path, nargs="+")
    args = parser.parse_args()
    if args.expected_tlp_restrictions and not args.expected_tlp:
        parser.error("--expected-tlp-restrictions requires --expected-tlp")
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
            extra_surfaces, findings, structure = pdf_objects(path.resolve(), {
                host.lower() for host in args.allow_https_host
            }, args.require_tagged) if is_pdf else ([], set(), set())
            for surface in chain(surfaces(path.resolve()), extra_surfaces):
                text = normalize(surface)
                hits.update(
                    number for number, value in values
                    if value in text or (is_pdf and "".join(value.split()) in text)
                )
            missing_tlp = (
                check_tlp(path.resolve(), args.expected_tlp, args.expected_tlp_restrictions)
                if is_pdf and args.expected_tlp else []
            )
            if hits:
                lines = ", ".join(map(str, sorted(hits)))
                print(f"{path}: matched deny-file line(s) {lines}", file=sys.stderr)
            if findings and args.strict_pdf:
                print(f"{path}: " + ", ".join(sorted(findings)), file=sys.stderr)
            if structure:
                print(f"{path}: " + ", ".join(sorted(structure)), file=sys.stderr)
            if missing_tlp:
                print(f"{path}: missing TLP header or footer on page(s) "
                      + ", ".join(map(str, missing_tlp)), file=sys.stderr)
            if hits or missing_tlp or structure or (findings and args.strict_pdf):
                status = max(status, 1)
            else:
                print(f"{path}: passed")
        except Exception:
            print(f"{path}: could not complete the inspection (for PDF, check that Poppler and pypdf are installed)",
                  file=sys.stderr)
            status = 2
    return status


if __name__ == "__main__":
    sys.exit(main())
