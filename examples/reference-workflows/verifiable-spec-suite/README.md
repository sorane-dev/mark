---
title: Verifiable Specification Suite Reference Workflow
description: End-to-end specification suite with RFC 2119 linting, FEEL decision verification, Single-Source-of-Truth schema embedding, and PDF/A-3 attachment staging.
lang: en
---

# Workflow 1: Verifiable Specification Suite

This workflow turns plain Markdown + JSON Schema files into:

1. **CI-verified normative specifications** (`sorane-render lint --profile standards --sarif --deny-warnings`).
2. **Formally checked decision tables** (`sorane-render spec verify`).
3. **A reproducible `[spec-suite]` publication bundle** (`publication.json`, `toc.html`, `spec-ir.json`, `llms.txt`, and SHA-256-hashed PDF/A-3 `/EmbeddedFiles` attachments in `spec-suite.json`).

## Commands

```sh
# 1. Lint with standards profile
sorane-render lint --profile standards --deny-warnings 01-overview.md 02-access-policy.md

# 2. Verify FEEL decision tables & embedded test vectors
sorane-render spec verify 02-access-policy.md

# 3. Build multi-chapter spec-suite bundle (HTML, spec-ir.json, llms.txt, PDF/A-3 attachment manifest)
sorane-render spec suite spec-suite.toml --out-dir dist/
```
