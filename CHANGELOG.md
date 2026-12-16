# Changelog

All notable changes to `sorane-mark` are documented in this file. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.0] - 2026-12-17

- **Added:** `Renderer` builder API (`Renderer`, `RenderedDocument`), parallel incremental batch rendering, and Wasm bundle size reporting (`scripts/report-wasm-sizes.mjs`).
- **Added:** Single-source publishing integration (`ProfileConfig`, `targets`, `preserve-speaker-notes`) across `ProjectConfig`, CLI, linter, `sorane-lsp`, `sorane-preview`, and `<sorane-mark>` Web Component.
- **Added:** Authoring and layout extensions: container directives (`columns`, `cards`, `tabs`, `lead`, `center`), definition lists, code block attributes with expanded syntax highlighters, and `sorane-lsp` refactoring.
- **Added:** Composite `policy-sheet` / `overview-sheet` / `sheet` DSL extensions (`SheetImage`, `SheetCompare`, `SheetCompareSide`, `icon`, `style`, `chart`, `arch`, `arrow_label`) plus `era-timeline` / `policy-timeline` and `annotated-image` / `callout-image` fences with HTML and RAG plain-text output.
- **Fixed:** Guarded UTF-8 character boundaries on container directives in `sorane-preview` and `sorane-lsp`, and fixed macOS release runners with tag asset rebuild support.

## [0.3.0] - 2026-12-16

