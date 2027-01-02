---
title: soraneMark v1.0 Stability & SemVer Policy
description: SemVer 1.x stability guarantees, non-exhaustive public enums, JSON Schema contracts, Wasm API boundaries, and security/robustness invariants for sorane-mark and @sorane/mark.
lang: en
section: Reference
---

# soraneMark v1.0 Stability & SemVer Policy

Back to [README](../README.md) · [Syntax Quick Reference](syntax-reference.md).

This document defines the stability guarantees and compatibility boundaries for `sorane-mark` (Rust crate and CLI binaries `sorane-render`, `sorane-preview`, `sorane-lsp`), `@sorane/mark` (WebAssembly npm package), and the official Draft 2020-12 JSON Schemas.

## Stable Surfaces (SemVer Protected from v1.0.0)

### 1. Rust Crate (`sorane-mark`)

- **Top-level re-exports in `sorane_mark`**: Core rendering (`Renderer`, `RenderOptions`, `Document`, `ThemedDocument`, `RenderedDocument`, `render`, `render_with_theme`, `render_with_theme_pair`, `render_standalone`, `BASE_CSS`), theming (`Theme`, `ThemeStylesheet`, `ThemeTokenSource`), metadata & editions (`Metadata`, `parse_metadata`, `select_body`, `extract_critic_markup`), analysis & linting (`analyze`, `source_map`, `lint`, `lint_workspace`, `fix_lint`, `sarif_log`), IR & exports (`parse_document`, `parse_slide_deck`, `split_slides`, `export_ai_markdown`, `generate_llms_txt`, `export_typst`, `export_xml2rfc_v3`, `chunk`), fence rendering (`render_fence`, `render_fence_with_theme`, `render_fence_svg`, `render_fence_blocks`, `fence_capabilities`, `is_registered_fence_language`, `preview`), semantic specs (`extract_specs`, `build_spec_graph`, `diff_specs`, `verify_decision_tables`, `check_traceability`, `export_law_xml`, `calculate_cvss`), configuration & schemas (`ProjectConfig`, `SpecSuiteManifest`, `json_schema`, `SchemaTarget`), and extension hooks (`RenderExtensions`, `FenceRenderer`, `FenceCache`, `MemoryFenceCache`, `DiskFenceCache`, `AssetResolver`).
- **Extensible public enums marked `#[non_exhaustive]`**: All 31 extensible public enums (`HeadingIds`, `FootnoteMode`, `DiagnosticKind`, `Audience`, `ManualProfile`, `EditionContainerMode`, `FenceCellTone`, `FenceInline`, `FenceBlock`, `DocumentInline`, `DocumentBlock`, `SchemaTarget`, `LintError`, `LintProfile`, `LabelKind`, `LinkKind`, `SourceBlockKind`, `CvssVersion`, `FenceOutputKind`, `FenceDocumentMode`, `PreviewFormat`, `ThemeTokenSource`, `WritingMode`, `SlideLayoutKind`, `SlideVisualBlock`, `typesetting::Profile`, `typesetting::Font`, `SheetImage`, `LawXmlFormat`, `ReferenceStatus`, `MetadataFormat`) are `#[non_exhaustive]`, allowing new formats, lint profiles, IR nodes, and fence capabilities in `1.x` minor releases without breaking downstream callers.
- **Fixed-domain enums**: Closed-domain enums (`FenceTableAlign`, `LintSeverity`, `RuleLevel`, `CvssSeverity`, `DiffSeverity`, `ChangeKind`, `CriticMarkup`, `CriticChangeKind`) remain exhaustively matchable.
- **Contract enforcement**: Pinned by `tests/public_api_v1_contract.rs` (signatures, `Send + Sync` bounds, `#[non_exhaustive]` matching, and JSON/schema invariants).

### 2. Official Draft 2020-12 JSON Schemas (`schemas/`)

- `schemas/sorane-mark.toml.schema.json` (`SchemaTarget::ProjectConfig`)
- `schemas/options.schema.json` (`SchemaTarget::RenderOptions`)
- `schemas/lint.schema.json` (`SchemaTarget::LintOptions`)
- `schemas/spec-suite.toml.schema.json` (`SchemaTarget::SpecSuite`)
- Versioned structured JSON outputs (`SPECS_SCHEMA_VERSION`, `SPEC_DIFF_SCHEMA_VERSION`, `SPEC_GRAPH_SCHEMA_VERSION`, `DECISION_VERIFY_SCHEMA_VERSION`).
- Minor `1.x` releases may add optional fields or new enum values but will not remove or change the type of existing required fields.

