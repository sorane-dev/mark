# sorane-markup

A Rust library and CLI for rendering Markdown with Sorane extensions. The same
crate builds for native platforms and WebAssembly. It accepts UTF-8 strings and
produces HTML fragments, structured metadata, heading IDs, a fence inventory,
and rendering diagnostics. It also renders structured data previews.

## Use from Rust

```rust
use sorane_markup::{RenderOptions, render};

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
TOML and close the block with the same delimiter on its own line. A line within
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

From the soraneSites checkout with Rust 1.96 or newer:

```sh
cargo run --locked --manifest-path rust/Cargo.toml -p sorane-markup --bin sorane-render -- page.md
cargo run --locked --manifest-path rust/Cargo.toml -p sorane-markup --bin sorane-render -- --json page.md
```

With `-` or no input path, the command reads from standard input. Supply a JSON
file with `--options FILE` to resolve glossary terms. The [`options.json` test
fixture](tests/fixtures/options.json) shows its structure. The `wasm` feature
exports `render_json(source, options_json)` when targeting `wasm32-unknown-unknown`.
The JSON result is the same as the native CLI output with `--json`.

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

The previews accept UTF-8 with an optional BOM. Each source is limited to
1 MiB, the rendered HTML to 2 MiB, the tree to 32 levels, and the table to 1,000
fields. CSV and TSV count each header and data cell toward that limit.

## Syntax and rendering

- CommonMark blocks and inlines, plus pipe tables with alignment, task lists,
  strikethrough, and named footnotes with return links.
- Explicit heading IDs such as `## 手続 {#apply}` and stable, unique generated
  IDs. The heading inventory is in document order.
- Ruby using `{漢字|かんじ}`, `漢字《かんじ》`, or `｜親文字《よみ》`. Escape a pipe as
  `\|` inside a pipe table. `==highlight==`, `++underline++`, `^superscript^`, and
  `~subscript~` are also supported.
- Callouts using `> [!WARNING] Title`, including `+` and `-` for disclosure
  state. `x-ibis-blocks` in the front matter can supply a title and tone.
- `[[term:id]]` and `[[term:id|label]]` resolve against a supplied glossary.
  Unresolved terms produce a visible label and a diagnostic.
- Inline `$…$`, display `$$…$$`, and `math`, `latex`, or `tex` fences render to
  MathML. Invalid formulas produce escaped source and a diagnostic.
- Relative `.md` links become `.html`. Raw HTML is shown as text and unsafe URL
  schemes are stripped while keeping the label. Markdown processing does not
  read files or make network requests.
- Diagram and UI mockup fences are retained as code and exposed in the fence
  inventory. Hosts can supply their own renderers. This release covers the
  extensions listed above, with an independent browser-oriented output model.

## Regression tests

Run native library and CLI tests from the soraneSites checkout. The suite
covers full Japanese and TOML document HTML, CLI errors, a long repeated input,
malformed input and mixed extensions. The CommonMark runner checks all 652
examples in the pinned 0.31.2 corpus. The companion runner checks YAML Test
Suite, toml-test 1.1, JSONTestSuite, and cmark-gfm tables, strikethrough, and task lists. GFM and
CommonMark policy differences are recorded by case and output fingerprint.
The metadata tests compare decoded values and validate both invalid inputs and
the crate's narrower metadata rules.

CI compares native and Node Wasm JSON, including structured previews, metadata
errors, and JSON options errors. It checks the actual Sites YAML configuration
against the TypeScript reader, then renders the Japanese reference and structured
previews with Wasm in Chromium and checks the DOM under a strict CSP. It also
checks the crate archive.

```sh
cargo test --locked --manifest-path rust/Cargo.toml --all-features
scripts/test-markup-commonmark.sh
scripts/test-markup-corpora.sh
cargo package --locked --manifest-path rust/Cargo.toml -p sorane-markup --all-features
```

The corpus runners download pinned upstream inputs and check their SHA-256.
The authored Rust tests run offline once their dependencies have been fetched.

## License

Licensed under either the [MIT license](LICENSE-MIT) or the [Apache License,
Version 2.0](LICENSE-APACHE), at your option.
