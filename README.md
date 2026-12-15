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

`parse_metadata` reads a standalone YAML or TOML mapping using the same rules as
front matter. For a Markdown document, start with `---` for YAML or `+++` for
TOML and close the block with the same delimiter on its own line. YAML also accepts
`...` as its closing delimiter. A line within
a TOML multiline string belongs to that value. A block with a delimiter-looking
line inside a value requires an actual closing delimiter outside the string.
Malformed delimited metadata is an error. An opening with no delimiter-looking
closing line remains part of the Markdown. UTF-8 BOM and CRLF are supported.

YAML uses strict indentation and YAML 1.2 Core boolean spellings. Values such
as `off` and `yes` stay strings, as in existing Sites settings. Metadata uses a
single mapping. YAML aliases, duplicate keys, merges, and custom tags are
rejected. TOML dates and times become strings in the structured result, and
non-finite floats are rejected.

## Use from the command line

Install `sorane-render` from the source repository with Rust 1.96 or newer:

```sh
cargo install --locked --git https://github.com/sorane-dev/mark --bin sorane-render
```

From a local checkout:

```sh
cargo run --locked -p sorane-mark --bin sorane-render -- page.md
cargo run --locked -p sorane-mark --bin sorane-render -- --json page.md
```

With `-` or no input path, the command reads from standard input. Supply a JSON
file with `--options FILE` to resolve glossary terms, linked notes, images,
and external bibliographies. The [`options.json` test
fixture](tests/fixtures/options.json) shows its structure. The `wasm` feature
exports `render_json(source, options_json)` when targeting `wasm32-unknown-unknown`.
The JSON result is the same as the native CLI output with `--json`.
For standalone HTML pages, include [sorane-mark.css](assets/sorane-mark.css)
for Japanese composition and fence styles.

## Document editions

For a public handout, pin the audience and training profile in the host. Pass
this JSON to `sorane-render --options public.json page.md`,
`sorane-preview --options public.json --watch page.md` or the Wasm renderer.

```json
{ "audience": "external", "manual_profile": "student" }
```

An explicit host setting overrides the corresponding front matter key. Otherwise
Mark reads the key from YAML or TOML. When both are absent Mark defaults to
`external` and `student`. Set `audience: internal` and `manual_profile: instructor`
to see both sets of restricted material. Public builds that accept author-supplied
front matter should always pass the public settings explicitly.

| Markdown | External or student edition | Internal or instructor edition |
| --- | --- | --- |
| `:::internal-only` | Omit | Include the body |
| `:::redacted` or `[redacted: text]` | Show `[REDACTED]` | Include the body or text |
| `:::answer` | Show `[ 解答欄 ]` | Include the answer |
| `:::instructor-only` | Omit | Include the body |

The first two rows use `audience`, the last two use `manual_profile`. Put the
container opener and closing `:::` on their own lines. Inline redactions must
close on the same line. Normal code examples remain literal. Wrap an entire
code fence in a restricted container to hide its source. An unclosed control
or an unknown profile needed by a control fails rendering with a byte offset.

Mark renders the handout. It includes `:::handout` and `:::doc-only` bodies,
omits `:::notes` and `:::speaker-notes`, and drops presenter comments starting
a line in Marp decks. See the [handout example](tests/fixtures/compatibility/editions.md).

Selection happens before building the table of contents, collecting headings
and fences, or requesting split Wasm modules. Front matter remains in the JSON
result. Keep private data out of metadata and publish only the selected output.
Hosts that separately index the original source or submit standalone fences
must apply the same selection themselves.

### Tracked changes and comments

The default publication accepts CriticMarkup edits. Set `critic_markup` in
the host's JSON options or `RenderOptions::critic_markup` in Rust. This is a
host-only choice. Front matter such as `track_changes: true` cannot enable
review output.

| Source | `accept` (default) | `reject` | `review` |
| --- | --- | --- | --- |
| `{++担当: 追記++}` | 追記 | Omit | Insertion with author |
| `{--旧文--}` | Omit | 旧文 | Deletion |
| `{~~旧~>新~~}` | 新 | 旧 | Deletion followed by insertion |
| `{>>担当: 要確認<<}` | Omit | Omit | Comment with author |
| `{==注目==}` | 注目 | 注目 | Highlight |

For insertions, deletions and comments, separate an optional author from the
text with a colon and a space. Times like `10:30` and URLs keep their colons.
Use a code span or a fenced code block for literal examples. Code and math
are left alone. Changes may span lines and nest up to 32 levels. An unclosed
change or a substitution without exactly one `~>` stops rendering and
selection with the original UTF-8 byte position.

```sh
sorane-render tests/fixtures/compatibility/revisions.md
sorane-render --options tests/fixtures/reject-options.json tests/fixtures/compatibility/revisions.md
sorane-preview --options tests/fixtures/review-options.json --watch tests/fixtures/compatibility/revisions.md
```

Use `accept` or `reject` for publishing and indexing. Mark applies audience
restrictions before selecting revisions and checks the resulting Markdown
again for newly exposed restrictions. Only the selected text contributes to
headings, citations, diagrams and search results.

**Review output includes earlier text, authors and comments.** In this mode
`select_body` returns the visible manuscript with its CriticMarkup intact.
The HTML preview shows changed content as escaped text, including any Markdown
syntax inside it. If a change occurs in a structural position such as a link
destination, the preview shows the annotated Markdown source for the whole
document, reports `review_source` and skips all fence renderers.


### Indexing the selected body

Use `select_body(source, &options)` in Rust, `select_body_json` in Wasm, or
`selectBodyJson` in the split loader to get the Markdown body without metadata.
This step runs before MyST normalization and does not render any fences.

```sh
sorane-render --select-json --options tests/fixtures/docs-options.json page.md
```

The JSON contains `text` and `spans`. Each span maps a copied byte range
`[start, end)` in `text` to the original file starting at `source_start`,
including any BOM and front matter. Use UTF-8 byte positions in all hosts.
Inserted placeholders and separators have no source span. In Rust,
`SelectedBody::source_offset` returns `None` for those bytes.

### Document analysis and linting

Use `analyze(source, &options)` and `lint(source, &options, &lint_options)` in
Rust, `analyze_json` / `lint_json` in Wasm, or `analyzeJson` / `lintJson` in the
split loader to inspect document structure and check publication quality without
altering CommonMark rendering.

```sh
sorane-render --analyze-json --options tests/fixtures/docs-options.json page.md
sorane-render --lint --deny-warnings --options tests/fixtures/docs-options.json docs/
sorane-render --lint-json --lint-config lint.json page.md
sorane-render --lint-sarif --deny-warnings docs/ > results.sarif
```

`--lint`, `--lint-json`, and `--lint-sarif` (SARIF 2.1.0, backed by
`sorane_mark::sarif_log`) accept single files, `-` for stdin, or multiple
files/directories (recursively traversing `.md` / `.markdown` files while
skipping hidden directories, `target`, and `node_modules`). They exit non-zero
on error-level issues (and on warnings when `--deny-warnings` is set).
`--lint-config FILE` accepts JSON `LintOptions` to override rule severities
(`"off"`, `"info"`, `"warning"`, `"error"`), toggle `include_render_diagnostics` /
`check_fences`, or add `custom_secret_patterns`.

