#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from pypdf import PdfWriter
from pypdf.annotations import FreeText
from pypdf.generic import ArrayObject, DictionaryObject, NameObject, TextStringObject

CHECKER = Path(__file__).with_name("check-publication.py")


class PublicationCheck(unittest.TestCase):
    def setUp(self):
        self.stage = tempfile.TemporaryDirectory()
        self.addCleanup(self.stage.cleanup)
        self.directory = Path(self.stage.name)
        self.deny = self.directory / "deny.txt"
        self.deny.write_text("FIXTURE-BOOKMARK\nFIXTURE-COMMENT\nFIXTURE-LINK\nFIXTURE-FORM\n", encoding="utf-8")

    def run_check(self, pdf, *flags):
        return subprocess.run(
            [sys.executable, str(CHECKER), "--deny-file", str(self.deny), *flags, str(pdf)],
            capture_output=True, text=True, check=False,
        )

    def test_rejects_annotations_attachments_form_and_named_values(self):
        pdf = self.directory / "test.pdf"
        writer = PdfWriter()
        writer.add_blank_page(595, 842)
        writer.add_outline_item("FIXTURE-BOOKMARK", 0)
        writer.add_annotation(0, FreeText(text="FIXTURE-COMMENT", rect=(30, 30, 80, 60)))
        writer.add_attachment("synthetic.txt", b"synthetic test payload")
        writer.add_uri(0, "https://example.test/FIXTURE-LINK", (30, 80, 80, 100))
        field = DictionaryObject({
            NameObject("/FT"): NameObject("/Tx"),
            NameObject("/T"): TextStringObject("FIXTURE-FORM"),
        })
        writer.root_object[NameObject("/AcroForm")] = DictionaryObject({
            NameObject("/Fields"): ArrayObject([field]),
        })
        writer.write(pdf)

        result = self.run_check(pdf, "--strict-pdf")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("matched deny-file line(s) 1, 2, 3, 4", result.stderr)
        self.assertIn("embedded file", result.stderr)
        self.assertIn("non-link annotation", result.stderr)
        self.assertIn("interactive form", result.stderr)
        self.assertIn("external link outside the HTTPS allowlist", result.stderr)
        self.assertNotIn("FIXTURE-", result.stdout + result.stderr)

    def test_only_allows_the_exact_https_host(self):
        pdf = self.directory / "test.pdf"
        writer = PdfWriter()
        writer.add_blank_page(595, 842)
        writer.add_uri(0, "https://reports.example.test/approved", (30, 80, 80, 100))
        writer.write(pdf)
        allowed = self.run_check(pdf, "--strict-pdf", "--allow-https-host", "reports.example.test")
        self.assertEqual(allowed.returncode, 0, allowed.stderr)
        excluded = self.run_check(pdf, "--strict-pdf", "--allow-https-host", "example.test")
        self.assertEqual(excluded.returncode, 1, excluded.stderr)

    def test_detects_page_without_required_tlp_and_tags(self):
        pdf = self.directory / "test.pdf"
        writer = PdfWriter()
        writer.add_blank_page(595, 842)
        writer.write(pdf)
        result = self.run_check(pdf, "--expected-tlp", "TLP:CLEAR", "--require-tagged")
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn("missing TLP header or footer on page(s) 1", result.stderr)
        self.assertIn("missing tagged document structure", result.stderr)


if __name__ == "__main__":
    unittest.main()
