---
title: CLI, Language Server, Live Preview, and Testing
description: CLI flags, AI Markdown & llms.txt exports, sorane-mark.toml config, lint profiles, SARIF, sorane-lsp, live preview with PDF export, sorane-typeset CLI/WASM, and tests.
lang: en
section: Reference
---

# CLI, Language Server, Live Preview, and Testing

Back to [README](../README.md) · [soraneMark 記法完全ガイド (日本語)](sorane-mark-guide.md).

## Japanese typesetting

Use `sorane-render --standalone --typesetting-profile jp-book` for HTML or
`sorane-typeset check --profile jp-book --font-regular FONT document.md`
for a JSON layout report. Preview offers **Check layout** using the PDF export
fonts. The language server checks the front matter settings. See the
[profile list and validation examples](https://github.com/sorane-dev/typeset/blob/main/examples/legislation/README.md).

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
fixture](../tests/fixtures/options.json) shows its structure. The `wasm` feature
exports `render_json(source, options_json)` when targeting `wasm32-unknown-unknown`.
The JSON result is the same as the native CLI output with `--json`.
For standalone HTML pages, include [sorane-mark.css](../assets/sorane-mark.css)
for Japanese composition and fence styles.


## Multi-output exports (AI Markdown, `llms.txt`, chunks, resolved Markdown, HTML)

- **AI-ready Markdown & `llms.txt` (`export_ai_markdown`, `generate_llms_txt`, `generate_llms_full_txt`)**:
  `export_ai_markdown` (`--ai-markdown`) applies edition/target filtering and variables, strips
  front matter (`--keep-front-matter` to retain), normalizes Sorane/MyST layout containers into
  portable Markdown (`--keep-layout-containers` to retain), and expands structured specification,
  policy, and diagram blocks into compact plain-text summaries (`--no-expand-fences` to keep raw fences),
  returning an `estimated_tokens` count. `llms_entry_from_source`, `generate_llms_txt` (`--llms-txt`),
  and `generate_llms_full_txt` (`--llms-full-txt`) build directory-level `llms.txt` / `llms-full.txt`
  files (`--site-title`, `--site-summary`, `--base-url`), and `--standalone --md-mirrors` writes
  `.md` mirror files alongside every exported `.html` page.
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
  `BASE_CSS`, optional theme CSS, and `@media print` pagination styles. Optional
  paged-media flags (`--page-size`, `--page-margin`, `--writing-mode horizontal|vertical`,
  `--spread`, `--no-print-link-urls`, `--target-counter-pages`, `--no-layout-styles`,
  `--no-embed-base-css`, `--css-layer`, `--stylesheet HREF`, `--title-page`,
  `--inline-footnotes`, `--sectionize`) tailor output for CSS Paged Media engines.
- **Vivliostyle / Web Publication bundle (`--vivliostyle`, `--webpub`)**: with `--out-dir DIR`,
  exports ordered chapter HTMLs (configured via `[publication]` in `sorane-mark.toml`),
  a shared `@layer sorane-base` stylesheet (`sorane-mark.css`), `toc.html`,
  `publication.json`, and `vivliostyle.config.js`.
- **Pure-Rust Typst export (`--typst`, `export_typst`)**: converts Markdown directly to
  `.typ` files without invoking an external Typst binary (`--typst-paper PAPER`,
  `--no-preamble`, single file/stdin or `--out-dir DIR`).
- **Batch export (`--out-dir DIR`, `--jobs N`)**: `sorane-render` can export whole directories
  or file lists to `--out-dir` with `--standalone`, `--vivliostyle`, `--typst`, `--chunks-json`,
  `--resolved-markdown`, `--ai-markdown`, `--llms-txt`, `--llms-full-txt`, `--md-mirrors`,
  or default/themed HTML, reusing rendered fences via an
  in-memory cache or persistent `--cache-dir DIR` (`DiskFenceCache`). Batch
  rendering and batch chunking execute across worker threads (defaulting to
  available CPU parallelism, override with `--jobs N`), preloading local
  `::: include` files once per directory and skipping writes when an existing
  output file's bytes are unchanged.