| Rule | Default | Checks |
| --- | --- | --- |
| `heading-level-skip` | `warning` | Heading level jumps such as `h2` to `h4` |
| `duplicate-heading` | `warning` | Repeated heading text in the selected edition |
| `broken-fragment-link` | `error` | Document `#fragment` links with no matching heading, label, footnote, or citation ID |
| `unused-footnote` | `warning` | Footnote definitions without references |
| `render-diagnostic` | per kind | Renderer diagnostics (`InvalidFence`, `UnsafeUrl`, `UnresolvedReference`, etc.) |
| `missing-image-alt` | `warning` | Images or MyST `{figure}` directives missing `alt` text |
| `missing-diagram-alt` | `warning` | Visual diagram, chart, map, canvas, grammar, or SVG fences missing `alt=` |
| `empty-link-text` | `error` | Markdown links with empty accessible text |
| `generic-link-text` | `info` | Generic link text such as `here` or `こちら` |
| `empty-table-header` | `warning` | Empty table header cells not covered by `colspan` / `vmerge` |
| `draft-marker` | `warning` | Prose `TODO` / `FIXME` / `TBD` / `WIP` / `XXX` / `社内限` etc. in `external` editions |
| `potential-secret` | `error` | Exposed private key headers, tokens, or `custom_secret_patterns` in `external` editions |

#### Language server (`sorane-lsp`)

Build or run the stdio Language Server Protocol (LSP 3.17, UTF-16 positions)
binary with the `lsp` feature:

```sh
cargo run --locked --features lsp --bin sorane-lsp -- --options tests/fixtures/docs-options.json
```

`sorane-lsp` accepts `--options FILE` (`RenderOptions`), `--lint-config FILE`
(`LintOptions`), and `initialize` / `workspace/didChangeConfiguration` /
`workspace/didChangeWorkspaceFolders` settings. When initialized with workspace
roots (`workspaceFolders` / `rootUri` / `rootPath`), it indexes Markdown files
with live overlays for unsaved editor buffers. It provides live
`publishDiagnostics`, nested `documentSymbol` outlines, workspace-wide
`workspace/symbol` search, same-file and cross-file `completion` (`#` headings/labels,
`@` cross-references, `[[term:` glossary entries, `[[` / `[[note#` workspace notes,
`](` / `](path#` relative links, `[@` citations, `{{` front-matter variables),
`definition` and `hover` across workspace files, and `textDocument/codeAction`
(`quickfix`) edits for lint issues (`heading-level-skip`, `duplicate-heading`,
`broken-fragment-link`, `unused-footnote`, `missing-image-alt`,
`missing-diagram-alt`, `empty-link-text`, `draft-marker`, `potential-secret`).

### Multi-output exports (chunks, resolved Markdown, standalone HTML)

- **Edition-safe chunking**: `chunk(source, &options, &chunk_options)` (Wasm
  `chunks_json` / `chunksJson`) splits the selected edition into section-aware
  chunks with `heading_path` breadcrumbs, clean plain text, `TextSpan` source
  mapping, and optional `max_chars` block-boundary splitting. Private blocks such
  as `:::internal-only` and `[redacted: ...]` are excluded before chunking.
- **Resolved Markdown**: `resolve_markdown(source, &options, &resolve_options)`
  (Wasm `resolve_markdown` / `resolveMarkdown`) emits edition-filtered,
  CriticMarkup-applied, variable-expanded Markdown.
- **Standalone printable HTML**: `render_standalone(source, &options, theme, &standalone_options)`
  and `standalone_html_from_document` (Wasm `render_standalone_html` /
  `renderStandaloneHtml`) emit a complete `<!DOCTYPE html>` document bundling
  `BASE_CSS`, optional theme CSS, and `@media print` pagination styles.
- **Batch export (`--out-dir DIR`)**: `sorane-render` can export whole directories
  or file lists to `--out-dir` with `--standalone`, `--chunks-json`,
  `--resolved-markdown`, or default/themed HTML, sharing a `MemoryFenceCache`
  across rendered files.

```sh
sorane-render --chunks-json --max-chunk-chars 1200 --options public.json page.md
sorane-render --resolved-markdown --keep-front-matter --options public.json page.md
sorane-render --standalone --theme assets/themes/dads.yaml \
  --theme-tokens-css node_modules/@digital-go-jp/design-tokens/dist/tokens.css \
  --out-dir dist/ docs/
```

### Extensibility, caching, and Web Component (`@sorane/mark`)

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

## Front matter variables

Put reusable values in the `vars` mapping in YAML or TOML front matter.
For example, `vars: { release: { version: "2.1" } }` supplies
`{{vars.release.version}}` and `{{release.version}}` in the Markdown body.
Mark substitutes single-line strings, numbers and booleans, including in
fence bodies. Unknown keys and escaped placeholders stay literal. Values
are inserted once as Markdown or fence source. Mark checks public-content
restrictions again after expansion. Substituted bytes have no source span.
An expansion that inserts more than 1 MiB produces an error.

## Heading IDs

The default `heading_ids: "sites"` preserves published Sites URLs. For a Docs
manuscript, use [docs-options.json](tests/fixtures/docs-options.json) with
`--options`, or set `RenderOptions::heading_ids` to `HeadingIds::Docs` in Rust.
The Docs profile keeps Unicode letters, numbers, combining marks and underscores.
Each ASCII space becomes a hyphen. Explicit targets take precedence in both
profiles. Mark uses `section` for an otherwise empty ID and reserves footnote IDs.

| Heading sequence | Sites | Docs |
| --- | --- | --- |
| Three headings named 受付 | `受付`, `受付-2`, `受付-3` | `受付`, `受付-1`, `受付-2` |
| A - B | `a-b` | `a---b` |
| Über Cafe | `ber-cafe` | `über-cafe` |

Choose the same profile for preview, publishing, and indexing. Check existing
fragment links before switching a published site. A link to `#受付-2` goes to
different headings in the two profiles. Use explicit IDs for permanent links.

## Figure numbers and citations

In the [academic example](tests/fixtures/compatibility/academic.md),
`@fig:flow` links to `システム構成図 {#fig:flow}`. Labels at the end of a
paragraph or on a heading may use `fig:`, `tbl:`, `eq:` or `sec:` followed by
ASCII letters, digits, underscores or hyphens. Each kind has its own counter.
Section headings keep their titles. Use `lang: ja` for Japanese labels and
`lang: en` for English. Without a language, Mark checks the selected source
for kana or kanji. References can precede their targets. Missing or ambiguous
targets retain the reference text and produce `unresolved_reference` or
`duplicate_label` diagnostics with original UTF-8 offsets.

