---
title: Themes, Design Tokens, and WebAssembly
description: Light/dark presets, DADS/Carbon/DTCG design token integration, dual-theme output, opt-in syntax highlighting, caching hooks, and split WebAssembly loading.
lang: en
section: Reference
---

# Themes, Design Tokens, and WebAssembly

Back to [README](../README.md) · [soraneMark 記法完全ガイド (日本語)](sorane-mark-guide.md).

Standalone light and dark theme presets (`light.yaml`, `dark.yaml`), PlantUML theming, and `Theme::is_dark()` adapt diagram surfaces and foreground accents cleanly across dark and light pages.

## Document themes

`Theme::from_yaml` accepts the Web fields of a Docs/Sites `tokens.yaml` file.
Use `render_with_theme` for scoped HTML and a separate `stylesheet`. Hosts can
select a theme using their own `design_system` mapping and load it before rendering.
The theme CSS covers document colors, links, callouts, font families, type scale,
and paragraph and heading spacing, and adapters theme Mermaid, charts, BPMN,
maps, canvases, grammars, PlantUML, and `arazzo preview layout=diagram` fences
(while keeping canvas backgrounds transparent and respecting explicit user
`skinparam` / `<style>` / `!theme` directives). `colors.chart` supplies colors inside chart
images and falls back to `colors.accents` if the chart palette is empty. Code colors
use `colors.code_text` and `colors.code_background`.

Ready-to-use, zero-dependency presets are bundled in
[light.yaml](../assets/themes/light.yaml) and [dark.yaml](../assets/themes/dark.yaml):

```sh
sorane-render --theme assets/themes/dark.yaml --standalone page.md > page.html
sorane-render --theme dark --standalone page.md > page.html
```

Built-in presets can also be constructed programmatically without reading disk files via `Theme::light()` and `Theme::dark()`, or passed to `sorane-render` and `sorane-preview` using `--theme light` / `--theme dark`.

The JSON output contains the normal document fields and `stylesheet.css` for a CSS
asset. Link the theme stylesheet after the base CSS. With `--theme` alone the
CLI emits the stylesheet inline before the themed fragment. `--fences-json`
also accepts `--theme` for batch chart rendering.

### Dual light/dark output (`--theme auto`)

For static sites and standalone HTML pages that adapt automatically to OS color preferences or explicit `[data-theme="light"]` / `[data-theme="dark"]` toggles, use `Theme::dual_stylesheet(&light, &dark)`, `render_with_theme_pair`, or `render_standalone_with_theme_pair`:

```sh
sorane-render --theme auto --standalone page.md > page.html
sorane-render --theme auto --theme-light light.yaml --theme-dark dark.yaml --standalone page.md > page.html
```

- **CSS variables and body**: `Theme::dual_stylesheet` emits `:where(.class)` rules for light mode, `@media (prefers-color-scheme: dark)` overrides (when no `[data-theme="light"]` attribute is active), and explicit `[data-theme="dark"]` overrides plus `color-scheme: light dark`. Standalone HTML mirrors these rules onto `body`.
- **Automatic `<picture>` diagram switching**: When light and dark renders of a single-`<img>` diagram differ only in their image URI, the output merges them into `<picture><source media="(prefers-color-scheme: dark)" srcset="..."><img ...></picture>`. Theme-invariant blocks such as QR codes are emitted once without duplication, and non-image theme-dependent HTML falls back to `.sorane-dual-light` and `.sorane-dual-dark` containers toggled by [sorane-mark.css](../assets/sorane-mark.css).

### Opt-in syntax highlighting

Standard code blocks keep `<pre><code class="language-...">` output by default. Opt in to zero-dependency syntax highlighting (`<pre class="sorane-code">` with `<span class="hl-*">` tokens) by setting `RenderOptions.highlight_code = true` or passing `--highlight`:

```sh
sorane-render --highlight --theme auto --standalone page.md > page.html
```

Standard fences also accept `title="..."` / `filename="..."` (emits `<figure class="sorane-code-block">` with header bar), line highlight ranges (`hl="2,4-6"`, ```` ```rust{2,4-6} ````, or ```` ```rust {2,4-6} ````), and copy-safe line numbers (`linenos`, `showLineNumbers`, `linenos=10`, `start=10`) powered solely by classes and `data-*` attributes. Multiline highlighted comments and strings split cleanly across lines.