```sh
sorane-render --ai-markdown --options public.json page.md
sorane-render --llms-txt --site-title "Docs" --site-summary "Spec guide" docs/ > docs/llms.txt
sorane-render --standalone --md-mirrors --llms-txt --llms-full-txt --out-dir dist/ docs/
sorane-render --vivliostyle --page-size B5 --spread --out-dir book/ docs/
sorane-render --typst --typst-paper a4 page.md > page.typ
sorane-render --chunks-json --max-chunk-chars 1200 --options public.json page.md
sorane-render --resolved-markdown --keep-front-matter --options public.json page.md
sorane-render --standalone --theme assets/themes/dads.yaml \
  --theme-tokens-css node_modules/@digital-go-jp/design-tokens/dist/tokens.css \
  --cache-dir .sorane-cache --highlight --jobs 4 --out-dir dist/ docs/
```

`sorane-render` accepts `--profile NAME`, `--dialect DIALECT`, `--target T`, `--vars FILE`, `--include-dir DIR`,
`--highlight`, `--source-lines`, `--inline-footnotes`, `--sectionize`,
`--theme auto|light|dark|FILE`, `--theme-light FILE`,
`--theme-dark FILE`, `--cache-dir DIR`, `--no-cache`, and `--jobs N`. Pass `--dialect`
(`canonical` default, `auto`, `legacy-v1`, `vfm`, `zenn`, `myst`, `obsidian`, `aozora`, `gfm-alerts`)
to opt in to the transitional dialect pre-translator, or rewrite sources with
`sorane-render migrate` (see below). Pass `--source-lines`
(`RenderOptions.emit_source_lines`) to attach 1-based `data-source-line` attributes on block
HTML elements for editor-to-preview scroll synchronization. Export Draft 2020-12 JSON Schemas
for editor validation with `--schema config|options|lint|spec-suite` (matching the committed files under
`schemas/`). JSON document outputs (`--json`) and `Document.diagnostics` include optional
human-readable `Diagnostic.message` details across renderers, citations, and split Wasm modules.

### Migrating legacy v1 and external dialects (`sorane-render migrate`)

Rewrite legacy v1 or external Markdown dialects (Aozora, Zenn, MyST, Obsidian,
VFM, GitHub/Obsidian alerts) into Canonical soraneMark v2 without modifying
ordinary code blocks or YAML/TOML front matter:

```sh
# Check in CI without modifying files (exits non-zero if migration is needed)
sorane-render migrate --from auto --check docs/

# Preview a single file on stdout
sorane-render migrate --from myst page.md

# Rewrite multiple files or directories in place
sorane-render migrate --from auto --in-place docs/
```

Accepted `--from` values: `canonical` (`v2`), `auto` (default), `legacy-v1`
(`legacy_v1`, `v1`), `vfm`, `zenn` (`docusaurus`), `myst`, `obsidian`, `aozora`,
and `gfm-alerts` (`gfm_alerts`, `gfm`). `--in-place` (`-i`) and `--check` are
mutually exclusive; multiple file inputs require either `--in-place` or
`--check`.


## Project configuration (`sorane-mark.toml`)

`sorane-render`, `sorane-preview`, and `sorane-lsp` automatically search ancestor directories
for `sorane-mark.toml` (or `.sorane-mark.toml`) — stopping at `.git`, home, or temp
directories — unless `--no-config` is passed, or read an explicit file via `--config FILE`.
Relative paths referenced inside `sorane-mark.toml` remain confined to the configuration
file's directory. Pass `--profile NAME` to resolve named overrides declared under
`[profiles.<name>]`. CLI flags always override config defaults.

```toml
theme = "auto"
# theme_light = "themes/light.yaml"
# theme_dark = "themes/dark.yaml"
cache_dir = ".sorane-cache"
include_dir = "includes"
vars_files = ["vars/common.yaml"]

[options]
heading_ids = "docs"
highlight_code = true

[chunks]
max_chars = 1200
overlap_chars = 120
expand_structured_fences = true

[llms]
title = "Documentation"
summary = "Machine-readable guides and specifications."

[lint]
profile = "gov-accessible"

[lint.rules]
"broken-relative-link" = "error"

[prepress]
bleed = "3mm"
marks = "crop cross"
# marks_style = "japanese"
# pdf_standard = "pdfx-4"
# cmyk_profile = "JapanColor2011Coated.icc"

[profiles.slides.options]
targets = ["slides"]
preserve_speaker_notes = true
```

In Rust hosts, parse repository configuration purely with `ProjectConfig::from_toml` and resolve
named profiles with `ProjectConfig::resolve_profile`.