### 3. WebAssembly Package (`@sorane/mark`) & Custom Element

- ESM loader (`wasm/loader.mjs` / `wasm/loader.d.mts`) exports, split lazy module loading, and the `<sorane-mark>` custom element (`wasm/element.mjs` / `wasm/element.d.mts`) observed attributes (`theme`, `highlight`, `targets`, `preserve-speaker-notes`, etc.).
- Export parity between Rust `src/wasm.rs`, `wasm/loader.mjs`, and `wasm/loader.d.mts` is enforced continuously by `scripts/test-wasm-package-meta.mjs` and Wasm gzip budgets in CI.

### 4. Built-in Fence Languages & Preview Gating

- Canonical fence names and aliases registered in `src/fence/registry/` follow additive compatibility across `1.x`.
- Opt-in `preview`-gated fences never hijack plain fenced code blocks without the explicit `preview` attribute.

## Opt-In / Experimental Surfaces

- **`typst-preview` feature**: Native Typst compilation tracks upstream `typst` releases (`0.15.x`) and is opt-in (excluded from default features and Wasm builds).
- **`legacy-word-bibliography` feature**: Legacy compatibility toggle for Microsoft Word XML bibliography sources.
- **LSP internal helper re-exports (`#[doc(hidden)]`)**: Items marked `#[doc(hidden)]` under `feature = "lsp"` are internal plumbing for `sorane-lsp` and are excluded from SemVer guarantees.
- **Rendered HTML/SVG cosmetic details**: Semantic elements, accessibility attributes (ARIA roles, `alt` text, `figcaption`), and documented CSS hooks (`BASE_CSS`) remain stable, while exact whitespace, internal SVG coordinates, and visual polish may improve across minor/patch releases.

## Security & Robustness Guarantees

- **Zero unsafe code**: Enforced at compile time with `#![forbid(unsafe_code)]` at the crate root.
- **I/O isolation**: Core rendering consumes UTF-8 strings in memory and never performs implicit filesystem reads, network requests, or subprocess execution.
- **Secret masking by default**: Security-sensitive fences (`dotenv`, `ini`, `properties`, `x509`/`pem`, `wireguard`, `gitlab-ci`, `k8s`, `dockerfile`, `systemd`, `tfplan`, `jwks`) redact private keys and credentials unless explicitly opted out via `mask=false`.
- **No panics on untrusted inputs**: All parsers enforce explicit size, nesting depth, and row/node bounds. Enforced continuously by `tests/v1_adversarial_fuzz.rs`, `fuzz/fuzz_targets/`, and `tests/docs_validation.rs`.

## v2.0.0 Breaking Changes (Canonical Syntax & Dialect Translator)

In **v2.0.0**, `sorane-mark` narrows its core parser to **Canonical soraneMark v2 syntax** to eliminate multi-dialect parser complexity and ambiguity:

- **Canonical syntax kept in core**: `{親|上|下}` ruby (including double-sided `<rtc>`), `[語]{.em}` emphasis dots, `:::note` / `tip` / `important` / `warning` / `caution` / `details` callouts (with optional trailing `+`/`-` fold and inline-parsed `[Title]` or plain title; `:::caution` now preserves its distinct `caution` tone), `:::toc` (with optional `depth=1..=6`), `:::bibliography`, `:::figure url`, `:::math`, `![alt](src){#fig:id}` (no space before `{`), `@kind:id` cross-references, `[[term:...]]`, and typed entity refs `[[req:...]]`.
- **Retired dialects moved to opt-in pre-translator (`sorane_mark::dialect`)**: Aozora Bunko ruby/bouten (`漢字《かんじ》`, `｜親《よみ》`, `《《語》》`), Zenn/Docusaurus aliases (`:::message`, `:::info`, `:::danger`, `:::hint`, `:::attention`), MyST directives & labels (```` ```{figure} ````, ```` ```{math} ````, `:::{...}`, `(label)=`, `` {ref}`...` ``), GitHub/Obsidian blockquote alerts (`> [!NOTE]`), Obsidian wiki links/embeds (`[[...]]`, `![[...]]`), `[TOC]`, `[[bibliography]]` / `{{bibliography}}`, and space-separated `![alt](src) {#fig:id}`.
- **Migration path**:
  - Runtime opt-in via `RenderOptions.dialect` (default `canonical`), front matter `dialect:`, or CLI `--dialect <canonical|auto|legacy-v1|vfm|zenn|myst|obsidian|aozora|gfm-alerts>`.
  - One-shot source migration via `sorane-render migrate [--from DIALECT] [--in-place|-i] [--check] [FILE|DIR|- ...]`.

