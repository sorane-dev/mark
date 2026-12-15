# CLI, Language Server, Live Preview, and Testing

Back to [README](../README.md).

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


## Multi-output exports (chunks, resolved Markdown, standalone HTML)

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


## Language server (`sorane-lsp`)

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


## Live browser preview

Open [examples/preview.md](../examples/preview.md) in Zed from this checkout.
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