Supported aliases cover `rust` (`rs`), `javascript`/`typescript` (`js`/`ts`/`jsx`/`tsx`), `python` (`py`), `go`, `c`/`cpp`/`java`/`csharp` (`cs`)/`kotlin` (`kt`)/`swift`, `ruby` (`rb`), `sh`/`bash`/`zsh`, `json`/`jsonc`, `yaml`/`yml`, `toml`, `hcl`/`terraform`/`tf`, `css`/`scss`, `html`/`xml`/`svg`, `markdown`/`md`, `dockerfile`/`containerfile`, `graphql`/`gql`, `protobuf`/`proto`, `sql`, and `diff`/`patch` (capped at 256 KiB per block, with full HTML escaping). Colors are controlled via `--sm-hl-*` custom properties in `sorane-mark.css` and `Theme::dual_stylesheet`.

### External color tokens

Use the [DADS mapping](../assets/themes/dads.yaml) with the Digital Agency's
`@digital-go-jp/design-tokens` v2.1.0 `dist/tokens.css` or `dist/tokens-simple.css`.

```sh
sorane-render --theme assets/themes/dads.yaml \
  --theme-tokens-css node_modules/@digital-go-jp/design-tokens/dist/tokens.css page.md
```

Use the [Carbon mapping](../assets/themes/carbon.yaml) with a Carbon theme exported
as `--cds-*` custom properties in a top-level `:root` rule. Select the White or
Gray 100 token set at export time to render a light or dark document. The same
`var(--name)` syntax works with [GOV.UK functional colours](https://design-system.service.gov.uk/styles/colour/)
and [USWDS design tokens](https://designsystem.digital.gov/design-tokens/) when
their Sass functions export the selected colors as custom properties. The importer reads top-level
`:root` declarations and resolves aliases, `var()` fallbacks, and opaque named or hex colors.
Supply one resolved palette per theme.

With `--theme-tokens-json FILE` or `ThemeTokenSource::Dtcg`, refer to color tokens
by name in the YAML. The importer resolves `{group.token}` aliases and supports
hex values and opaque DTCG `srgb` colors.

```yaml
colors:
  link: '{color.action}'
  chart: ['{color.series.blue}', '{color.series.green}']
```

Native and Wasm hosts pass local token data explicitly. In split Wasm use
`renderThemedJson(markdown, yaml, { format: "css", source: css })` or use
`format: "dtcg"` with JSON. The supplied palette and typography describe the
document, while page chrome and webfont delivery belong to the host.


## Extensibility, caching, and Web Component (`@sorane/mark`)

- **Unified builder (`Renderer`)**: `Renderer::new()` / `Renderer::with_options(&options)` combines `.theme(&t)`, `.theme_pair(&light, &dark)`, and `.render` / `.render_with_extensions` / `.render_standalone` into a single `Clone + Send + Sync` entry point returning `RenderedDocument`.
- **Rust custom fences and thread-safe cache**: implement `FenceRenderer` (or pass a
  closure) and attach `MemoryFenceCache`, `DiskFenceCache` (non-wasm persistent sharded cache),
  a `Mutex<C>` wrapper (`&Mutex<MemoryFenceCache>` / `&Mutex<DiskFenceCache>`) for multi-threaded
  `std::thread::scope` batches, or a custom `FenceCache` via `RenderExtensions`:
  - `Renderer::render_with_extensions`, `Renderer::render_standalone_with_extensions`
    (alongside the existing `render_*_with_extensions` free functions)
  - `fence_cache_key(source, info, theme)` computes a deterministic 128-bit
    SHA-256 key covering crate version, active feature flags, theme fingerprint,
    fence info, and source.
  - Custom renderers override `FenceRenderer::cache_key` to return a
    configuration-scoped key or `None` to bypass caching when state is opaque
    (used by `XmlFenceRenderer` and `@sorane/xml`; see the
    [Japanese Official XML and XSLT 1.0 Guide](https://github.com/sorane-dev/xml/blob/main/docs/gov-xml-guide.md)).
- **Core Wasm AI, chunking, export, catalog, and lint exports**: the core Wasm module exposes
  `export_ai_markdown_json`, `generate_llms_txt`, `chunks_json` / `chunksJson`,
  `resolve_markdown` / `resolveMarkdown`, `export_typst` / `exportTypst`,
  `export_xml2rfc_v3` / `exportXml2rfcV3`, `fence_catalog_markdown` / `fenceCatalogMarkdown`,
  `lint_rules_markdown` / `lintRulesMarkdown`, and `lint_json` / `lintJson`
  (accepting `LintProfile` names via `"profile"`). Standalone HTML rendering enables
  Schema.org JSON-LD auto-embedding (`StandaloneOptions.embed_json_ld`, disabled via
  `--no-json-ld`), Dublin Core metadata (`dcterms.language`, `dcterms.issued`,
  `dcterms.modified`), localized skip-link, and `@page` print/PDF-UA pagination CSS
  by default (`--no-print-styles` to omit print styles).
- **Specification Wasm exports**: when the `specifications` module is enabled, it
  additionally exposes `extract_specs_json`, `build_spec_graph_json`,
  `verify_decision_tables_json`, `diff_specs_json`, `export_law_xml`, and
  `diff_laws_to_amendment_yaml`.
- **Split Wasm hooks & `@sorane/mark` package**: `wasm/build.sh` produces a
  complete `@sorane/mark` ES module package (`./loader`, `./element`, `./css`, `./themes/*`).
  `renderJson`, `renderThemedJson`, `renderStandaloneHtml`, and `fenceHtml`
  accept `{ customFence, cache }` as an optional trailing `extensions` object,
  the `specifications` module exports `themed_fence_html` so `arazzo preview layout=diagram`
  renders with active theme colors across split Wasm builds, and
  `builtinThemeYaml(name)` exposes the embedded `"light"` / `"dark"` preset
  YAML from Rust (`Theme::builtin_yaml`).
- **Web Component (`<sorane-mark>`)**: import `@sorane/mark/element` to render
  Markdown in Shadow DOM with `sorane-mark.css` and `adoptedStyleSheets`
  theming, supporting `value`, `audience`, `manual-profile`, `heading-ids`,
  `critic-markup`, `targets`, `preserve-speaker-notes`,
  `theme="auto|light|dark"` (automatically tracking `matchMedia` preference changes),
  `theme-yaml`, `highlight`, `allow-safe-html`, `sectionize`, and `footnotes` attributes
  (and `targets`, `preserveSpeakerNotes`, `allowSafeHtml`, `sectionize`, `footnotes` JS properties),
  and `<script type="text/markdown">` children.


## Split WebAssembly for previews

With the Rust `wasm32-unknown-unknown` target and `wasm-bindgen-cli` 0.2.131
installed, build the loader and its modules from this checkout:

```sh
wasm/build.sh dist/markup-wasm
node scripts/report-wasm-sizes.mjs dist/markup-wasm --check-budgets
```

Serve the output directory with its subdirectories intact and use the
loader from an ES module. The output includes the preview stylesheet.
Node also supports importing the loader from the local filesystem.

```js
import { renderJson, fenceHtml, previewJson } from "./markup-wasm/loader.mjs";

const documentJson = await renderJson(markdown, optionsJson);
```

The loader first initializes the Markdown core. Rust reads the fenced
blocks and reports the modules they need. The loader fetches and initializes
each required module once, even when multiple aliases use it, and passes
the results back to Rust for normal document rendering. If a module or fence
fails, only that fence falls back to escaped source with an `invalid_fence`
diagnostic. `fenceHtml(source, info)` renders a standalone fence and rejects
on error. `previewJson(source, format)` uses the core module.

| Module | Renderers |
| --- | --- |
| `core` | Markdown, metadata, math, structured data previews, patches, transcripts, bibliography, raw SVG, QR, links, policy catalogs, sheets, `era-timeline`, `annotated-image` |
| `diagrams` | Mermaid, charts, OpenTelemetry trace waterfalls, ASCII diagrams, DOT, D2, DBML, BPMN, Structurizr, C4, WaveDrom, Protobuf, GraphQL |
| `maps` | GeoJSON, TopoJSON, GPX |
| `calendars` | iCalendar event tables |
| `canvases` | JSON Canvas diagrams |
| `rdf` | Turtle and N-Triples tables, SKOS vocabularies, and SHACL shape tables |
| `terminals` | ANSI and asciicast terminal snapshots |
| `references` | BibTeX and CSL-JSON bibliographies |
| `grammars` | ABNF, EBNF, and regular expression (`regex preview`) railroad diagrams and source |
| `plantuml` | PlantUML |
| `specifications` | OpenAPI, OpenAPI Overlay, OpenRPC, AsyncAPI, Arazzo (including themed SVG diagrams), CDDL (including themed SVG diagrams), JSON Schema, Table Schema, CycloneDX, SARIF, SPDX, OpenVEX, OSV, Sigma, OSCAL, CSAF, SLSA/in-toto, X.509/PEM/CSR, SD-JWT, COSE/CWT, DID, Verifiable Credentials, HAR / HTTP exchanges, OpenSLO, CloudEvents, A2A Agent Cards, MCP Tools, AI BOM, Akoma Ntoso, CSVW, JSON-LD, Gherkin, SQL DDL, decision tables (with FEEL verification), DMN, Rego/OPA, Cedar, AWS IAM policies, `form-spec`, `dcat`, `dpia`, `ocds`, `vpat`/`acr`, `bilingual`, amendment comparison tables, e-Gov / structured legal provisions, Terraform plans, Kubernetes manifests (including SVG topology), GitHub Actions & GitLab CI (including SVG DAGs), Docker Compose (including SVG service graphs), OpenTelemetry Collector (including SVG pipelines), Prometheus rules, CSP headers, DNS zone files, WireGuard (including SVG topology), SSH configs, Dockerfiles, systemd units, Nginx configs, robots.txt, security.txt, XML sitemaps and other specification previews |
| `browser-mockups` | PNG renderings of browser and window mockups |
| `lite` (`@sorane/mark/lite`) | Minimal render-only Wasm bundle (`--no-default-features --features wasm-lite`) exposing `render`, `renderHtml`, `renderJson`, and `builtinThemeYaml` for lightweight browser viewers |

### Typed High-Level TypeScript API & `@sorane/mark/lite`

Alongside the low-level `*Json` functions (`renderJson`, `lintJson`, `chunksJson`, etc.), `@sorane/mark` exports 14 ergonomic object-based wrappers (`render`, `renderThemed`, `selectBody`, `analyze`, `lint`, `chunks`, `exportAiMarkdown`, `extractSpecs`, `buildSpecGraph`, `verifyDecisionTables`, `diffSpecs`, `parseSlideDeck`, `jsonSchema`, `preview`) with full TypeScript interfaces in `wasm/loader.d.mts`. Pass `dialect` (`"canonical"` default, `"auto"`, `"legacy-v1"`, `"vfm"`, `"zenn"`, `"myst"`, `"obsidian"`, `"aozora"`, `"gfm-alerts"`) in `RenderOptions` / Wasm JSON options to opt in to transitional dialect pre-translation.

```ts
import { render, lint, chunks } from "@sorane/mark";

const doc = await render(source, { audience: "external", highlight_code: true });
const legacy = await render(source, { dialect: "auto" });
const report = await lint(source, { audience: "external" }, { profile: "standards" });
const rag = await chunks(source, { audience: "external" }, { max_chars: 1000, repeat_table_headers: true });
```

For lightweight browser viewers that only need sanitized HTML rendering without lint, specification extraction, Typst, or JSON Schema exports, import `@sorane/mark/lite`:

```ts
import { renderHtml } from "@sorane/mark/lite";

const html = await renderHtml(source, { audience: "external" });
```

### Offline Strict-CSP Browser Playground

A zero-CDN, Strict-CSP (`default-src 'self'`, zero `'unsafe-inline'`) browser playground lives under [`playground/`](../playground/README.md). Build the split Wasm bundle into `playground/dist` (`./wasm/build.sh playground/dist`) and serve `playground/` locally to test presets, `audience` isolation, themes, Spec IR, FEEL verification, AI Markdown, and RAG chunks completely client-side.

Deploy the loader and modules from the same build. The split loader is for
runtime previews. Sites can keep using the synchronous Rust CLI to embed
rendered fences at build time.

