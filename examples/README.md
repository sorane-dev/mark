# Runnable Examples

Every file in `examples/` can be previewed live in your browser with
`sorane-preview` or rendered/linted from the CLI with `sorane-render`.
See the [Syntax Quick Reference](../docs/syntax-reference.md) and
[soraneMark 記法完全ガイド](../docs/sorane-mark-guide.md) for the full
grammar and fence catalog.

## Included examples

| File | Demonstrates |
| --- | --- |
| [preview.md](preview.md) | Compact Japanese starter with Ruby, CSV preview, and unified diff preview |
| [publication-markup.md](publication-markup.md) | Front matter variables, `[TOC]`, Ruby, emphasis dots, tate-chu-yoko, MathML, callouts, merged tables, editions/CriticMarkup, cross-references, citations, `prompt`, `diff`, and `vtt` |
| [diagrams-and-charts.md](diagrams-and-charts.md) | Mermaid, PlantUML, charts (`bar`, `timeline`), OTel trace waterfall, GeoJSON map, JSON Canvas, packet bitfields, QR transparency, link card, ABNF, OpenAPI, SQL DDL, SARIF, and structured data |
| [security-incident.md](security-incident.md) | Japanese incident report with a timeline, evidence table, impact and sequence diagrams, STIX observables, and edition filtering |
| [domain-fences.md](domain-fences.md) | Domain fences: `amendment`, `egov-law`, `regex`, `tfplan`, `k8s`, `csp`, `dns`, `dockerfile`, `systemd`, `nginx`, `robots`, and `sitemap` |
| [v05-machine-readable.md](v05-machine-readable.md) | v0.5 compliance, legislation, API workflow, reliability, and AI specs (`oscal`, `csaf`, `slsa`, `akoma-ntoso`, `csvw`, `json-ld`, `arazzo`, `openslo`, `cloudevents`, `a2a-card`, `mcp-tools`, `aibom`) |
| [v06-semantic-specs.md](v06-semantic-specs.md) | v0.6 end-to-end semantic specification showcase (JSON-LD, `:::requirement`, typed cross-refs, `egov-law`, `decision-table` with FEEL tests, `rego`, `cedar`, `form-spec`, `dcat`, `dpia`, `ocds`, `bilingual`) |
| [gov-xml-showcase.md](gov-xml-showcase.md) | Japanese official XML showcase for `sorane-gov-xml` (`egov-xml`, `etax`, `tax-deduction`, `moj-touki`, `moj-map`, `edinet-xbrl`, `pmda-xml`, `jp-pint`, `fhir-xml`, `iso20022`, `jma-xml`, `egov-law-xml`, `gsi-gml`, `citygml`, `landxml`, `boring-xml`, `kml`, `xml_view` v2, and `gov-xml` fallback) |
| [typesetting-and-editors.md](typesetting-and-editors.md) | Paged Media / Vivliostyle & Typst showcase (front matter title page, `[TOC]`, Ruby/emphasis dots/tate-chu-yoko, inline paged footnotes, `:::pagebreak`, `:::page landscape`/`colophon`, cross-refs) |
| [publication-book/](publication-book/sorane-mark.toml) | Multi-chapter Vivliostyle / Web Publication book project (`sorane-mark.toml` `[publication]` + 3 ordered chapters `01-introduction.md`, `02-layout-and-notes.md`, `03-colophon.md`) |

## Commands

```sh
# Live preview with dark theme and background switcher (Auto / Light / Dark / Grid)
cargo run --locked --features preview-server --bin sorane-preview -- --theme assets/themes/dark.yaml --watch examples/domain-fences.md

# Live preview with editor sync and workspace confinement (for Zed / VS Code)
cargo run --locked --features preview-server --bin sorane-preview -- --editor-sync --workspace examples/publication-book examples/publication-book/01-introduction.md

# Render standalone HTML5 with bundled CSS or export AI-ready Markdown
cargo run --locked --bin sorane-render -- --standalone --theme assets/themes/light.yaml examples/publication-markup.md > publication.html
cargo run --locked --bin sorane-render -- --ai-markdown examples/v05-machine-readable.md

# Export paged-media standalone HTML, Vivliostyle publication bundle, or pure-Rust Typst source
cargo run --locked --bin sorane-render -- --standalone --title-page --inline-footnotes --sectionize --page-size B5 --spread --target-counter-pages --css-layer examples/typesetting-and-editors.md > typesetting-showcase.html
cargo run --locked --bin sorane-render -- --vivliostyle --out-dir dist-book/ examples/publication-book/
cargo run --locked --bin sorane-render -- --typst --typst-paper jis-b5 examples/typesetting-and-editors.md > typesetting-showcase.typ

# Extract semantic IR, build dependency graph, verify decision tables, and diff revisions
cargo run --locked --bin sorane-render -- --extract-specs-json examples/v06-semantic-specs.md
cargo run --locked --bin sorane-render -- --spec-graph-mermaid examples/v06-semantic-specs.md
cargo run --locked --bin sorane-render -- --verify-decisions-json examples/v06-semantic-specs.md
cargo run --locked --bin sorane-render -- --diff --fail-on-breaking examples/v05-machine-readable.md examples/v06-semantic-specs.md

# Inspect Japanese official XML files, validate xml_view JSON schemas, and list registered formats
cargo run --locked -p sorane-gov-xml --features cli -- inspect notice.xml --json
cargo run --locked -p sorane-gov-xml --features cli -- validate-view views/
cargo run --locked -p sorane-gov-xml --features cli -- list-formats --json

# Lint with domain profiles, check links/headings, and emit SARIF 2.1.0 across all examples
cargo run --locked --bin sorane-render -- --lint --deny-warnings examples/
cargo run --locked --bin sorane-render -- --lint --lint-profile gov-accessible --deny-warnings docs/ examples/v06-semantic-specs.md examples/typesetting-and-editors.md examples/gov-xml-showcase.md
cargo run --locked --bin sorane-render -- --lint-sarif examples/ > examples.sarif
```
