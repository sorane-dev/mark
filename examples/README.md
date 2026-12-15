# Runnable Examples

Every file in `examples/` can be previewed live in your browser with
`sorane-preview` or rendered/linted from the CLI with `sorane-render`.
See the [Syntax Quick Reference](../docs/syntax-reference.md) for the full
grammar and fence catalog.

## Included examples

| File | Demonstrates |
| --- | --- |
| [preview.md](preview.md) | Compact Japanese starter with Ruby, CSV preview, and unified diff preview |
| [publication-markup.md](publication-markup.md) | Front matter variables, `[TOC]`, Ruby, emphasis dots, tate-chu-yoko, MathML, callouts, merged tables, editions/CriticMarkup, cross-references, citations, `prompt`, `diff`, and `vtt` |
| [diagrams-and-charts.md](diagrams-and-charts.md) | Mermaid, PlantUML, charts (`bar`, `timeline`), OTel trace waterfall, GeoJSON map, JSON Canvas, packet bitfields, QR transparency, link card, ABNF, OpenAPI, SQL DDL, SARIF, and structured data |
| [domain-fences.md](domain-fences.md) | Domain fences: `amendment`, `egov-law`, `regex`, `tfplan`, `k8s`, `csp`, `dns`, `dockerfile`, `systemd`, `nginx`, `robots`, and `sitemap` |

## Commands

```sh
# Live preview with dark theme and background switcher (Auto / Light / Dark / Grid)
cargo run --locked --features preview-server --bin sorane-preview -- --theme assets/themes/dark.yaml --watch examples/domain-fences.md

# Render standalone HTML5 with bundled CSS
cargo run --locked --bin sorane-render -- --standalone --theme assets/themes/light.yaml examples/publication-markup.md > publication.html

# Lint and emit SARIF 2.1.0 across all examples
cargo run --locked --bin sorane-render -- --lint --deny-warnings examples/
cargo run --locked --bin sorane-render -- --lint-sarif examples/ > examples.sarif
```