## Indexing the selected body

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


## Document analysis and linting

Use `analyze(source, &options)` and `lint(source, &options, &lint_options)` in
Rust, `analyze_json` / `lint_json` in Wasm, `lint_workspace` / `fix_lint`, or
`analyzeJson` / `lintJson` in the split loader to inspect document structure and
check publication quality without altering CommonMark rendering.

```sh
sorane-render --analyze-json --options tests/fixtures/docs-options.json page.md
sorane-render --lint --deny-warnings --options tests/fixtures/docs-options.json docs/
sorane-render --lint --lint-profile gov-accessible --deny-warnings docs/
sorane-render --lint --fix docs/
sorane-render --lint-json --lint-config lint.json page.md
sorane-render --lint-sarif --deny-warnings docs/ > results.sarif
```

`--lint`, `--lint-json`, and `--lint-sarif` (SARIF 2.1.0, backed by
`sorane_mark::sarif_log`) accept single files, `-` for stdin, or multiple
files/directories (recursively traversing `.md` / `.markdown` files while
skipping hidden directories, `target`, and `node_modules`). Passing multiple
files or directories runs cross-file workspace validation (`lint_workspace`),
checking relative `.md` targets and cross-file `#heading` fragments
(`broken-relative-link`), workspace-wide policy ID uniqueness and references
(`duplicate-policy-id`, `unresolved-policy-ref`), and include resolution/cycles
(`unresolved-include`, `circular-include`). Passing `--fix` (`fix_lint`) applies safe,
non-destructive edits (`heading-level-skip`, `duplicate-heading`,
`broken-fragment-link`, `missing-image-alt`, `missing-diagram-alt`). Linting exits
non-zero on remaining error-level issues (and on warnings when `--deny-warnings` is set).
`--lint-config FILE` accepts JSON `LintOptions` to set `profile`, override rule severities
(`"off"`, `"info"`, `"warning"`, `"error"`), toggle `include_render_diagnostics` /
`check_fences`, or add `custom_secret_patterns`. Passing `--lint-profile NAME`
activates a built-in domain preset; explicit `[lint.rules]` entries always override preset defaults.

- **Front matter page-setup mapping**: `StandaloneOptions::from_metadata(&metadata)`,
  `StandaloneOptions::apply_metadata(&metadata)`, and
  `PublicationConfig::apply_metadata(&metadata)` populate unset page-setup
  fields (`title`, `author`, `lang`, `size`/`paper`/`page` + `orientation`,
  `margin`/`margins`, `writing_mode`) with strict CSS value sanitization.
- **Host integration APIs (document IR, slides, structured fences, security, xml2rfc, Wasm parity)**:
  Parse whole documents into typed blocks (`parse_document` / `parse_document_with_extensions` → `DocumentIr`), split or parse Marp-compatible slide decks (`split_slides`, `SlideSplitOptions`, `parse_slide_deck` → `SlideDeckIr` with `headingDivider` and `:::handout`), score CVSS / defang IoCs (`calculate_cvss`, `defang_ioc`, `collect_document_findings`), export RFC 7991 `xml2rfc v3` (`export_xml2rfc_v3`), query `fence_capabilities(info)` / `is_registered_fence_language(lang)` (`FenceCapabilities`, `FenceDocumentMode`, `FenceOutputKind`), render built-in or extension fences directly to typed blocks via `render_fence_blocks` / `render_fence_blocks_with_theme` (`FenceBlockDocument`, `FenceBlock`), map top-level blocks back to original UTF-8 coordinates with `source_map`, and auto-detect lint presets via `LintProfile::detect(source, file_path)`.
  Corresponding `wasm_bindgen` exports (`fence_capabilities_json`, `render_fence_blocks_json`, `detect_lint_profile`, `extract_critic_markup_json`, `source_map_json`, `export_typst`, `export_xml2rfc_v3`, `fence_catalog_markdown`, `lint_rules_markdown`, `generate_webpub_manifest_json`, `json_schema_json`) are available under the `wasm` feature.

### Preset domain lint profiles (`LintProfile`)

