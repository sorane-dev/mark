---
title: Audience-Safe Single-Source & RAG Pipeline Reference Workflow
description: Emit public HTML, internal runbooks, and leakage-free public RAG chunks from one Markdown source using enforced audience boundaries.
lang: en
---

# Workflow 2: Audience-Safe Single-Source & RAG Pipeline

Maintain customer-facing guidance and internal operational runbooks in a single
Markdown source without risking leakage into public HTML, tables of contents,
`llms.txt`, or vector-database RAG chunks.

## Security Boundary Guarantee

`sorane-mark` evaluates `audience` (`external` vs `internal`), `:::internal-only`,
and `[redacted: ...]` **before** heading collection, TOC generation, AI Markdown
normalization, and chunk splitting. Literal secrets inside configuration fences
are also masked by default (`mask=true`).

## Commands

```sh
# 1. Public standalone HTML (internal headings & secrets structurally excluded)
sorane-render render --profile public --standalone docs/service-guide.md > public.html

# 2. Public RAG chunks (JSONL with repeated table headers & footnotes)
sorane-render ai chunks --profile public docs/service-guide.md > public-chunks.jsonl

# 3. Internal full build for authorized operators
sorane-render render --profile internal --standalone docs/service-guide.md > internal.html

# 4. Accessible lint check (SARIF 2.1.0)
sorane-render lint --profile gov-accessible --sarif --deny-warnings docs/
```
