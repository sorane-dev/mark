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

## Quick CLI, Preview, and LSP

Prebuilt archives for `sorane-render`, `sorane-preview`, and `sorane-lsp` (Linux, macOS, Windows) and the split `@sorane/mark` WebAssembly package are attached to tagged GitHub Releases alongside crates.io releases.

```sh
# Render a Markdown file, AI-ready Markdown, or batch site (shared defaults via sorane-mark.toml)
cargo run --locked -p sorane-mark --bin sorane-render -- page.md
cargo run --locked -p sorane-mark --bin sorane-render -- --ai-markdown page.md
cargo run --locked -p sorane-mark --bin sorane-render -- --theme auto --standalone --highlight --md-mirrors --llms-txt --cache-dir .sorane-cache --jobs 4 --out-dir dist/ docs/
cargo run --locked -p sorane-mark --bin sorane-render -- --vivliostyle --out-dir book/ docs/
cargo run --locked -p sorane-mark --bin sorane-render -- --typst page.md > page.typ

# Extract semantic spec IR, build dependency graphs, verify decisions, or diff revisions
cargo run --locked -p sorane-mark --bin sorane-render -- --extract-specs-json examples/v06-semantic-specs.md
cargo run --locked -p sorane-mark --bin sorane-render -- --spec-graph-mermaid examples/v06-semantic-specs.md
cargo run --locked -p sorane-mark --bin sorane-render -- --diff --fail-on-breaking before.md after.md

# Workspace lint across links/headings (optionally with a domain profile), auto-fix safe issues, and emit SARIF 2.1.0
cargo run --locked -p sorane-mark --bin sorane-render -- --lint --lint-profile gov-accessible --deny-warnings docs/
cargo run --locked -p sorane-mark --bin sorane-render -- --lint --fix docs/
cargo run --locked -p sorane-mark --bin sorane-render -- --lint-sarif docs/ > results.sarif

# Live browser preview with background switcher (Auto / Light / Dark / Grid) and optional editor sync
cargo run --locked --features preview-server --bin sorane-preview -- --theme auto --highlight --watch --editor-sync examples/preview.md

# Browser-free deterministic PDF typesetting (horizontal, vertical-rl JLREQ, 2D MathML, WebPub)
cargo run --locked -p sorane-typeset --features cli -- --auto-fonts --highlight --page-size A4 -o page.pdf page.md

# General-purpose XML security audit and Japanese official XML inspection / verification
cargo run --locked -p sorane-xml --features cli -- audit untrusted.xml --json
cargo run --locked -p sorane-gov-xml --features cli -- inspect notice.xml --json
cargo run --locked -p sorane-gov-xml --features cli -- verify signed-notice.xml --trust-anchor root.pem
cargo run --locked -p sorane-gov-xml --features cli -- list-formats --json

# Stdio Language Server Protocol server (LSP 3.17) and JSON Schema export
cargo run --locked --features lsp --bin sorane-lsp -- --options tests/fixtures/docs-options.json
cargo run --locked -p sorane-mark --bin sorane-render -- --schema config > sorane-mark.toml.schema.json
```

For standalone HTML pages styled with the bundled CSS without `render_standalone`, include [sorane-mark.css](assets/sorane-mark.css).

## Documentation