| Profile (aliases) | Target domain | Rules added or escalated |
| --- | --- | --- |
| `gov-accessible` (`gov`) | Accessible government & technical docs | Escalates `missing-image-alt`, `missing-diagram-alt`, `empty-link-text`, `generic-link-text`, `empty-table-header`, `heading-level-skip`, `broken-fragment-link` to `error`; activates `missing-h1` (`error`), `multiple-h1` (`warning`), `missing-document-lang` (`warning`), `bare-url-link` (`warning`), `unlabeled-code-block` (`warning`), `normative-ambiguity` (`warning`), `redundant-image-alt` (`warning`), `non-descriptive-heading` (`warning`). Opt-in `missing-table-caption` defaults to `off`. |
| `agent-skill` (`skill`) | `SKILL.md` agent instruction files | Activates `skill-missing-front-matter` (`error`), `skill-missing-name` (`error`), `skill-missing-description` (`error`), `skill-excessive-length` (`warning`, >500 lines), `skill-missing-heading` (`warning`); escalates `draft-marker` (`warning`) and runs `potential-secret` (`error`) regardless of `audience`. |
| `madr` (`adr`) | Architecture Decision Records | Activates `madr-missing-h1` (`error`), `madr-missing-status` (`error`), `madr-invalid-status` (`warning`: expects `proposed`, `accepted`, `rejected`, `deprecated`, or `superseded`), `madr-missing-context` (`error`), `madr-missing-decision` (`error`), `madr-missing-consequences` (`warning`). |
| `standards` (`sdo`, `rfc`, `iso`) | Standards specifications (IETF RFC / ISO) | Activates `abnf-undefined-rule`, `cddl-undefined-rule`, `iso10241-missing-definition`, and `iso10241-circular-term` as `error`, plus `rfc2119-boilerplate`, `iso-directives-verb`, `ui-spec-crossref`, and `normative-ambiguity` as `warning` (backed by `lint_standards`). |

### Core lint rules

| Rule | Default | Checks |
| --- | --- | --- |
| `heading-level-skip` | `warning` | Heading level jumps such as `h2` to `h4` |
| `duplicate-heading` | `warning` | Repeated heading text in the selected edition |
| `broken-fragment-link` | `error` | Document `#fragment` links with no matching heading, label, footnote, or citation ID |
| `broken-relative-link` | `error` | Cross-file relative `.md` targets and cross-file `#fragment` anchors |
| `unused-footnote` | `warning` | Footnote definitions without references |
| `render-diagnostic` | per kind | Renderer diagnostics (`InvalidFence`, `UnsafeUrl`, `UnresolvedReference`, etc.) |
| `missing-image-alt` | `warning` | Images or MyST `{figure}` directives missing `alt` text |
| `missing-diagram-alt` | `warning` | Visual diagram, chart, map, canvas, grammar, or SVG fences missing `alt=` |
| `empty-link-text` | `error` | Markdown links with empty accessible text |
| `generic-link-text` | `info` | Generic link text such as `here` or `こちら` |
| `empty-table-header` | `warning` | Empty table header cells not covered by `colspan` / `vmerge` |
| `redundant-image-alt` | `off` (`warning` in `gov-accessible`) | Placeholder or filename-only image `alt` text such as `image` or `chart.png` |
| `non-descriptive-heading` | `off` (`warning` in `gov-accessible`) | Placeholder headings such as `Untitled`, `TBD`, or `...` |
| `missing-table-caption` | `off` (opt-in) | Markdown tables missing a preceding `Table:` caption line |
| `normative-ambiguity` | `off` (`warning` in `gov-accessible`) | Vague terms inside `:::requirement` blocks (Japanese/English) |
| `draft-marker` | `warning` | Prose `TODO` / `FIXME` / `TBD` / `WIP` / `XXX` / `社内限` etc. in `external` editions |
| `potential-secret` | `error` | Exposed private key headers, tokens, or `custom_secret_patterns` in `external` editions (all editions under `agent-skill`) |
| `duplicate-policy-id` | `error` | Policy IDs defined more than once across the document or workspace |
| `unresolved-policy-ref` | `error` | `@policy:ID` links and `policy-refs` entries with no matching policy definition |
| `unresolved-include` | `warning` | `:::include` / `{{include:...}}` paths missing from host includes and workspace files |
| `circular-include` | `error` | Cyclic include chains across workspace Markdown files |
| `unresolved-variable` | `off` (opt-in) | Unresolved `{{vars.*}}` / `{{key}}` placeholders remaining in prose after expansion |
| `unresolved-clause-ref` | `off` (opt-in) | `第N条` / `Article N` references lacking a matching clause definition when definitions exist |


