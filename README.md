# soraneMark

A Rust library and CLI for rendering Markdown with Sorane extensions. The same
crate builds for native platforms and WebAssembly. It accepts UTF-8 strings and
produces HTML fragments, structured metadata, heading IDs, a fence inventory,
and rendering diagnostics. It also renders structured data previews.

## Use from Rust

The Cargo package is `sorane-mark` and its Rust library name is `sorane_mark`.
Rust 1.96 or newer is required.

```rust
use sorane_mark::{RenderOptions, render};

let document = render(
    "---\ntitle: 案内\n---\n\n## 手続 {#apply}\n\n{申請|しんせい}の案内。",
    &RenderOptions::default(),
)
.expect("valid Markdown metadata");
assert_eq!(document.headings[0].id, "apply");
assert!(document.html.contains("<ruby>申請<rt>しんせい</rt></ruby>"));
```

For reusable options, single/dual themes, and custom fence extensions without picking among multiple free functions, use the [`Renderer`](docs/themes-and-wasm.md#extensibility-caching-and-web-component-soranemark) builder (`Renderer::with_options(&opts).theme_pair(&light, &dark).render(src)`). API documentation and runnable core examples can be generated locally with `cargo doc --no-deps --open`. See [Front matter metadata](docs/editions-and-publication.md#front-matter-metadata) for YAML/TOML rules.

## Quick CLI, Preview, LSP, and MCP

Prebuilt archives for `sorane-render`, `sorane-preview`, `sorane-lsp`, and `sorane-mcp` (Linux, macOS, Windows) and the split `@sorane/mark` WebAssembly package are attached to tagged GitHub Releases alongside crates.io releases.

```sh
# Scaffold a ready-to-run project (spec, book, gov-doc, or slides)
cargo run --locked -p sorane-mark --bin sorane-render -- init --template spec my-spec/

# Task-oriented subcommands (all flat legacy flags remain 100% supported)
cargo run --locked -p sorane-mark --bin sorane-render -- render --standalone --theme auto page.md
cargo run --locked -p sorane-mark --bin sorane-render -- lint --profile gov-accessible --sarif --deny-warnings docs/ > results.sarif
cargo run --locked -p sorane-mark --bin sorane-render -- spec extract examples/v06-semantic-specs.md
cargo run --locked -p sorane-mark --bin sorane-render -- spec verify examples/v06-semantic-specs.md
cargo run --locked -p sorane-mark --bin sorane-render -- spec diff --markdown --fail-on-breaking before.md after.md
cargo run --locked -p sorane-mark --bin sorane-render -- migrate --from auto --check docs/
cargo run --locked -p sorane-mark --bin sorane-render -- slides --html slides.md > deck.html
cargo run --locked -p sorane-mark --bin sorane-render -- ai chunks --profile public docs/guide.md
cargo run --locked -p sorane-mark --bin sorane-render -- schema config > sorane-mark.toml.schema.json

# Live browser preview with background switcher (Auto / Light / Dark / Grid) and optional editor sync
cargo run --locked --features preview-server --bin sorane-preview -- --theme auto --highlight --watch --editor-sync examples/preview.md

# Stdio Language Server Protocol server (LSP 3.17) and offline Model Context Protocol server (MCP)
cargo run --locked --features lsp --bin sorane-lsp -- --options tests/fixtures/docs-options.json
cargo run --locked --features mcp --bin sorane-mcp -- --root docs/ --audience external
```

For CI pipelines, use the reusable GitHub Action ([action.yml](action.yml)) via `uses: sorane-dev/mark@v1`. For Python RAG & specification pipelines, see [bindings/python](bindings/python/README.md). For an offline Strict-CSP browser demo, see [playground](playground/README.md).

For standalone HTML pages styled with the bundled CSS without `render_standalone`, include [sorane-mark.css](assets/sorane-mark.css).

## Documentation

| Guide | Covers |
| --- | --- |
| [Canonical soraneMark v2 Reference](docs/canonical-v2-reference.md) | Complete, self-contained single-page specification of Canonical soraneMark v2 front matter, inline markup, block directives, fenced blocks, transitional dialect migration, and `sorane-typeset` contracts |
| [soraneMark 記法完全ガイド (Japanese Complete Guide)](docs/sorane-mark-guide.md) | CommonMark/GFM 基盤から日本語組版、エディション制御、全169種（別名込み239種）のフェンスブロック、意味構造 IR・依存グラフ・検証・差分、AI-Ready 出力、4 種の Lint プロファイルまで網羅した日本語総合ガイド |
| [Editions, Publication Markup, and References](docs/editions-and-publication.md) | YAML/TOML metadata, `audience`/`manual_profile`, CriticMarkup, variables, heading IDs, cross-references, citations, Canonical v2 callouts & transitional dialect translator, prompts, diff/subtitle previews |
| [Diagrams, Charts, and Specification Fences](docs/diagrams-and-fences.md) | Mermaid, PlantUML, DOT, D2, C4, BPMN, Structurizr, charts, OTel traces, maps, iCalendar, JSON Canvas, RDF/SKOS/SHACL, terminals, grammars, compliance/API/cloud/AI/infra/PQC CBOM/JWT previews, Typst, structured data previews |
| [Syntax Quick Reference](docs/syntax-reference.md) | One-page cheatsheet covering all inline markup, edition/callout blocks, opt-in `preview` vs bare fences, and shared options |
| [Themes, Design Tokens, and WebAssembly](docs/themes-and-wasm.md) | `Theme::from_yaml`, standalone [light.yaml](assets/themes/light.yaml) / [dark.yaml](assets/themes/dark.yaml), DADS/Carbon/DTCG tokens, `FenceRenderer`/`MemoryFenceCache`, `<sorane-mark>` Web Component, split Wasm loader & typed TS API |
| [Security, Assurance, and Performance Benchmarks](docs/security-and-assurance.md) | Procurement Trust Sheet, competitive capability matrix, adversarial verification coverage, and empirical `render_bench` throughput numbers |
| [Pure Rust CSS Paged Media Typesetting (`sorane-typeset`)](https://github.com/sorane-dev/typeset) | Maintained in the dedicated [`sorane-dev/typeset`](https://github.com/sorane-dev/typeset) repository (browser-free PDF engine, CSS Paged Media spec, 2D MathML, `vertical-rl` JLREQ, `@sorane/typeset` WASM, `sorane-preview` PDF export) |
| [General-Purpose XML & Japanese Official XML (`sorane-xml`)](https://github.com/sorane-dev/xml) | Maintained in the dedicated [`sorane-dev/xml`](https://github.com/sorane-dev/xml) repository (clean-room XML security auditor, CDR disarming, pure-Rust XSLT 1.0 renderer, XMLDSig/XAdES/PAdES verifier, and offline / Strict-CSP 公文書ビューア) |
| [Japanese legislative typesetting](https://github.com/sorane-dev/typeset/blob/main/examples/legislation/README.md) | Five papers from a single amendment manuscript, paired old/new text, vertical columns, Japanese line and character grids |
| [CLI, Language Server, Live Preview, and Testing](docs/tooling-cli-lsp-preview.md) | `sorane-render` flags & subcommands, semantic spec IR/graph/diff/law-XML/`xml2rfc v3` tools, Marp `split_slides`, AI Markdown/`llms.txt` export, `analyze`/`lint` profiles (`gov-accessible`/`agent-skill`/`madr`/`standards`)/SARIF, `sorane-lsp`, `sorane-mcp`, `sorane-preview` (with PDF export), test corpora, releases |
| [Runnable Examples](examples/README.md) & [Reference Workflows](examples/reference-workflows/README.md) | Showcase documents plus 3 production reference workflows (`verifiable-spec-suite`, `audience-safe-rag`, `jp-single-source-publishing`) |
| [v1.0 Stability & SemVer Policy](docs/v1-stability-policy.md) | Stable Rust/CLI/Wasm/JSON Schema surfaces, `#[non_exhaustive]` guarantees, opt-in experimental features, and security/robustness invariants |
| [Roadmap (v1.2 – v1.x)](docs/roadmap-v1.2.md) | Phased improvement plan covering v1.1.0 tooling parity (Schema/LSP/preview), `sorane-typeset`/`sorane-xml` PDF/A-3 pipeline, DX & editor distribution, and maintainability |
| [ADR-001: Internal Workspace Crate Split](docs/adr-001-internal-workspace-crate-split.md) | Architecture evaluation and Stage B pre-flight audit for staging internal crate extraction while preserving `sorane-mark` SemVer `1.x` facade stability |
| [AI Directory (llms.txt)](docs/llms.txt) | Generated `llmstxt.org` directory covering all guides and references in `docs/` |
| [Changelog](CHANGELOG.md) | Release notes and unreleased changes |

Editor extensions and Draft 2020-12 JSON Schemas are maintained under [`editors/zed`](editors/zed/README.md), [`editors/vscode`](editors/vscode/README.md), and `schemas/` (`sorane-mark.toml.schema.json`, `options.schema.json`, `lint.schema.json`, `spec-suite.toml.schema.json`).

## Feature flags

| Feature set | Purpose |
| --- | --- |
| `default` (`standard-fences`, `browser-mockups`) | Standard diagram/spec renderers plus HTML/CSS PNG mockups |
| `standard-fences` | All standard diagram, map, calendar, canvas, RDF, terminal, reference, grammar, PlantUML, and specification renderers |
| `preview-server` | Enables the `sorane-preview` live HTTP preview binary |
| `lsp` | Enables the `sorane-lsp` language server binary |
| `mcp` | Enables the `sorane-mcp` offline Model Context Protocol stdio server binary |
| `wasm` / `wasm-fences` | Exposes full split `wasm-bindgen` entry points for WebAssembly builds |
| `wasm-lite` | Minimal render-only WebAssembly surface (`--no-default-features --features wasm-lite`) for lightweight browser viewers |
| `typst-preview` | Adds optional native Typst SVG rendering |
| `--no-default-features` | Core-only build (Markdown, metadata, math, Ruby, structured previews, patches/transcripts, SVG, QR, links, `analyze`, `lint`, `chunk`) |

## License

Licensed under either the [MIT license](LICENSE-MIT) or the [Apache License,
Version 2.0](LICENSE-APACHE), at your option.

The diagram dependencies have their own licenses and asset notices, including
[Oxmaid](https://github.com/oxmark/oxmaid), [charts-rs](https://github.com/vicanso/charts-rs),
and the bundled fonts in
[turbo-dom-layout](https://github.com/miaskiewicz/turbo-dom/tree/main/crates/turbo-dom-layout/assets/fonts).

The optional native Typst feature includes Typst's bundled fonts and its
Hayagriva dependency with the CSL archive. See the
[Typst assets notices](https://github.com/typst/typst-assets/blob/main/NOTICE)
and the [Hayagriva license notes](https://github.com/typst/hayagriva#license).
The standalone references module uses the repository's
[Sorane numeric style](src/bibliography.csl).
