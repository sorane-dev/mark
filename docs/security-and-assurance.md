---
title: Security, Assurance, and Performance Benchmarks
description: Competitive capability matrix, security invariants, adversarial verification coverage, procurement Trust Sheet, and empirical release benchmarks for sorane-mark.
lang: en
section: Reference
---

# Security, Assurance, and Performance Benchmarks

Back to [README](../README.md) · [v1.0 Stability & SemVer Policy](v1-stability-policy.md) · [ADR-001: Crate Split](adr-001-internal-workspace-crate-split.md).

This sheet summarizes the security posture, threat-model guarantees, competitive trade-offs, and measured performance of `sorane-mark` for engineering evaluation, enterprise architecture review, and public-sector procurement.

## 1. Executive Trust Sheet (Procurement & Security Review)

| Assurance Dimension | Guarantee in `sorane-mark` | Verification Mechanism |
| --- | --- | --- |
| Memory safety | `#![forbid(unsafe_code)]` across library and all 4 native binaries (`sorane-render`, `sorane-preview`, `sorane-lsp`, `sorane-mcp`) | Compiler-enforced + `tests/architecture_boundaries.rs` |
| Non-executable content (`POL-NO-EXEC-CONTENT`) | Markdown, front matter, and all 169 fence types are strictly passive data; zero JS/Lua/shell execution | Core renderer design + `tests/security_and_robustness.rs` |
| Offline & air-gap determinism | Core library performs zero filesystem I/O, zero network requests, and spawns zero subprocesses (Mermaid, charts, PlantUML, QR, math, specs all run in-process in pure Rust) | Sans-IO library API + `wasm32-unknown-unknown` CI check |
| XSS & dangerous URI mitigation | Raw HTML escaped by default (`allow_safe_html` opt-in allowlist); `javascript:`, `vbscript:`, unsafe `data:` URIs stripped or flagged; external CSS/SVG script injection blocked | `tests/v1_adversarial_fuzz.rs`, `tests/security_and_robustness.rs` |
| Secret redaction by default | Literal credentials and private keys masked by default (`mask=true`) across `dotenv`, `ini`, `properties`, `x509`/`pem`/`csr`, `wireguard`, `gitlab-ci`, `k8s`, `docker-compose`, `dockerfile`, `har`/`http-exchange`, `tfplan`, `systemd`, `jwt`, `jwks`, `sd-jwt` — covering HTML, AI Markdown, and RAG chunk text | `tests/security_and_robustness.rs` (`all_secret_fences_mask_in_ai_markdown_and_rag_chunks`, `dotenv_ai_markdown_and_rag_chunks_mask_secrets_by_default`, `source_full_and_source_layout_redact_secrets_by_default`) |
| Single-source audience boundary | `audience` (`external`/`internal`), `:::internal-only`, and `[redacted: ...]` evaluated **before** heading extraction, TOC, fence inventory, AI Markdown, and RAG chunking; server-enforced `--audience` in `sorane-mcp` | `tests/editions.rs`, `tests/mcp.rs`, `tests/reference_workflows.rs` |
| Bounded untrusted parsing | Explicit caps on recursion depth (`MAX_FEEL_DEPTH = 32`, EBNF nesting, XML/ASN.1/CBOR/JSON depth), row counts (`MAX_SPEC_ROWS = 1024`), variable expansion (`1 MiB`), and include walks (`depth 16`, `2,048` files) | `tests/v1_adversarial_fuzz.rs`, `fuzz/fuzz_targets/` |
| Filesystem & symlink confinement | CLI batch output, `FsAssetResolver` (`src=`), disk cache, `init`, and `sorane-mcp --root` reject path traversal (`..`) and symlink escapes | `tests/security_and_robustness.rs`, `tests/mcp.rs` |
| Supply-chain & licensing | Clean-room `MIT OR Apache-2.0`; locked builds (`--locked`); CycloneDX 1.6 SBOMs (`scripts/generate-sbom.mjs`); SHA-256 checksums (`SHA256SUMS.txt`) verified by `action.yml` | `.github/workflows/release.yml`, `tests/cyclonedx.rs` |

## 2. Positioning & Competitive Comparison Matrix

`sorane-mark` builds on `pulldown-cmark` for CommonMark/GFM parsing and operates as a **pure-Rust, offline-deterministic publishing and specification engine** rather than a minimal low-level parser.