## Semantic specification tooling (IR, graph, FEEL, diff, law XML)

```sh
# Extract typed specification IR (sorane-mark/specs/v1) and omit JSON-LD in standalone HTML
sorane-render --extract-specs-json docs/spec.md
sorane-render --standalone --no-json-ld docs/spec.md > spec.html

# Build a cross-document dependency graph (JSON, Mermaid, or SVG)
sorane-render --spec-graph-json docs/
sorane-render --spec-graph-mermaid docs/ > graph.mmd
sorane-render --spec-graph-svg docs/ > graph.svg

# Verify decision tables against FEEL static checks and linked test vectors
sorane-render --verify-decisions-json docs/rules.md

# Semantic diff between two revisions (JSON or Markdown; fail CI on breaking changes)
sorane-render --diff --fail-on-breaking before.md after.md
sorane-render --diff-markdown before.md after.md > diff.md

# Convert legal provisions (YAML/JSON/XML or Markdown fence) and auto-generate amendment YAML
sorane-render --export-law-xml egov law.md > law-egov.xml
sorane-render --export-law-xml akoma-ntoso law.yaml > law-akn.xml
sorane-render --law-amendment old-law.md new-law.yaml > amendment.yaml
```


## Language server (`sorane-lsp`)

Build or run the stdio Language Server Protocol (LSP 3.17, UTF-16 positions)
binary with the `lsp` feature:

```sh
cargo run --locked --features lsp --bin sorane-lsp -- --options tests/fixtures/docs-options.json
```