| Guide | Covers |
| --- | --- |
| [soraneMark 記法完全ガイド (Japanese Complete Guide)](docs/sorane-mark-guide.md) | CommonMark/GFM 基盤から日本語組版、エディション制御、全144種のフェンスブロック、意味構造 IR・依存グラフ・検証・差分、AI-Ready 出力、4 種の Lint プロファイルまで網羅した日本語総合ガイド |
| [Editions, Publication Markup, and References](docs/editions-and-publication.md) | YAML/TOML metadata, `audience`/`manual_profile`, CriticMarkup, variables, heading IDs, cross-references, citations, MyST/Obsidian/Docusaurus/Zenn syntax, prompts, diff/subtitle previews |
| [Diagrams, Charts, and Specification Fences](docs/diagrams-and-fences.md) | Mermaid, PlantUML, DOT, D2, C4, BPMN, Structurizr, charts, OTel traces, maps, iCalendar, JSON Canvas, RDF/SKOS/SHACL, terminals, grammars, compliance/API/cloud/AI/infra/PQC CBOM/JWT previews, Typst, structured data previews |
| [Syntax Quick Reference](docs/syntax-reference.md) | One-page cheatsheet covering all inline markup, edition/callout blocks, opt-in `preview` vs bare fences, and shared options |
| [Themes, Design Tokens, and WebAssembly](docs/themes-and-wasm.md) | `Theme::from_yaml`, standalone [light.yaml](assets/themes/light.yaml) / [dark.yaml](assets/themes/dark.yaml), DADS/Carbon/DTCG tokens, `FenceRenderer`/`MemoryFenceCache`, `<sorane-mark>` Web Component, split Wasm loader |
| [Pure Rust CSS Paged Media Typesetting (`sorane-typeset`)](crates/sorane-typeset/README.md) | Browser-free PDF engine (`MIT OR Apache-2.0`), CSS Paged Media spec ([docs/css-typesetting-spec.md](docs/css-typesetting-spec.md)), 2D MathML, `vertical-rl` JLREQ, named fonts/`@font-face`, hardened SVG/WebPub/MathML limits, CLI, `@sorane/typeset` WASM ([wasm/README.md](crates/sorane-typeset/wasm/README.md)), `sorane-preview` PDF export |
| [General-Purpose XML (`sorane-xml`) & Japanese Official XML (`sorane-gov-xml`)](docs/gov-xml-guide.md) | Clean-room XML security auditor (`audit_xml_security`, XXE/XInclude/XSLT/XSW), Content Disarm & Reconstruction (`disarm_xml`/`disarm_svg`/`disarm_zip`, SARIF 2.1.0), one-shot WASM pipeline (`process_document`), pure-Rust XSLT 1.0 Quirks-Mode sandbox, XMLDSig/XAdES/RFC 3161/PDF & opt-in `experimental-pqc` verification, typed geospatial/business IRs (FGD/DEM/PLATEAU/LandXML/EDINET/e-Tax), plus Japanese public-document facade & offline WebMCP viewer (`crates/sorane-gov-xml`, `@sorane/gov-xml`, `viewer.html`) and [showcase](examples/gov-xml-showcase.md) |
| [Japanese legislative typesetting](examples/legislation/README.md) | Five papers from a single amendment manuscript, paired old/new text, vertical columns, Japanese line and character grids |
| [CLI, Language Server, Live Preview, and Testing](docs/tooling-cli-lsp-preview.md) | `sorane-render` flags, semantic spec IR/graph/diff/law-XML/`xml2rfc v3` tools, Marp `split_slides`, AI Markdown/`llms.txt` export, `analyze`/`lint` profiles (`gov-accessible`/`agent-skill`/`madr`/`standards`)/SARIF, `sorane-lsp` workspace navigation & code actions, `sorane-preview` (with PDF export), `sorane-typeset`, `sorane-gov-xml`, test corpora, releases |
| [Runnable Examples](examples/README.md) | Ready-to-preview showcase documents (`publication-markup.md`, `diagrams-and-charts.md`, `domain-fences.md`, `v05-machine-readable.md`, `v06-semantic-specs.md`, `gov-xml-showcase.md`, `typesetting-and-editors.md`, `publication-book/`, `preview.md`) |
| [AI Directory (llms.txt)](docs/llms.txt) | Generated `llmstxt.org` directory covering all guides and references in `docs/` |
| [Changelog](CHANGELOG.md) | Release notes and unreleased changes |

Editor extensions and Draft 2020-12 JSON Schemas are maintained under [`editors/zed`](editors/zed/README.md), [`editors/vscode`](editors/vscode/README.md), and `schemas/` (`sorane-mark.toml.schema.json`, `options.schema.json`, `lint.schema.json`, `xml-view.schema.json`).

## Feature flags

| Feature set | Purpose |
| --- | --- |
| `default` (`standard-fences`, `browser-mockups`) | Standard diagram/spec renderers plus HTML/CSS PNG mockups |
| `standard-fences` | All standard diagram, map, calendar, canvas, RDF, terminal, reference, grammar, PlantUML, and specification renderers |
| `preview-server` | Enables the `sorane-preview` live HTTP preview binary |
| `lsp` | Enables the `sorane-lsp` language server binary |
| `wasm` / `wasm-fences` | Exposes `wasm-bindgen` entry points for WebAssembly builds |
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