With the `references` feature, a citation such as `[@knuth1984, p. 99; @guide]`
activates plain `bib`, `bibtex` and `csl-json` fences anywhere in the selected
document. Keys may contain ASCII letters, digits, `_`, `-` and `.`. The list
includes cited entries in first-use order. Insert `::: bibliography` in its
own paragraph to place it manually. Otherwise Mark adds a References heading
and list at the end. Code, link labels, image descriptions, math and escaped
examples do not activate citation processing.

| Front matter | Inline example |
| --- | --- |
| `citation_style: ieee` (default) | `[1, p. 99]` |
| `citation_style: apa` | `(Knuth, 1984, p. 99)` |
| `citation_style: sist02` | `1), p. 99` |

These are Docs-compatible inline conventions. Sorane's bundled CSL styles
format the entries. To supply an external source, set `bibliography: library.bib`
and pass its contents in `RenderOptions.bibliographies` or the CLI options JSON.

```json
{
  "bibliographies": {
    "library.bib": "@book{guide, title={Reading guide}, author={Smith, Kim}, year={2004}}"
  }
}
```

The host controls which files are available. Mark looks up the exact key
(`.bib` or `.bibtex` for BibTeX, `.json` for CSL-JSON) without opening files
or fetching URLs. A missing or invalid host source reports
`invalid_bibliography` at the start of the document. Conflicting keys across
sources get no link. Unknown keys in a declared bibliography produce
`unresolved_citation`. The original inline fences remain in `Document.fences`.
A leading `bibtex preview` or `csl-json preview` explicitly selects the
source-order list, including uncited records.


## Live browser preview

Open [examples/preview.md](examples/preview.md) in Zed from this checkout.
Run `task: spawn` and choose **soraneMark: Preview**. The [project task](.zed/tasks.json)
runs Cargo from the worktree root and reads the active file path from
`ZED_FILE`. Save the file to update the browser. Stop the task with Ctrl+C
in its terminal before switching files.

From a terminal, run:

```sh
cargo run --locked --features preview-server --bin sorane-preview -- --watch examples/preview.md
```

For other projects, install with
`cargo install --locked --path . --features preview-server --bin sorane-preview`.
Then run `sorane-preview --watch FILE` or add this task to your Zed task list:

```json
[
  {
    "label": "soraneMark: Preview",
    "command": "sorane-preview",
    "args": ["--watch", "--zed-file"]
  }
]
```

The native server prints a random loopback URL and opens your default browser.
Use `--no-open` to open it manually. Without `--watch`, the server keeps the
initial snapshot until Ctrl+C. With `--watch`, the page checks file modification
time and size every 500 ms. A parse error leaves the last successful view in place.
Only saved changes to the selected file are tracked.

JSON, JSONL, YAML, TOML, CSV, TSV and XML files use structured previews.
Other extensions default to Markdown. The preview uses the bundled CSS and optionally applies
`--theme FILE` alongside `--theme-tokens-css FILE` or `--theme-tokens-json FILE`
(for example `--theme assets/themes/dark.yaml`). It reads an optional
`--options FILE` once at startup. Under `--watch`, unchanged diagram and fence
blocks are reused via `MemoryFenceCache`. The preview header includes an `Auto` /
`Light` / `Dark` / `Grid` background switcher to inspect transparent SVG and
PNG assets across surfaces. It serves no neighboring files and only loads
embedded data images.

To run the browser regression after building the binary, use `npm ci`,
`npx playwright install chromium` and `node scripts/test-preview.mjs`.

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
[light.yaml](assets/themes/light.yaml) and [dark.yaml](assets/themes/dark.yaml):

```sh
sorane-render --theme assets/themes/dark.yaml --standalone page.md > page.html
```

The JSON output contains the normal document fields and `stylesheet.css` for a CSS
asset. Link the theme stylesheet after the base CSS. With `--theme` alone the
CLI emits the stylesheet inline before the themed fragment. `--fences-json`
also accepts `--theme` for batch chart rendering.

### External color tokens

Use the [DADS mapping](assets/themes/dads.yaml) with the Digital Agency's
`@digital-go-jp/design-tokens` v2.1.0 `dist/tokens.css` or `dist/tokens-simple.css`.

```sh
sorane-render --theme assets/themes/dads.yaml \
  --theme-tokens-css node_modules/@digital-go-jp/design-tokens/dist/tokens.css page.md
```

Use the [Carbon mapping](assets/themes/carbon.yaml) with a Carbon theme exported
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

## Publication markup

- MyST code and colon fences support `{figure}`, `{math}` and admonitions such
  as `{note}` and `{warning}`. Figures support alt text, fixed dimensions,
  alignment and a Markdown caption. A unique label on a figure, formula or
  heading is a target for `{ref}` with explicit link text.
- Obsidian `[[Note#Heading|Link text]]` and `![[images/chart.png|120x80]]`
  accept URLs supplied by the host. Set `note_links` using lowercase note names
  or paths without a final `.md`. Each note has an `href` and a `headings` map
  from heading names or IDs to their published fragments. Set `image_links`
  using the attachment paths written in the source. Unresolved links and images
  remain visible as Markdown text.
- GFM table cells support `colspan`, `vmerge:start`, `vmerge:continue` and
  `nested-table` comments. Within a nested-table comment, write `<br>` between
  inner rows and escape inner pipes as `\|`. Tables can nest up to eight levels
  below the outer table.

### Docusaurus and Zenn manuals

Start a container on its own line and close it with at least as many colons.
Use a longer delimiter around nested blocks. An alert keeps its label and
shows an optional title in bold. Both `:::tip Save` and `:::tip[Save]` work.

| Opening line | Default label |
| --- | --- |
| `:::info`, `:::note`, `:::message` | NOTE |
| `:::tip` | TIP |
| `:::warning`, `:::caution` | WARNING |
| `:::danger`, `:::message alert` | CAUTION |

MyST `:::{caution}` retains its CAUTION label. Use `:::details` with a
plain-text title for a section the reader can expand. The contents are
included in the HTML even when the section is closed. Apply the publication
controls above to exclude private material.

```markdown
::::details Keyboard shortcuts
:::tip[Save]
Press <kbd>Ctrl</kbd>+<kbd>S</kbd> to save the current file.
:::
::::
```

Inline `<kbd>` pairs around plain text on one line produce keyboard labels
such as `[Ctrl]+[S]` in the document, headings and table of contents. Mark
generates the HTML from the escaped label. Tags with attributes, incomplete
pairs and code examples stay literal.

### Prompts

Use a `prompt` fence for plain text a reader can paste into an assistant.
The optional `title="…"` labels the block. The renderer preserves the text and
escapes HTML. A host can offer a copy button on the rendered block.

~~~markdown
```prompt title="Compare two TLS observations"
List the negotiated key exchange group and the server authentication signature
for each connection. Mark any field that is missing from the output.
```
~~~

### Patch and subtitle previews

Use the `preview` flag to publish a unified patch or a text transcript.
Each fence accepts an optional `title="…"`.

~~~markdown
```diff preview title="Reception guide"
--- old.txt
+++ new.txt
@@ -1 +1 @@
-Bring your receipt.
+Bring your reception number.
```