`sorane-lsp` accepts `--config FILE | --no-config`, `--profile NAME`, `--target T`,
`--vars FILE`, `--include-dir DIR`, `--options FILE` (`RenderOptions`),
`--lint-config FILE` (`LintOptions`), `--lint-profile NAME` (`LintProfile`), and
`initialize` / `workspace/didChangeConfiguration` (`settings.lint.profile`) /
`workspace/didChangeWorkspaceFolders` settings. When initialized with workspace
roots (`workspaceFolders` / `rootUri` / `rootPath`), it indexes Markdown files
(including policy catalog definitions, `:::requirement` directives, and typed
specification entities) with live overlays for unsaved editor buffers and supports
incremental `textDocument/didChange` (UTF-16 range splicing). It provides
workspace-aware `publishDiagnostics`, nested `documentSymbol` outlines, workspace-wide
`workspace/symbol` search, same-file and cross-file `completion` (`#` headings/labels,
`@` / `@policy:` cross-references, `[[prefix:id]]` typed specification entity references,
`policy-refs` fence bodies, `:::include` / `{{include:...}}`
paths, `:::only` / `:::exclude` target directives, `:::` layout/edition directive names,
`[[term:` glossary entries, `[[` / `[[note#` workspace notes, `](` / `](path#` relative links,
`[@` citations, `{{` front-matter variables, ```` ``` ```` fence languages including
`policy`/`sheet` variants and code/spec fence attributes), `definition`, `references`
(policy IDs, typed specification entities, explicit headings/cross-refs, variables, and includes), `prepareRename` / `rename`
across workspace files (policy IDs, typed specification entity IDs, explicit heading/label IDs, and front-matter variable keys),
`inlayHint` (resolved `{{vars}}` values, `@policy:ID` titles, include titles, and inactive profile
indicators), `documentLink` (clickable includes, relative links, and wiki links), `foldingRange`
(front matter, fenced blocks, containers, and heading sections), `hover` across workspace files,
policy cards, typed specification entities, includes, publication/layout directives, and fence headers, and
`textDocument/codeAction` (`quickfix` and `source.fixAll.soraneMark`) edits for lint issues (`heading-level-skip`,
`duplicate-heading`, `broken-fragment-link`, `unused-footnote`, `missing-image-alt`,
`missing-diagram-alt`, `empty-link-text`, `draft-marker`, `potential-secret`, `rfc2119-boilerplate`,
`iso-directives-verb`, `rfc8174-lowercase`), `textDocument/formatting` (safe, idempotent normalization
of front matter, ATX headings, fence attributes, and Unicode-aligned GFM pipe tables while leaving fenced
code bodies verbatim),
`textDocument/semanticTokens/full` (highlighting Sorane directives, variables, ruby/emphasis dots,
CriticMarkup, cross-references, and dimming omitted edition blocks via the `deprecated` modifier),
`textDocument/codeLens` (workspace reference counts for policies and typed entities plus FEEL
decision-table verification status), `workspace/didChangeWatchedFiles` (updating closed workspace
Markdown files and dynamically reloading `sorane-mark.toml`, `vars_files`, and `include_dir`),
`workspace/executeCommand` (`sorane.fixAll`, `sorane.setProfile`, `sorane.verifyDecisions`,
`sorane.specGraph`), and custom requests (`sorane/renderPreview`, `sorane/setProfile`,
`sorane/listProfiles`, `sorane/specGraph`). Ready-to-use editor integrations live under
[editors/zed/](../editors/zed/README.md) (Zed extension with automatic release binary download)
and [editors/vscode/](../editors/vscode/README.md) (VS Code `.vsix` extension with live scroll-synced
Webview preview, SHA-256-verified `sorane-lsp` download from GitHub Releases, status bar profile
switcher, and TextMate syntax injection).


## Live browser preview

Open [examples/preview.md](../examples/preview.md) (or [examples/domain-fences.md](../examples/domain-fences.md) for the domain fence showcase) in Zed from this checkout.
Run `task: spawn` and choose **soraneMark: Preview**. The [project task](../.zed/tasks.json)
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
initial snapshot until Ctrl+C. With `--watch`, the page checks modification
time and size of the selected file and its watched `include` Markdown files every 500 ms.
A parse error leaves the last successful view in place.

JSON, JSONL, YAML, TOML, CSV, TSV and XML files use structured previews.
Other extensions default to Markdown. The preview uses the bundled CSS and optionally applies
`--theme auto|light|dark|FILE` alongside `--theme-tokens-css FILE` or `--theme-tokens-json FILE`
(for example `--theme assets/themes/dark.yaml` or `--theme auto`), `--highlight`,
`--config FILE | --no-config`, `--profile NAME`, `--target T`, `--vars FILE`, `--include-dir DIR`,
and `--cache-dir DIR | --no-cache`. Under `--watch`,
unchanged diagram and fence blocks are reused via `MemoryFenceCache` backed optionally by `DiskFenceCache`.
The preview header includes Audience (`Default` / `External` / `Internal`) and Target selectors
for Markdown documents alongside the `Auto` / `Light` / `Dark` / `Grid` background switcher to
inspect editions, targets, and transparent SVG/PNG assets across surfaces. Pass `--editor-sync`
(or `--workspace DIR`) to enable the confined `POST /sync` endpoint (accepting active file switches,
unsaved Markdown overlays, and cursor line sync) and push updates over Server-Sent Events
(`GET /events`) while preserving `data-source-line` scroll sync. Requests carrying
`Accept: text/markdown` receive the edition-filtered AI-ready Markdown representation
(`Content-Type: text/markdown; charset=utf-8`, `X-Markdown-Tokens`, `Vary: Accept`). The server
exposes no neighboring files over HTTP and only loads embedded data images.

To run the browser regression after building the binary, use `npm ci`,
`npx playwright install chromium` and `node scripts/test-preview.mjs`.

### PDF export from live preview

The preview header includes an **Export PDF** button linked to `GET /<token>/export.pdf`.
When requested, `sorane-preview` renders the active snapshot (including live `--editor-sync`
overlays and the selected `audience` / `target`) to standalone paged-media HTML and pipes it
through the `sorane-typeset` CLI binary:

```sh
cargo build --locked -p sorane-typeset --features cli
cargo run --locked --features preview-server --bin sorane-preview -- \
  --watch --typeset-bin target/debug/sorane-typeset --pdf-page-size A4 examples/preview.md
```

`sorane-preview` resolves `sorane-typeset` from `--typeset-bin PATH`, next to the `sorane-preview`
executable, or from `PATH`. Optional flags: `--pdf-page-size SIZE`,
`--pdf-writing-mode horizontal|vertical`,
`--pdf-standard default|pdf-a2b|pdf-a3b|pdf-a4|pdf-x4|pdf-ua1|pdf-a2b-ua1|pdf-a3b-ua1`,
repeatable `--pdf-attach PATH[:MIME[:DESC]]` (forwarded to `sorane-typeset --attach` for
PDF/A-3 embedded attachments), and `--pdf-font-regular`, `--pdf-font-bold`,
`--pdf-font-italic`, `--pdf-font-bold-italic`, `--pdf-font-mono`, `--pdf-font-cjk` (when omitted,
`--auto-fonts` is passed to `sorane-typeset`). Query parameters `audience`, `target`, `page_size`,
and `writing_mode` are also accepted on `export.pdf`.

Enable **Export checked public PDF** with an explicit checker path and
[a publication policy](editions-and-publication.md#check-shared-incident-report-artifacts).

```sh
sorane-preview --watch --publication-checker scripts/check-publication.py --publication-policy public-policy.json report.md
```

The checked button renders the current Markdown snapshot for the external
audience and student profile. Run it with `python3`, Poppler and `pypdf` on
the preview host. The server runs lint and publication checks before
returning the PDF.

## Pure Rust PDF typesetting (`sorane-typeset`)

For browser-free, deterministic CSS Paged Media PDF rendering (including Pure Rust 2D MathML,
`vertical-rl` JLREQ typography, named font families, `@font-face`, syntax-highlighted code blocks,
CMYK/spot colors, `PDF/A-2b` / `PDF/UA-1`, and WebPub manifests), use the companion
[`sorane-dev/typeset`](https://github.com/sorane-dev/typeset) crate and CLI:

```sh
sorane-typeset --auto-fonts --highlight --page-size A4 -o out.pdf page.md
sorane-typeset --webpub --auto-fonts -o book.pdf examples/publication-book/
```

See [`crates/sorane-typeset/README.md`](https://github.com/sorane-dev/typeset/blob/main/crates/sorane-typeset/README.md) and
[`crates/sorane-typeset/wasm/README.md`](https://github.com/sorane-dev/typeset/blob/main/crates/sorane-typeset/wasm/README.md) for the full
library, CLI, and `@sorane/typeset` WebAssembly reference.

## XML security auditing, Japanese official XML inspection, and XSLT rendering (`sorane-xml`)

`sorane-xml`, `@sorane/xml`, and the standalone / Strict-CSP
public document viewer (`viewer.html`) are maintained in the dedicated
[`sorane-dev/xml`](https://github.com/sorane-dev/xml) repository. See the
[Japanese Official XML and XSLT 1.0 Guide](https://github.com/sorane-dev/xml/blob/main/docs/gov-xml-guide.md)
and [e-Gov Adoption Readiness Guide](https://github.com/sorane-dev/xml/blob/main/docs/egov-adoption-readiness.md)
for the complete Rust, CLI, `sorane-mark` adapter, and WebAssembly reference.

## Regression tests

Run native library and CLI tests from this checkout. The suite
covers full Japanese and TOML document HTML, CLI errors, a long repeated input,
malformed input and mixed extensions. The CommonMark runner checks all 652
examples in the pinned 0.31.2 corpus. The companion runner checks YAML Test
Suite, toml-test 1.1, JSONTestSuite, and cmark-gfm tables, strikethrough, and task lists. GFM and
CommonMark policy differences are recorded by case and output fingerprint.
The metadata tests compare decoded values and validate both invalid inputs and
the crate's narrower metadata rules.

- **Fuzz and property robustness**: `tests/fuzz_robustness.rs` runs deterministic
  adversarial inputs and XSS invariants as part of `cargo test`; `fuzz/` provides
  standalone `cargo-fuzz` targets (`render_and_lint`, `highlight_and_theme`).
- **Benchmarks**: `benches/render_bench.rs` runs a zero-dependency benchmark table via
  `cargo bench --locked --all-features --bench render_bench` (or `--bench render_bench -- --quick` for a smoke pass).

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
cargo bench --locked --all-features --bench render_bench -- --quick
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

## Task-oriented CLI subcommands and `init` scaffolding

In addition to all flat legacy flags (which remain 100% supported under SemVer `1.x`), `sorane-render` supports task-oriented subcommands:

- `sorane-render init [--template spec|book|gov-doc|slides] [--force] [DIR]` — Scaffolds `sorane-mark.toml`, starter Markdown, VS Code recommendations, and CI workflows without overwriting existing files unless `--force` is passed.
- `sorane-render render [OPTIONS] [FILE|DIR|- ...]` — HTML fragments, `--standalone`, `--vivliostyle`/`--webpub`, `--typst`, `--xml2rfc`, or `--json`.
- `sorane-render lint [--sarif|--json] [--profile NAME] [--fix] [--deny-warnings] [FILE|DIR|- ...]` — Workspace and single-file linting.
- `sorane-render spec <extract|verify|diff|graph|suite|law-xml|law-amendment|trace> [OPTIONS]` — Semantic spec IR, FEEL decision verification, breaking diff, dependency graph, `[spec-suite]`, and legal XML tools.
- `sorane-render slides [--html|--json] [--brand TEXT] [--doc-id ID] [FILE|-]` — Strict-CSP 16:9 interactive HTML slide deck or structured JSON.
- `sorane-render ai <markdown|chunks|llms-txt> [OPTIONS] [FILE|DIR|- ...]` — Audience-isolated AI Markdown, RAG chunks, and `llms.txt` / `llms-full.txt`.
- `sorane-render schema <config|options|lint|spec-suite>` — Draft 2020-12 JSON Schema export.

## Offline MCP Server (`sorane-mcp`), GitHub Action, and Python Bindings

### `sorane-mcp` (Model Context Protocol over stdio)

Build or run the pure-Rust `#![forbid(unsafe_code)]` MCP server with `--features mcp`:

```sh
cargo run --locked --features mcp --bin sorane-mcp -- --root docs/ --audience external
```

- **Security boundaries**: In-memory only by default; `--root DIR` enables strictly root-confined, symlink-rejecting file reads and directory listing (`MAX_WALK_DEPTH = 32`, `MAX_WORKSPACE_FILES = 1024`, `MAX_FILE_BYTES = 4 MiB`); `--audience external` overrides front matter and caller arguments so agents cannot access `:::internal-only` or `[redacted: ...]` content.
- **Tools (11)**: `sorane_render`, `sorane_lint`, `sorane_lint_workspace`, `sorane_list_files`, `sorane_extract_specs`, `sorane_verify_decisions`, `sorane_diff_specs`, `sorane_spec_graph`, `sorane_ai_markdown`, `sorane_chunk`, and `sorane_fence_catalog`.

### Reusable GitHub Action (`action.yml`)

```yaml
- uses: sorane-dev/mark@v1
  with:
    mode: lint
    paths: spec/
    lint-profile: standards
    sarif-file: results.sarif
    deny-warnings: "true"
```

Supported modes: `lint` (SARIF 2.1.0), `spec-diff` (`--fail-on-breaking` + Job Summary), `render`, `ai-markdown`, `ai-chunks`, `llms-txt`, and `spec-suite`. Prebuilt release downloads are verified against `SHA256SUMS.txt`.

### Python Bindings (`bindings/python/`)

See [`bindings/python/README.md`](../bindings/python/README.md) for the `#![forbid(unsafe_code)]` PyO3 (`maturin`) extension and transparent `sorane-render` CLI fallback exposing `render`, `lint`, `chunk`, `export_ai_markdown`, `extract_specs`, `verify_decisions`, and `diff_specs` (with `audience="external"` default for RAG safety).

## Releases

Update the version in `Cargo.toml` (and `action.yml`, `bindings/python/pyproject.toml`, `bindings/python/Cargo.toml`, `editors/vscode/package.json`, `editors/zed/Cargo.toml`, `editors/zed/extension.toml`, and `SECURITY.md`; verified by `node scripts/check-editor-extensions.mjs`) and refresh `Cargo.lock`.
After CI passes on `main`, push the matching tag, for example `v1.4.0`. The
[publish workflow](../.github/workflows/publish.yml) checks the tag and the successful CI
run for its commit, then publishes `sorane-mark` using
crates.io Trusted Publishing. The [release workflow](../.github/workflows/release.yml)
builds cross-platform archives (`sorane-render`, `sorane-preview`, `sorane-lsp`, and `sorane-mcp` across
Linux x86_64/aarch64, macOS Apple Silicon/Intel, and Windows x86_64) alongside the
`@sorane/mark` Wasm tarball (including `@sorane/mark/lite`), the VS Code extension (`sorane-mark-<version>.vsix`),
CycloneDX 1.6 SBOM, and `SHA256SUMS.txt` on GitHub Releases (with opt-in npm Trusted
Publishing when `ENABLE_NPM_PUBLISH` is set, and opt-in Marketplace / Open VSX publishing
when `ENABLE_VSCODE_PUBLISH` is set).
Run workflows manually from `main` to verify builds without cutting a release tag.
To rebuild and publish GitHub Release assets for an existing tag, dispatch the
release workflow from `main` with `release_tag` set to that tag.