| Capability | `sorane-mark` | `remark`/`rehype` (JS) | `MDX` / `Markdoc` | `Pandoc` / `Quarto` | `MyST` (`mystmd`) | `Asciidoctor` |
| --- | --- | --- | --- | --- | --- | --- |
| Safe for untrusted input (no script/code exec) | Yes (by design) | Depends on plugin chain | No (MDX) / Partial (Markdoc) | Partial (Lua/external tools) | Partial (Node/plugins) | Partial |
| Zero external processes for Mermaid / diagrams / math | Yes (pure Rust SVG + MathML) | No (requires browser / Kroki) | No | No (LaTeX / Chrome / filters) | No (Node + external renderers) | Partial (Kroki / JVM) |
| Identical engine across CLI, LSP, Preview, MCP & Wasm | Yes (single Rust crate) | No | No | No (no browser Wasm) | No (Node only) | Partial |
| Pre-TOC / pre-RAG `audience` & `redacted` isolation | Built-in | Custom plugins required | Custom build required | Custom filters required | Limited | Conditional `ifdef` (no RAG API) |
| Built-in spec IR, FEEL verification & breaking diff | Built-in | None | None | None | Limited | None |
| Built-in SARIF 2.1.0 lint & domain profiles | Built-in (`4` profiles) | Separate linters | Separate linters | None | Partial | Separate linters |
| First-class Japanese typography & gov XML (`sorane-typeset`/`sorane-xml`) | Built-in | Community plugins | Minimal | Via LaTeX/Typst | Partial | Minimal |

## 3. Adversarial & Red-Team Verification Coverage

All parser, sanitizer, and boundary invariants are pinned by automated regression and mutation-fuzz tests run in CI:

- **Deep nesting & stack-overflow defense**: ASN.1 DER, CBOR, EBNF postfix chains, CDDL, JSON, XML, YAML, and FEEL unary expressions (`tests/v1_adversarial_fuzz.rs`, `tests/security_and_robustness.rs`).
- **XSS & HTML/SVG injection defense**: Hostile `<script>`, event-handler attributes, `javascript:`/`vbscript:`/`data:` URIs, external CSS `url(...)`, SVG validator bypasses, and comment spoofing (`<!--sorane-sl:N-->`) across Markdown, `allow_safe_html`, browser mockups, and all specification/diagram fences.
- **Resource & DoS bounds**: Calendar `VTIMEZONE` / huge recurrence spans, `highlight` line-number caps, linear-time Markdown scanning, `1 MiB` front-matter `vars` expansion cap, bounded SSE clients and CSRF checks on `sorane-preview`, bounded JSON-RPC frames (`8 MiB`) and file size caps (`4 MiB`) on `sorane-mcp`.
- **Deterministic mutation fuzzing**: Seeded mutation suite exercising Markdown pipelines and 34+ structured fence parsers with zero panics (`tests/v1_adversarial_fuzz.rs`).

## 4. Empirical Release Benchmarks (`render_bench`)

Measured with `cargo bench --locked --bench render_bench` on `sorane-mark v1.3.0` (`x86_64-unknown-linux-gnu`, `rustc 1.100.0`, release `bench` profile). All operations run strictly offline in-process with zero external runtimes.

| Benchmark | Workload Summary | Iterations | Avg ms/op | Throughput (ops/sec) |
| --- | --- | ---: | ---: | ---: |
| `render_mixed_document` | Japanese front matter, ruby, callouts, GFM table, LaTeX MathML, 5 code blocks | 50 | 0.166 | 6,027.3 |
| `render_mixed_highlighted` | Same mixed document with syntax highlighting enabled | 50 | 0.254 | 3,931.5 |
| `render_dual_theme_standalone` | Standalone HTML5 + dual light/dark scoped CSS + print styles + JSON-LD | 20 | 0.310 | 3,222.8 |
| `analyze_and_lint` | Full document AST/structure analysis + workspace lint pass | 50 | 0.311 | 3,214.0 |
| `diagrams_uncached` | Pure-Rust Mermaid flowchart SVG + QR SVG (no browser, no JVM, cold) | 20 | 1.114 | 897.6 |
| `diagrams_memory_cache_hit` | Same Mermaid + QR document with `MemoryFenceCache` hit | 50 | 0.022 | 45,743.4 |
| `diagrams_disk_cache_hit` | Same Mermaid + QR document with `DiskFenceCache` hit | 50 | 0.059 | 16,967.1 |
| `batch_parallel_renderer` | Multi-threaded batch rendering via shared `Mutex<MemoryFenceCache>` | 20 | 1.737 | 575.7 |
| `large_spec_render` | Multi-section normative specification (requirements, algorithms, error-codes, tables, sidenotes, index) | 20 | 8.585 | 116.5 |
| `large_spec_parse_document_ir` | Typed `DocumentIr` extraction on the same large specification | 20 | 7.086 | 141.1 |
| `large_spec_extract_specs` | Semantic specification IR (`sorane-mark/specs/v1`) extraction on large spec | 20 | 7.333 | 136.4 |
| `large_spec_export_typst` | Pure-Rust Typst (`.typ`) export on large specification | 20 | 19.136 | 52.3 |
| `multi_chapter_spec_graph` | Cross-chapter specification dependency graph construction | 20 | 3.954 | 252.9 |
| `multi_chapter_spec_suite_plan` | Multi-component `[spec-suite]` manifest validation and attachment staging | 20 | 1.689 | 592.0 |

To reproduce locally:

```sh
cargo bench --locked --bench render_bench
```
