# SPDX-License-Identifier: MIT OR Apache-2.0
import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), "..", "python"))
import sorane_mark


SAMPLE_DOC = """---
title: Public & Internal Guide
lang: en
audience: internal
---

# Overview {#overview}

Public guidance with [redacted: API_KEY_INTERNAL_123].

:::internal-only
## Internal Runbook {#runbook}

Secret operational steps that must never enter public RAG chunks.
:::
"""

SAMPLE_SPEC_V1 = """---
title: Policy Spec
lang: en
---

# Policy Spec

:::requirement{id=REQ-1 level=MUST}
Requests MUST use TLS 1.3.
:::

```decision-table id=DT-1
id: DT-1
title: Gate
hit_policy: FIRST
inputs: [ok]
outputs: [res]
rules:
  - id: R1
    when: ["true"]
    then: [allow]
  - id: R2
    when: ["-"]
    then: [deny]
test_cases:
  - id: TC1
    inputs: { ok: true }
    expected: allow
```
"""

SAMPLE_SPEC_V2 = """---
title: Policy Spec
lang: en
---

# Policy Spec

:::requirement{id=REQ-2 level=MAY}
Requests MAY use TLS 1.2.
:::
"""


class SoraneMarkPythonTests(unittest.TestCase):
    def test_render_respects_audience_override(self) -> None:
        public_doc = sorane_mark.render(SAMPLE_DOC, audience="external")
        self.assertIn("Overview", public_doc["html"])
        self.assertNotIn("Internal Runbook", public_doc["html"])
        self.assertNotIn("API_KEY_INTERNAL_123", public_doc["html"])
        self.assertIn("[REDACTED]", public_doc["html"])

        internal_doc = sorane_mark.render(SAMPLE_DOC, audience="internal")
        self.assertIn("Internal Runbook", internal_doc["html"])
        self.assertIn("API_KEY_INTERNAL_123", internal_doc["html"])

    def test_chunk_defaults_to_external_audience(self) -> None:
        doc = sorane_mark.chunk(SAMPLE_DOC, max_chars=500)
        self.assertEqual(doc["audience"], "external")
        chunks = doc["chunks"]
        self.assertGreaterEqual(len(chunks), 1)
        joined = "\n".join(c["text"] for c in chunks)
        self.assertNotIn("Internal Runbook", joined)
        self.assertNotIn("API_KEY_INTERNAL_123", joined)

    def test_ai_markdown_defaults_to_external_audience(self) -> None:
        ai_md = sorane_mark.export_ai_markdown(SAMPLE_DOC)
        self.assertIn("Overview", ai_md)
        self.assertNotIn("Internal Runbook", ai_md)
        self.assertNotIn("API_KEY_INTERNAL_123", ai_md)

    def test_spec_extraction_decision_verification_and_diff(self) -> None:
        extracted = sorane_mark.extract_specs(SAMPLE_SPEC_V1)
        self.assertIn("REQ-1", str(extracted))

        verified = sorane_mark.verify_decisions(SAMPLE_SPEC_V1)
        self.assertTrue(verified["ok"])
        self.assertEqual(verified["tests_passed"], 1)

        diff = sorane_mark.diff_specs(SAMPLE_SPEC_V1, SAMPLE_SPEC_V2)
        self.assertTrue(diff["has_breaking_changes"])

    def test_lint_returns_structured_report(self) -> None:
        report = sorane_mark.lint(SAMPLE_DOC, profile="gov-accessible", audience="external")
        self.assertIn("issues", report)
        self.assertIn("summary", report)


if __name__ == "__main__":
    unittest.main()
