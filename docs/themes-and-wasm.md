# Themes, Design Tokens, and WebAssembly

Back to [README](../README.md).

Standalone light and dark theme presets (`light.yaml`, `dark.yaml`), PlantUML theming, and `Theme::is_dark()` adapt diagram surfaces and foreground accents cleanly across dark and light pages.

## Document themes

`Theme::from_yaml` accepts the Web fields of a Docs/Sites `tokens.yaml` file.
Use `render_with_theme` for scoped HTML and a separate `stylesheet`. Hosts can
select a theme using their own `design_system` mapping and load it before rendering.
The theme CSS covers document colors, links, callouts, font families, type scale,
and paragraph and heading spacing, and adapters theme Mermaid, charts, BPMN,
maps, canvases, grammars, and PlantUML fences (while keeping canvas backgrounds
transparent and respecting explicit user `skinparam` / `<style>` / `!theme`
directives). `colors.chart` supplies colors inside chart
images and falls back to `colors.accents` if the chart palette is empty. Code colors
use `colors.code_text` and `colors.code_background`.

Ready-to-use, zero-dependency presets are bundled in
[light.yaml](../assets/themes/light.yaml) and [dark.yaml](../assets/themes/dark.yaml):

```sh
sorane-render --theme assets/themes/dark.yaml --standalone page.md > page.html
```

The JSON output contains the normal document fields and `stylesheet.css` for a CSS
asset. Link the theme stylesheet after the base CSS. With `--theme` alone the
CLI emits the stylesheet inline before the themed fragment. `--fences-json`
also accepts `--theme` for batch chart rendering.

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

- **Rust custom fences and cache**: implement `FenceRenderer` (or pass a
  closure) and attach `MemoryFenceCache` (or a custom `FenceCache`) via
  `RenderExtensions`:
  - `render_with_extensions`, `render_with_theme_and_extensions`, and
    `render_standalone_with_extensions`
  - `fence_cache_key(source, info, theme)` computes a deterministic 128-bit
    FNV-1a key covering crate version, theme fingerprint, fence info, and source.
- **Split Wasm hooks & `@sorane/mark` package**: `wasm/build.sh` produces a
  complete `@sorane/mark` ES module package (`./loader`, `./element`, `./css`).
  `renderJson`, `renderThemedJson`, `renderStandaloneHtml`, and `fenceHtml`
  accept `{ customFence, cache }` as an optional trailing `extensions` object.
- **Web Component (`<sorane-mark>`)**: import `@sorane/mark/element` to render
  Markdown in Shadow DOM with `sorane-mark.css` and `adoptedStyleSheets`
  theming, supporting `value` / `audience` / `manual-profile` / `heading-ids` /
  `critic-markup` / `theme-yaml` attributes and `<script type="text/markdown">`
  children.


## Split WebAssembly for previews

With the Rust `wasm32-unknown-unknown` target and `wasm-bindgen-cli` 0.2.128
installed, build the loader and its modules from this checkout:

```sh
wasm/build.sh dist/markup-wasm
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
| `core` | Markdown, metadata, math, structured data previews, patches, transcripts, bibliography, raw SVG, QR, links |
| `diagrams` | Mermaid, charts, OpenTelemetry trace waterfalls, ASCII diagrams, DOT, D2, DBML, BPMN, Structurizr, C4, WaveDrom, Protobuf, GraphQL |
| `maps` | GeoJSON, TopoJSON, GPX |
| `calendars` | iCalendar event tables |
| `canvases` | JSON Canvas diagrams |
| `rdf` | Turtle and N-Triples tables, SKOS vocabularies, and SHACL shape tables |
| `terminals` | ANSI and asciicast terminal snapshots |
| `references` | BibTeX and CSL-JSON bibliographies |
| `grammars` | ABNF and regular expression (`regex preview`) railroad diagrams and source |
| `plantuml` | PlantUML |
| `specifications` | OpenAPI, AsyncAPI, JSON Schema, Table Schema, CycloneDX, SARIF, SPDX, OpenVEX, HAR / HTTP exchanges, Gherkin, SQL DDL, decision tables, DMN, amendment comparison tables, e-Gov / structured legal provisions, Terraform plans, Kubernetes manifests, CSP headers, DNS zone files, Dockerfiles, systemd units, Nginx configs, robots.txt, XML sitemaps and other specification previews |
| `browser-mockups` | PNG renderings of browser and window mockups |

Deploy the loader and modules from the same build. The split loader is for
runtime previews. Sites can keep using the synchronous Rust CLI to embed
rendered fences at build time.