```vtt preview title="Reception desk"
WEBVTT

00:01.000 --> 00:04.500
<v Clerk>Please keep your reception number.</v>
```
~~~

- `diff preview` and `patch preview` show unified hunks with separate old
  and new line numbers. Git file headers, metadata such as renames, and
  missing final newlines are shown. Combined merge diffs and Git binary
  patch payloads fall back to fenced source.
- `vtt preview` (also `webvtt preview`) and `srt preview` produce selectable
  text with time ranges, line breaks, and basic cue formatting. WebVTT voice
  names are shown as text. WebVTT style, region, and placement instructions
  apply to video playback and are skipped for the transcript.

These previews use the core Rust module and work with
`--no-default-features`. In Sites builds, enable native fences and supply
`sorane-render` to publish the HTML. A normal language fence without
`preview` stays a code block.

Format references include [Git patch format](https://git-scm.com/docs/diff-format#_generating_patch_text_with_p),
[WebVTT](https://www.w3.org/TR/webvtt/), and the
[Library of Congress description of SRT](https://www.loc.gov/preservation/digital/formats/fdd/fdd000569.shtml).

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
| `grammars` | ABNF railroad diagrams and source |
| `plantuml` | PlantUML |
| `specifications` | OpenAPI, AsyncAPI, JSON Schema, Table Schema, CycloneDX, SARIF, SPDX, OpenVEX, HAR / HTTP exchanges, Gherkin, SQL DDL, decision tables, DMN and other specification previews |
| `browser-mockups` | PNG renderings of browser and window mockups |

Deploy the loader and modules from the same build. The split loader is for
runtime previews. Sites can keep using the synchronous Rust CLI to embed
rendered fences at build time.

## Structured data previews

`preview(source, PreviewFormat)` returns an HTML table and its format.
The CLI takes `--format json|jsonl|yaml|toml|csv|tsv|xml`. The aliases
`ndjson`, `yml`, and `tab` are also accepted. With `--json` it serializes
the same result as the `preview_json(source, format)` Wasm export.

Use a format name followed by `preview` to embed one of these tables in Markdown.
An invalid preview falls back to escaped code and produces an
`invalid_structured_preview` diagnostic. The usual language-only fence
still renders as code.

````markdown
```json preview
{"id": 9007199254740993, "label": "窓口"}
```
````

- JSON preserves member order and number spelling. Paths start at `$` and use
  JSON Pointer escaping. JSONL skips blank lines and prefixes each path with
  the original one-based line number.
- YAML uses the same parsing profile as front matter and accepts single
  sequences and scalar roots. TOML follows the front matter value model.
- CSV and TSV use the first record as the header and show the original text
  values in each cell. Record widths must match the header.
- XML displays elements, text, and attributes, with expanded namespace names
  and sibling positions. DTD processing is disabled. XML names and values are
  displayed as text.
- Markdown structured preview fences also accept `title="…"`, `layout=table`
  (default), `layout=tree` (collapsible disclosure view), `layout=source`
  (source code view), and `source=full` (appending a collapsed copy of the
  original input).

The previews accept UTF-8 with an optional BOM. Each source is limited to
1 MiB, the rendered HTML to 2 MiB, the tree to 32 levels, and the table to 1,000
fields. CSV and TSV count each header and data cell toward that limit.

## Syntax and rendering

- CommonMark blocks and inlines, plus pipe tables with alignment, task lists,
  strikethrough, and named footnotes with return links.
- Explicit heading IDs such as `## 手続 {#apply}` and stable, unique generated
  IDs. The heading inventory is in document order.
- A MyST heading label such as `(review)=` on its own line immediately before
  a heading supplies its ID. An explicit heading ID takes precedence.
  `{ref}` with a code-span argument such as `手続の案内 <review>` links to the
  heading, including forward references. Obsidian-style
  `[[#申請の流れ|手順]]` links by heading ID or title within the document.
  Unresolved references and references to duplicated explicit labels retain
  their source.
- GFM tables accept the Docs suffix markers `<!-- colspan:2 -->` and
  `<!-- vmerge:start -->` / `<!-- vmerge:continue -->`. The cells covered by
  a merge must be empty. Vertical continuations must match the start column
  and width within the same HTML row group.
- A standalone `[TOC]` or `::: toc` paragraph renders a table of contents
  linked to those heading IDs, including headings following the marker.
- To read old manuscripts with a leading `word-bibliography` fence, build
  with `--features legacy-word-bibliography`. This optional importer is
  excluded from the default, compact and split builds. Without it, Mark
  omits the leading metadata from HTML, reports `invalid_bibliography` and
  retains the source in `Document.fences`. For migration, use a leading
  `csl-json preview` block with the old tags as entry IDs.
  Citations such as `{{cite:Tanaka:1041#12–15}}`
  link to numbered entries in `::: bibliography` or `::: bibliography 1041`.
  Without a marker, the list follows the document when a citation resolves.
  Numbers follow source order, and locale suffixes use the same numeric style.
- Ruby using `{漢字|かんじ}`, `漢字《かんじ》`, or `｜親文字《よみ》`. Escape a pipe as
  `\|` inside a pipe table. `==highlight==`, `++underline++`, `^superscript^`, and
  `~subscript~` are also supported.
- `[25]{.tcy}` combines characters in vertical text. `《《傍点》》` and
  `[傍点]{.em}` add emphasis dots. Sites supplies CSS for the generated
  `.sorane-tcy` and `.sorane-emphasis` spans. Standalone consumers can style
  them with `text-combine-upright: all` and `text-emphasis: filled dot`.
- Callouts using `> [!WARNING] Title`, including `+` and `-` for disclosure
  state. `x-ibis-blocks` in the front matter can supply a title and tone.
- `[[term:id]]` and `[[term:id|label]]` resolve against a supplied glossary.
  Unresolved terms produce a visible label and a diagnostic.
- Inline `$…$`, display `$$…$$`, and `math`, `latex`, or `tex` fences render to
  MathML. Invalid formulas produce escaped source and a diagnostic.
- Relative `.md` links become `.html`. Apart from the keyboard notation above,
  raw HTML is shown as text. Unsafe URL schemes are stripped while keeping
  the label. Markdown processing does not read files or make network requests.
- Recognized diagram and specification fences render using the Rust engines
  below. The document still contains their original source in its fence inventory.

## Diagrams and specification fences

Put a diagram or specification directly inside a Markdown code fence.
`alt="..."` sets the accessible name of a rendered image.

````markdown
```mermaid alt="申請から受付までの流れ"
flowchart LR
  A["申請"] --> B["受付"]
```

```plantuml alt="受付のやりとり"
@startuml
actor Applicant
participant "窓口" as Desk
Applicant -> Desk: 申請
Desk --> Applicant: 受付番号
@enduml
```
````

| Fences | Output |
| --- | --- |
| `mermaid`, `plantuml` / `puml`, `dot` / `graphviz`, `d2`, `c4` | Static theme-styled diagrams (Mermaid, DOT, D2, C4; PlantUML via supported subset) supporting `caption=` and `source=full`. |
| `bpmn`, `bpmn-yaml`, `structurizr` | BPMN 2.0 XML uses the first DI view (events, gateways, subprocesses, call activities, data/annotations, sequence/message/association flows). `bpmn-yaml` and `structurizr` JSON/DSL arrange workflows and C4 landscape, context, container, component, deployment, and dynamic views with theme colors, technology badges, containment boundaries, `caption=`, and `source=full`. |
| `chart`, `wavedrom`, `dbml`, `protobuf` / `proto`, `graphql`, `cargo-metadata`, `go-mod-graph`, `package-lock`, `markdown-outline`, `json-mindmap` | Theme-styled charts, waveform diagrams, schema diagrams, and dependency/outline graphs supporting `caption=` and `source=full`. Add `diagram` to `sql-ddl`, `openapi`, `json-schema`, `json`, or `markdown` / `md` to render ER/class/mindmap SVGs instead of HTML or plain code. YAML and CSV `chart` fences support column, bar, line, area, pie, doughnut, radar, scatter, histogram, heatmap, box plots, `waterfall`, `funnel`, `sankey`, `treemap`, `sunburst`, `gauge`, `bullet`, `candlestick` / `ohlc`, `gantt`, `timeline`, `calendar`, `stat` / `kpi`, `chord`, `tree`, `graph`, `polar` / `radial-bar`, `parallel`, `theme-river` / `streamgraph`, and `wordcloud`, `null`/empty gaps, plus `type=`, `title=`, `subtitle=`, `x_title=`, `y_title=`, `unit=`, `legend=`, `smooth=`, and `values=`. |
| `otel-trace preview`, `trace-waterfall` | Theme-colored OpenTelemetry distributed trace waterfall from OTLP JSON or compact YAML/JSON spans (`service=`, `width=`, `layout=svg \| tree \| table \| source`, `source=full`). |
| `geojson`, `topojson` | Static Web Mercator maps of points, lines, and polygons with holes, `simplestyle-spec` feature properties, theme palettes, background geometry, readable labels, legend, `scale=true`, `north=true`, `attribution=` / `caption=`, and `source=full`. |
| `gpx preview` | Route and track maps with waypoints (`labels=false`, `legend=true`, `scale=true`, `north=true`, `attribution=` / `caption=`, `source=full`), plus a themed elevation profile showing midpoint gridlines, ascent/descent gain/loss totals, and area shading. |
| `icalendar preview` | Event tables for an explicit date range and display timezone, plus `layout=tree \| table \| source` and `source=full` with `STATUS` and `DESCRIPTION`. |
| `jsoncanvas` | Theme-styled static SVG with text, groups, labeled references, colored arrowheads, self-loops, and label-fitted bounds, or `layout=svg \| tree \| table \| source`, `caption=`, and `source=full`. |
| `turtle preview` / `ttl preview`, `ntriples preview` | RDF triple tables or a SKOS vocabulary (`altLabel`, `notation`, symmetric `related`, schemes, `narrower`), with `layout=tree \| table \| source` and `source=full`. |
| `turtle preview view=shacl` | SHACL node shapes, property paths, cardinality, and constraints. |
| `abnf preview` | Theme-styled railroad SVG with `rule=RuleA,RuleB`, `layout=diagram \| source`, and `source=full \| none`. |
| `asyncapi preview` | AsyncAPI operations, channels, and message schemas and examples. |
| `table-schema preview` | A data dictionary for tabular files with fields, missing values, and keys. |
| `cyclonedx preview` | Software and cryptographic inventories and their dependency relationships. |
| `sarif preview` | SARIF 2.1.0 security findings and rule definitions (`view=findings \| rules \| all`, `level=`, `rule=`, `layout=tree \| table \| source \| json`, `source=full`). |
| `spdx preview` | SPDX 2.x SBOM packages, files, PURLs, and resolved relationships (`view=all \| packages \| files \| relationships`, `layout=tree \| table \| source \| json`, `source=full`). |
| `vex preview` | OpenVEX vulnerability exploitability statements (`status=`, `layout=tree \| table \| source \| json`, `source=full`). |
| `har preview`, `http-exchange preview` | HAR 1.2 recordings, structured YAML/JSON HTTP exchanges, and raw HTTP/1.1 transcripts (`method=`, `status=200 \| 2xx`, `headers=false`, `layout=tree \| table \| source`, `source=full`). |
| `ansi preview`, `asciicast preview` | A selectable, styled terminal snapshot (including dim text), optional `meta=true` summary, and `source=full`. |
| `bibtex preview`, `csl-json preview` | A numbered bibliography with links from inline citations. |
| `typst preview` | Static SVG of a Typst document fragment with the optional native compiler. |
| `ascii-art`, `aasvg`, `ditaa`, `rfc-diagram`, `svgbob`, `tree` / `filetree`, `packet`, `bitfield` | Static diagrams from text using the ASCII renderer (`caption=`, `source=full`; `svgbob` uses theme colors), plus themed bit-ruler, YAML/JSON, or compact bit-range `packet` / `bitfield` SVGs (`bits=`, `msb=`). |
| `jwt preview`, `jwks preview` | Unverified static inspection of compact JWTs and JWKS documents with UTC timestamp formatting, security warnings (`alg=none`, missing `exp`), and automatic private/symmetric JWK parameter redaction (`redact=`, `kid=`, `kty=`, `use=`). |
| `cron preview`, `crontab preview` | Crontab / YAML schedule validation, English summaries, and deterministic next UTC run timestamps (`from=`, `count=1..10`, `seconds=true`). |
| `dotenv preview` / `env preview`, `ini preview`, `properties preview` | Configuration tables with automatic secret masking (`mask=false` to unmask, `prefix=`, `section=`). |
| `prometheus preview`, `openmetrics preview` | Prometheus and OpenMetrics family and sample tables (`metric=`, `type=`). |
| `json-patch preview`, `json-merge-patch preview` | RFC 6902 / RFC 7396 operation validation and in-memory target simulation (`op=`, `layout=tree \| table \| source \| json`). |
| `github-actions preview`, `docker-compose preview` | CI workflow jobs/steps (including SHA pinning status) and Compose services, ports, volumes, and masked environments (`job=`, `service=`, `mask=`). |
| `graphql preview` | Pure-Rust GraphQL schema SDL and executable operation preview (`type=`, `kind=`; bare `graphql` keeps rendering a class diagram). |
| `rss preview`, `atom preview` | DTD-safe RSS 2.0 / 1.0 and Atom 1.0 feed tables with stripped HTML summaries (`limit=1..200`, `category=`). |
| `browser html` / `window html`, `browser` / `window` | An HTML/CSS or text mockup rasterized as PNG with a transparent default canvas (`width` and `height` control the viewport, plus `caption=`). |
| `svg`, `qr` / `qrcode`, `link` / `url` | SVG image (`caption=`, `source=full`), QR code image (`size=64..1024`, `ec=L\|M\|Q\|H`, `transparent=none\|light\|white\|dark\|black`, `caption=`, `source=full`), a plain link, or a link card. |
| `openapi`, `json-schema`, `gherkin`, `decision-table`, `dmn`, `traceability`, `sql-ddl`, `csv`, `tsv` | HTML previews. Select operations, scenarios, decisions, requirements and SQL tables with `operation=`, `tag=`, `decision=`, `status=` and `table=`. Use `layout=tree`, `layout=table` (default) or `layout=source`, plus `source=full` and `title=`. |
| `ui-spec`, `raci`, `slo`, `adr`, `network-matrix`, `iam-matrix`, `terms`, `conformance` and related aliases | HTML rows, tables, and disclosure views for structured YAML or JSON, supporting `title=`, `layout=tree \| table \| source`, and `source=full`. |

Generated diagrams, charts, maps, document previews, and unauthored browser/window
mockup backgrounds use transparent canvases by default. Source-defined colors
such as DOT's `bgcolor`, Typst's `page(fill: ...)`, and explicit CSS `body`
backgrounds paint the canvas. QR symbols keep an opaque white quiet zone by
default (`transparent=none`), or support `transparent=light` (`white`) to make
light modules and the quiet zone transparent on bright surfaces and
`transparent=dark` (`black`) to punch out dark modules transparently over dark
surfaces. Raw `svg` fences keep their supplied fills.

#### Checking requirement references

Use `check_traceability` in Rust, `check_traceability_json` in Wasm, or
`checkTraceabilityJson` with the split loader. Supply the body of a
`traceability` fence and a map from the path in each reference to its source text.
For example, `adr/intake.md#ADR_014` checks an explicit heading ID in the
selected Markdown, and `acceptance.feature#REQ_014` checks a tag on a Gherkin
scenario or on its enclosing rule or feature. An empty `tests` array in
the result identifies a requirement with no declared test.

```sh
sorane-render --check-traceability targets.json requirements.yaml
```

`targets.json` contains Markdown and Gherkin strings keyed by their exact
paths. A path absent from the map reports `unchecked`. A supplied target
can report `found`, `missing_fragment`, or `invalid_target`. Malformed
references report `invalid_reference`. The checker uses only the supplied
sources. The usual document renderer continues to display the declared
references in the publication.

#### Link cards and standards lists

A single URL in a `link` or `url` fence renders as a plain link. To show a
card, supply a YAML mapping with `url` and optional `title` and `description`.
The fence attribute `title=` takes precedence. Mark shows the destination
and generates a QR code locally for absolute HTTP and HTTPS URLs that fit
in a QR symbol. It never fetches the page.

~~~markdown
```link
url: https://example.org/guide
title: Application guide
description: How to apply and check the status of a request
```

```terms
- id: T-1
  term: Receipt
  definition: Confirmation that the application was received
```
~~~

`terms` / `glossary` and `references` / `normative-refs` also accept a
nonempty YAML or JSON list of records. Each field becomes a column in order
of first appearance. Missing fields leave empty cells. Use `layout=tree` for
expandable entries or `source=full` to include the original data.

#### Statistical, financial, hierarchy, and schedule charts

Keep the existing `chart` fence and choose the data shape with `type`.

| Type | Values |
| --- | --- |
| `scatter` | `[x, y]` pairs in each series |
| `histogram` | Raw numeric samples and optional `bins` from 1 to 100 |
| `heatmap` | Categories across columns and one named series per row |
| `boxplot` | Categories with `[min, q1, median, q3, max]` in each series |
| `waterfall` | `steps: [{ label, value, total }]` (or `categories` + `series` + `totals`) |
| `funnel` | `steps`/`stages: [{ label, value }]` (or `categories` + `series`, optional `sort: ascending`) |
| `sankey` | `links: [{ source, target, value }]` and optional `nodes: [{ name, color }]` |
| `treemap`, `sunburst` | `items`/`tree: [{ name, value, children, color }]` (or `categories` + `series`) |
| `gauge` | Single `value` (or 1–6 scalar series for multi-ring), optional `min`/`max`, `thresholds`, `unit` |
| `bullet` | `bullets: [{ name, value, target, ranges, min, max }]` |
| `candlestick`, `ohlc` | `candles: [{ label, open, high, low, close }]` (or `[open, close, low, high]` series) |
| `gantt` | `tasks: [{ name, start, end, row, category, progress }]` using ISO dates or numbers (inside `chart`) |
| `timeline` | `periods: [{ label, events, section, color }]` with natural automatic height |
| `calendar` | `days: [{ date, value }]` with optional `start_date`, `end_date`, `min`, `max`, `thresholds` |
| `stat`, `kpi` | `items`/`cards: [{ label, value, value_text, unit, delta, delta_label, sparkline }]` with `columns`, `sparkline_type` |
| `chord` | Bidirectional `links: [{ source, target, value }]` and optional `nodes`, `link_gradient`, `link_opacity` |
| `tree` | Nested `items`/`tree: [{ name, value, children, color }]` with `orient`, `layout`, `edge_shape` |
| `graph` | Network `nodes: [{ name, value, category, color }]` and `links`, optional `layout: force \| circular` |
| `polar`, `polar-bar`, `radial-bar` | Categories + series (supports `stacked-*`, `category_axis`, `round_cap`, `start_angle`) |
| `parallel`, `parallel-coordinates` | Dimension names in `categories` and one numeric vector per record in `series` |
| `theme-river`, `streamgraph` | Time steps in `categories` and non-negative flows in `series` |
| `wordcloud`, `word-cloud` | `words: [{ name, value, category, color }]` (or `categories` + `series`) |

- `otel-trace preview` and `trace-waterfall` accept OTLP JSON (`resourceSpans`)
  or compact YAML/JSON (`spans: [{ id, parent, service, name, start_ms, duration_ms, status, attributes }]`).
  They draw a hierarchical, theme-colored SVG waterfall with `service=`
  filtering, `width=480..1600`, and `layout=svg | tree | table | source`.

~~~markdown
```chart alt="Processing time and request count"
type: scatter
title: Processing time and request count
series:
  - Service desk: [[10, 2], [15, 4], [20, 5]]
```
~~~

#### GPX, iCalendar, and JSON Canvas

- For `gpx preview`, paste the GPX XML in the fence body. The default
  `view=both` draws the route map and, when available, the elevation profile.
  `view=map` and `view=profile` select one view. The profile uses cumulative
  distance along each route or track segment and shows a break at missing
  elevations or between segments. The map accepts `labels=false`,
  `legend=true`, and `attribution="…"`.
- For `icalendar preview`, use `from=YYYY-MM-DD to=YYYY-MM-DD` with an exclusive
  end up to 366 days later. Set `timezone=Asia/Tokyo` or another time-zone
  identifier to display timed events in that zone. UTC is the default.
  Floating events retain their local clock and all-day events retain their
  calendar dates. Recurrences honor excluded and added dates and event
  overrides. Canceled, private, and confidential events are omitted from the
  table. The fence renders up to 512 occurrences, and secondly or minutely
  rules require an explicit `COUNT` of 512 or fewer.
- For `jsoncanvas`, paste the JSON Canvas document in the body. The diagram
  keeps the node stacking order and positions, edge sides, arrows, labels, and
  resolved document theme colors. Markdown text nodes show their text and list
  markers. File and link nodes show their reference labels, and group nodes show
  their label and outline. Supports `layout=svg | tree | table | source`,
  `caption="…"`, `source=full`, up to 256 nodes, and up to 512 edges.

See the [shared publication fixture](tests/fixtures/compatibility/data-publication.md)
for complete examples. Failed previews keep their original fenced source.

#### RDF, terminal screens, and references

- Turtle and N-Triples accept up to 512 triples and 512 KiB of expanded
  triples or table markup, plus `layout=tree | table | source`, `source=full`,
  and `title=…`. Use `base=…` to supply a base IRI for relative Turtle
  identifiers. With `view=skos lang=ja`, the table and disclosure views show
  preferred and alternative labels, notations, definitions, broader and
  narrower hierarchy links, symmetric `related` concepts, and concept
  schemes (`inScheme`, `topConceptOf`, `hasTopConcept`). Label selection tries
  an exact language tag, then the primary language, then untagged text, then
  the first available text.
- ANSI accepts real ESC bytes and the written forms `\x1b` and `\u001b`.
  Use `cols=… rows=…` to set the screen size. Asciicast accepts v2 and v3
  recordings, honors resize events, and shows the visible screen after the
  final event or at `at=SECONDS`. It displays up to 160 columns by 80 rows.
  The stylesheet renders a fixed 16-color palette (plus `term-dim` styling),
  with 256-color and RGB values mapped to the nearest palette color. Add
  `meta=true` for a format/dimensions/duration/shell metadata summary and
  `source=full` for a collapsed source copy.
- `diff preview` / `patch preview` display a file/addition/deletion stats
  summary (`stats=false` to hide) and support `layout=table | tree | source`
  plus `source=full`. `vtt preview` / `webvtt preview` / `srt preview` fall back
  to the WebVTT header title and support `speaker=…`, `ids=true` /
  `chapters=true`, `<c.class>` highlight spans, `layout=table | tree | source`,
  and `source=full`.
- Use `bibtex preview` or `csl-json preview` in the first block after front
  matter for a complete list. The Sorane numeric style shows up to 128 entries in input
  order. Use `{{cite:Guide#12; Survey}}` for citation links and
  `::: bibliography` to place the list. The list otherwise appears at the
  end of the document, including uncited entries. Later bibliography
  fences stay as source examples in this mode. See [Figure numbers and citations](#figure-numbers-and-citations)
  for first-use numbering and external sources.

See [RDF, BibTeX and terminal examples](tests/fixtures/compatibility/linked-data-and-references.md)
and the [CSL-JSON example](tests/fixtures/compatibility/csl-publication.md).

#### Grammars and machine-readable specifications

- `abnf preview` renders RFC 5234 rules and RFC 7405 string literals as
  a theme-styled railroad diagram. It joins incremental `=/` alternatives using
  case-insensitive rule names and labels the repetition bounds. Use
  `rule=RuleA,RuleB` to select one or more rules, `alt=…` to name the
  diagram, `layout=diagram | source`, and `source=full | none` (the original
  fence disclosure is shown by default). Groups and options are limited to
  32 levels, and the diagram to 1,024 grammar nodes.
- `asyncapi preview` reads AsyncAPI 3.0 or 3.1 in YAML or JSON. It shows
  operation direction, channel address, message content type, payload and header
  fields (including nested objects, arrays of objects, `allOf` composition,
  constraints, and `format`), and examples. Select by `operation=…` or
  `channel=…`, using the channel identifier or address. Local JSON Pointers
  are expanded and unresolved references appear as text. The plain
  `asyncapi` fence continues to render a generic specification table.
- `table-schema preview` reads a Frictionless Table Schema descriptor.
  It displays fields in declared order, including types, descriptions,
  required status, field or table missing-value markers, and key mappings.
- `cyclonedx preview` reads CycloneDX 1.6 or 1.7 JSON. Its default disclosure
  view shows the BOM overview and expandable software, cryptography, and
  dependency sections. A section with one record opens the record by default
  when it is the only section. Use `view=components`, `view=crypto`, or
  `view=dependencies` to filter the structured preview. In the disclosure view,
  `source=full` adds a collapsed copy of the entire input JSON. `layout=json`
  shows the input as code. Use `layout=table` for the tabular output. Inputs
  may contain up to 256 KiB and 6,000 lines. Structured previews support
  512 components and 2,048 displayed dependency edges.
- `turtle preview view=shacl` displays SHACL Core shapes and paths as
  tables. It groups properties by their owners and shows target declarations,
  cardinality, selected constraints, and descriptions. Use `lang=…` to
  select names and descriptions as in the SKOS table. Paths can include
  sequences, alternatives, inverse links, and repetition. The tables
  document the constraints in the fence for readers.
- `openapi`, `json-schema`, `gherkin`, `decision-table`, `dmn`, `traceability`,
  `sql-ddl`, `asyncapi preview`, `table-schema preview`,
  `turtle preview view=shacl`, and structured YAML/JSON specification blocks
  default to `layout=table` and also accept `layout=tree` (responsive
  disclosure view), `layout=source` (source code preview), and `source=full`
  (appending a collapsed original source disclosure). `decision-table` supports
  rule `annotation` / `note` and `description`; `traceability` supports
  `status`, `owner`, `notes`, and `status=` filtering; `openapi` and
  `json-schema` also expand formats, nullable/array types,
  `oneOf`/`anyOf`/`allOf` combinators, nested objects, and schema constraints.
- `sarif preview` reads SARIF 2.1.0 JSON logs up to 256 KiB and 6,000 lines.
  It summarizes tool drivers and severity counts and shows findings and rule
  metadata (`view=findings | rules | all`, `level=`, `rule=`, `layout=tree | table | source | json`,
  `source=full`).
- `spdx preview` reads SPDX 2.x JSON SBOMs up to 256 KiB and 6,000 lines,
  showing document metadata, packages with PURLs, files, and ID-resolved
  relationships (`view=all | packages | files | relationships`, `layout=tree | table | source | json`,
  `source=full`).
- `vex preview` reads OpenVEX JSON advisories (`affected`, `fixed`,
  `not_affected`, `under_investigation`), with `status=` filtering, product
  subcomponents, justifications, and `layout=tree | table | source | json`.
- `har preview` and `http-exchange preview` show HTTP requests, statuses,
  timings, headers (`headers=false` to omit), and body previews (`method=`,
  `status=200 | 2xx`, `layout=tree | table | source`, `source=full`).
  `http-exchange preview` accepts HAR 1.2 JSON, structured YAML/JSON
  exchanges, or raw HTTP/1.1 transcripts.

See the [shared specification fixture](tests/fixtures/compatibility/semantic-publication.md).

#### Native Typst

Build the CLI with `--features typst-preview`. Use `typst preview` for
self-contained fragments, with optional `width=480` in points, `alt=…`,
and `caption=…`. The compiler reads the fence and the approved fonts without
network or source file access.
`SORANE_TYPST_FONTS` adds build-host font files using the platform path
separator, for example a CJK family used by `#set text(font: "…")`. The
renderer accepts up to four pages sized at most 2400 × 2400 pt, within the
shared 1 MiB image budget. The SVG embeds glyph outlines for the reader.
Typst evaluates scripting expressions without a CPU or memory step limit, so
hosts rendering untrusted `typst preview` blocks should isolate or time-bound
compilation.

Diagram fences are self-contained. Invalid input falls back to code and emits
an `invalid_fence` diagnostic. The supported diagram syntax does not cover
every Mermaid or PlantUML construct. PlantUML preprocessor directives and
external `src=` inputs are rejected. The browser mockup is a static raster
preview. Font availability can affect glyphs and line breaks.

For Mermaid diagrams, Mark first parses the original source. If that fails,
it can quote bare `x-axis` categories in `xychart` and `xychart-beta`, or
bare `id` and `text` values in `requirementDiagram`. It also accepts plain
Unicode node names in three-column `sankey` and `sankey-beta` CSV with
finite, nonnegative weights. The fence inventory and `source=full` retain
the original spelling.

The Wasm diagram renderer reads the JavaScript clock for Mermaid Gantt
charts. For reproducible output, use fixed task dates and `todayMarker off`.
Flowchart symbols that normally omit text keep a visible label when the
label differs from the node ID. Mark uses a circle for start, stop and
junction symbols and a rectangle for fork, hourglass and bolt symbols in
that case.

The default CLI and monolithic Wasm builds include the standard renderer
modules and browser mockups. Use
`--no-default-features --features standard-fences` for the compact CLI and
`--no-default-features --features wasm,standard-fences` for compact Wasm.
The `standard-fences` feature enables all renderer modules except
`browser-mockups`. Use `--no-default-features` alone for a core-only native
build, or add individual feature names from the module table. A fence whose
renderer is unavailable falls back to escaped source with an
`invalid_fence` diagnostic.
For further size reduction, Binaryen's `wasm-opt -Oz --strip-debug` can
optimize the `*_bg.wasm` file emitted by `wasm-bindgen`.

For static maps, use GeoJSON or TopoJSON longitude and latitude in degrees.
The viewport fits the supplied geometry. Web Mercator clamps latitudes to
±85.05112878°, and the largest gap between longitudes determines the map
seam. Include a feature with `"properties":{"role":"basemap"}` to draw
muted background geometry from the same fence. `properties.name` or
`properties.title` supplies labels, and `simplestyle-spec` properties
(`fill`, `fill-opacity`, `stroke`, `stroke-width`, `stroke-opacity`,
`marker-color`, `marker-size`) style individual features on top of theme
palettes. `labels=false` hides the visible labels, `legend=true` adds a
geometry legend, `scale=true` draws a geodesic scale bar, `north=true` adds a
north arrow, `attribution="…"` (or `caption="…"`) adds a caption below the image,
and `source=full` appends a collapsed copy of the source. Map sources
are limited to 2 MiB and 20,000 positions, counting both decoded and expanded
TopoJSON arcs.

With `operation=…`, OpenAPI shows the selected operation's parameters,
request content and response content. OpenAPI and JSON Schema follow
local JSON Pointer references up to 16 hops. Unresolved and external
references remain visible as text.

The Rust `render_fence(source, info)` API and Wasm `fence_html(source, info)`
export take the same fence contents and info string. `sorane-render --fences-json`
accepts an array of `{ "source": "...", "info": "..." }` objects and returns, in
order, an `html` result, an `error`, or null fields for an unknown fence.

To use the Rust fences in the Sites static build, install `sorane-render` from
this crate or set `SORANE_MARKUP_BIN` to the built binary. In `sorane.yaml`:

```yaml
build:
  diagrams:
    enabled: true
    native: true
```

`mermaid.mode: off` still disables Mermaid. With native fences enabled, diagrams
are embedded as images during the build and pages need no diagram script.

## Regression tests

Run native library and CLI tests from this checkout. The suite
covers full Japanese and TOML document HTML, CLI errors, a long repeated input,
malformed input and mixed extensions. The CommonMark runner checks all 652
examples in the pinned 0.31.2 corpus. The companion runner checks YAML Test
Suite, toml-test 1.1, JSONTestSuite, and cmark-gfm tables, strikethrough, and task lists. GFM and
CommonMark policy differences are recorded by case and output fingerprint.
The metadata tests compare decoded values and validate both invalid inputs and
the crate's narrower metadata rules.

CI compares native and Node Wasm JSON, including structured previews, metadata
errors, and JSON options errors. It renders the Japanese reference, structured
previews, and a mixed diagram document with Wasm in Chromium under a strict CSP.
The split Wasm test compares document output with the native CLI and
checks lazy loading, shared module initialization, and recovery from an
unavailable renderer in Chromium. The Sites build integration and comparison
with the Sites YAML reader run in the [Sites repository](https://github.com/sorane-dev/sites).
This repository checks that the crate archive builds independently.

```sh
cargo test --locked --all-features
scripts/test-markup-commonmark.sh
scripts/test-markup-corpora.sh
cargo package --locked -p sorane-mark --all-features
```

The ASCII compatibility fixtures are shared inputs for both products. Set
`SORANE_DOCS_BIN` and `SORANE_MARKUP_BIN`, then run
`scripts/test-markup-docs-comparison.sh OUTPUT_DIRECTORY` to generate Docs PNG
and Sites HTML for visual comparison. The output is local and the two renderers'
versions should be recorded with the comparison. The Rust tests check packet
field widths, labels, source retention and malformed packet diagnostics.

The corpus runners download pinned upstream inputs and check their SHA-256.
The authored Rust tests run offline once their dependencies have been fetched.

## Releases

Update the version in `Cargo.toml` and refresh `Cargo.lock`. After CI passes
on `main`, push the matching tag, for example `v0.1.1`. The publish workflow
checks the tag and the successful CI run for its commit, then publishes using
crates.io Trusted Publishing. Run the workflow manually from `main` to verify
its authentication without releasing a version.

## License

Licensed under either the [MIT license](LICENSE-MIT) or the [Apache License,
Version 2.0](LICENSE-APACHE), at your option.

The diagram dependencies have their own licenses and asset notices, including
[Oxmaid](https://github.com/oxmark/oxmaid), [PUML](https://github.com/alliecatowo/puml),
[charts-rs](https://github.com/vicanso/charts-rs), and the bundled fonts in
[turbo-dom-layout](https://github.com/miaskiewicz/turbo-dom/tree/main/crates/turbo-dom-layout/assets/fonts).

The optional native Typst feature includes Typst's bundled fonts and its
Hayagriva dependency with the CSL archive. See the
[Typst assets notices](https://github.com/typst/typst-assets/blob/main/NOTICE)
and the [Hayagriva license notes](https://github.com/typst/hayagriva#license).
The standalone references module uses the repository's
[Sorane numeric style](src/bibliography.csl).
