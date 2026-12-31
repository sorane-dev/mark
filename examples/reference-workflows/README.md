---
title: Production Reference Workflows
description: Three end-to-end production reference setups showcasing soraneMark's verifiable spec suite, audience-safe RAG pipeline, and Japanese single-source publishing.
lang: en
---

# Production Reference Workflows

These three self-contained workflows demonstrate how to deploy `sorane-mark` in production without external runtimes, browsers, or plugin sprawl:

| Workflow | Directory | Value Demonstrated |
| --- | --- | --- |
| 1. Verifiable Spec Suite | [verifiable-spec-suite/](verifiable-spec-suite/README.md) | Normative specs + FEEL decision verification + `src=` JSON Schema embedding + `[spec-suite]` PDF/A-3 attachment staging + `llms.txt` |
| 2. Audience-Safe RAG | [audience-safe-rag/](audience-safe-rag/README.md) | Single-source `external` vs `internal` builds proving zero leakage into public HTML, AI Markdown, or RAG JSONL chunks |
| 3. Japanese Single-Source Publishing | [jp-single-source-publishing/](jp-single-source-publishing/README.md) | One Japanese manuscript emitting accessible HTML, print-ready WebPub (`sorane-typeset`), and Strict-CSP 16:9 HTML slides |