- **Added:** Single-source policy publishing with target-based content filtering, reusable Markdown includes and variables, policy catalogs and cross-references, overview sheets, and section and TOC directives. RAG export adds JSONL, referenced footnotes, sentence-aware overlap, repeated table headers, and plain-text expansion of structured blocks.
- **Added:** Legal and regular expression domain fences: `amendment` / `law-diff` comparison tables (新旧対照表) with grapheme-level `<ins>`/`<del>` diffs and Japanese `after-first` column ordering; DTD-safe `egov-law preview` / `law-provision preview` XML & YAML/JSON legal provisions with `article=` filtering and hanging-indent typography; and `regex preview` bounded pure-Rust railroad SVG diagrams.
- **Added:** Infrastructure, security, container, and web crawl preview fences: `tfplan preview` / `terraform-plan preview`, `k8s preview` / `kubernetes preview`, `csp preview`, `dns preview` / `zonefile preview`, `dockerfile preview` / `containerfile preview`, `systemd preview` / `systemd-unit preview`, `nginx preview`, `robots preview` / `robots-txt preview`, and `sitemap preview`, with automatic secret masking and static operational/security audits.
- **Added:** Fence language/attribute completion and header hover documentation in `sorane-lsp`, plus [Syntax Quick Reference](docs/syntax-reference.md), detailed domain-fence documentation in [diagrams-and-fences.md](docs/diagrams-and-fences.md), runnable showcase examples in [examples/](examples/README.md), and expanded Playwright transparency verification for `abnf preview` and `regex preview`.
- **Fixed:** Silenced `--no-default-features` `clippy::needless_bool` warning on `is_renderer_enabled` when `typst-preview` is disabled.
- **Added:** `Diagnostic.message` failure details preserved across native renderers, citations, and split Wasm (`SplitFenceValue::Error`); workspace-wide cross-file lint (`lint_workspace`, `broken-relative-link`); safe auto-fixing (`fix_lint`, `sorane-render --fix`); and shared project configuration (`ProjectConfig`, `sorane-mark.toml`, `--config`, `--no-config`) across CLI, preview, and LSP.
- **Added:** Dual light/dark theme support (`Theme::light()`, `Theme::dark()`, `Theme::dual_stylesheet`, `render_with_theme_pair`, `render_standalone_with_theme_pair`), automatic `<picture>` diagram switching with `.sorane-dual-light` / `.sorane-dual-dark` fallback, `<sorane-mark theme="auto|light|dark" highlight>` with `matchMedia` tracking and `@sorane/mark/themes/*` exports, plus `--theme auto|light|dark`, `--theme-light`, and `--theme-dark` in `sorane-render` / `sorane-preview`.
- **Added:** Opt-in, zero-dependency syntax highlighting (`RenderOptions.highlight_code`, `--highlight`) covering Rust, JS/TS, Python, Go, C/C++/Java, Shell, JSON/YAML/TOML, CSS/SCSS, HTML/XML/SVG, SQL, and Diff with `--sm-hl-*` CSS tokens.
- **Added:** Persistent sharded directory cache (`DiskFenceCache`, `--cache-dir`, `--no-cache`) with layered in-memory + disk lookup in `sorane-preview`, `@sorane/mark` package metadata & offline Node lifecycle checks, cross-platform binary & Wasm release workflow (`.github/workflows/release.yml`), deterministic adversarial fuzz/XSS suite (`tests/fuzz_robustness.rs`, `fuzz/`), and zero-dep `render_bench` benchmarks (`benches/render_bench.rs`).
- **Added:** Theme integration for PlantUML diagrams (adapting canvas/node/sequence styling while keeping transparent canvases and respecting explicit `skinparam`, `<style>`, and `!theme` directives), standalone `assets/themes/light.yaml` and `assets/themes/dark.yaml` presets, and `Theme::is_dark()`.
- **Added:** `sorane-preview` theme options (`--theme`, `--theme-tokens-css`, `--theme-tokens-json`), shared `MemoryFenceCache` reuse across `--watch` reloads, and an interactive `Auto` / `Light` / `Dark` / `Grid` preview background switcher.
- **Added:** Multi-file and recursive directory batch rendering in `sorane-render` with `--out-dir`, shared fence caching, and SARIF 2.1.0 lint output (`--lint-sarif`, `sorane_mark::sarif_log`).
- **Added:** Workspace indexing, `workspace/symbol`, cross-file completion/definition/hover navigation, and `textDocument/codeAction` quick fixes in `sorane-lsp`.
- **Changed:** Modularized `fence`, `chart`, and `lsp` internals into focused submodules; added runnable `--no-default-features`-compatible Rustdoc examples across core public APIs; split documentation into [docs/](README.md#documentation) and added Playwright visual transparency verification to CI.

## [0.2.1] - 2026-12-15

- **Changed:** Generated diagrams, charts, maps, canvases, and unauthored browser/window mockups render on transparent canvases by default.
- **Added:** Configurable QR transparency modes (`transparent=none|light|dark`, plus `white` and `black` aliases), preserving an opaque white quiet zone by default (`none`) while allowing transparent light modules (`light`) or transparent dark module cutouts (`dark`).
- **Added:** Host extension hooks (`FenceRenderer`, `FenceCache`, `MemoryFenceCache`, `RenderExtensions`, `fence_cache_key`) and split WebAssembly / `@sorane/mark` Web Component (`<sorane-mark>`).
- **Added:** Section-aware document chunking (`chunk`), edition-filtered/variable-expanded Markdown export (`resolve_markdown`), and standalone printable HTML5 output (`render_standalone`, `standalone_html_from_document`).
- **Added:** Read-only document analysis (`analyze`), publication quality linter (`lint`), and zero-dependency stdio language server (`sorane-lsp`).

## [0.2.0] - 2026-12-14

- **Added:** `BASE_CSS`, `CriticMarkup::Preserve`, and raw SVG fence rendering API (`render_fence` / `fence_html`).
- **Added:** Complete `charts-rs` chart catalog (column, bar, line, area, pie, doughnut, radar, scatter, histogram, heatmap, box plot, waterfall, funnel, sankey, treemap, sunburst, gauge, bullet, candlestick, gantt, timeline, calendar, stat/KPI, chord, tree, graph, polar, parallel, streamgraph, wordcloud) plus source-format dependency/outline diagrams.
- **Added:** OpenTelemetry trace waterfalls, GeoJSON/TopoJSON/GPX maps, iCalendar previews, JSON Canvas diagrams, RDF/SKOS/SHACL tables, ANSI/asciicast terminal snapshots, ABNF railroad diagrams, security/SBOM/API specification previews (`sarif`, `spdx`, `vex`, `cyclonedx`, `asyncapi`, `har`/`http-exchange`, `openapi`, `json-schema`, `gherkin`, `sql-ddl`), and packet/bitfield/config/CI previews.
- **Added:** Front matter variable substitution (`vars`), requirement traceability checks (`check_traceability`), link cards with local QR generation, and standards tables.

## [0.1.0] - 2026-12-13

- **Added:** Initial release of `sorane-mark`, `sorane-render`, `sorane-preview`, and WebAssembly builds with strict YAML/TOML front matter metadata, document editions (`audience`, `manual_profile`), CriticMarkup, MathML, Ruby and emphasis marks, structured data previews, CommonMark 0.31.2 and upstream parser corpus regression runners.
