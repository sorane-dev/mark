# sorane-typeset

A browser-independent, deterministic, Pure Rust CSS Paged Media typesetting engine (`MIT OR Apache-2.0`).

`sorane-typeset` parses HTML5, CSS Paged Media / GCPM, Presentation MathML, and W3C / Vivliostyle Web Publications (`publication.json`) directly into PDF bytes — with zero MPL dependencies, zero C++ toolchains, zero network access, and zero hidden host-font scanning.

## Design Guarantees

- **Permissive license (`MIT OR Apache-2.0`)**: safe for embedding in CLIs, libraries, desktop apps, and WebAssembly bundles.
- **Byte-identical determinism**: identical inputs, stylesheets, and explicit font bytes produce byte-identical `FragmentTree` JSON and PDF output across native and `wasm32-unknown-unknown`.
- **No implicit system font scanning**: fonts are supplied explicitly via `FontBundle`, inline `@font-face` (`data:` base64 URIs / `local(...)`), or CLI `--auto-fonts` at the binary boundary only.
- **Hardened offline parsing**: embedded SVGs block local filesystem reads via `<image href>` and nested SVG/SVGZ data URIs (allowing bounded inline raster images up to 8 MiB), WebPub manifest file resolution enforces `canonicalize`-based directory containment against symlink escapes, and MathML recursion is bounded (`MAX_MATHML_DEPTH = 128`).
- **WASM-first**: ships both `full` (SVG + `sea-line-break`) and `compact` (`--no-default-features --features wasm`) builds with a TypeScript/JS wrapper in [`wasm/`](wasm/README.md).

## Capabilities

| Area | Implemented Features |
| --- | --- |
| **CSS Paged Media & GCPM** | `@page` (`:first`, `:left`, `:right`, `:blank`, named pages), 16 margin boxes, `string-set` & `string()` policies (`first`/`start`/`last`/`first-except`), `position: running()` / `content: element()`, general scoped CSS Counters (`counter-reset`/`counter-set`/`counter-increment`), CSS Counter Styles Level 3 (`@counter-style` with `cyclic`/`fixed`/`symbolic`/`alphabetic`/`numeric`/`additive`/`extends`, `range`/`pad`/`negative`/`fallback`, Japanese built-ins `hiragana`/`katakana`/`hiragana-iroha`/`katakana-iroha`, `list-style-type` & dynamic marker width), `target-counter()`, `target-text()` (`content`/`before`/`after`/`first-letter`), `leader()`, multi-pass convergence |
| **Pagination & Containers** | Fragmentation-first pagination, `break-before`/`after`/`inside: avoid` (snapshot-and-retry), `orphans`/`widows`, `box-decoration-break: slice \| clone`, multi-page container chrome (horizontal & vertical), `column-count`/`column-gap`/`column-rule`/`column-span: all`, page floats (`top`/`bottom`/`block-start`/`block-end`) |
| **Sizing & Expressiveness** | `var()` custom properties (case-insensitive), `border-radius`, per-side accent borders, `width`/`min-width`/`max-width`/`margin: auto` centering for blocks, images, and tables, `line-height`/`text-indent`/`letter-spacing`, `text-align: justify` (Latin & CJK), inline chips & `text-decoration` |
| **Tables, Flex/Grid, Footnotes** | Content-driven column widths, `colspan`/`rowspan`, repeating `<thead>`, `taffy` sub-layout for non-fragmented Flex/Grid cards, `float: footnote` with `@footnote` area shrinking and `footnote-policy: auto \| line` |
| **Fonts & Code Highlighting** | Role fonts (`Regular`/`Bold`/`Italic`/`BoldItalic`/`Mono`/`CjkFallback`), named font families (`add_named_font`, `add_family_alias`, OpenType `name` lookup), inline `@font-face`, syntax-highlighted `<pre><code>` preserving `.hl-*` colors, styles, and diff backgrounds |
| **Pure Rust 2D MathML** | OpenType `MATH` v1.0 table parser (`MathConstants`, `italicsCorrection`, `topAccentAttachment`, `MathVariants` with safe geometric fallbacks), `<mfrac>` (incl. `linethickness="0"` binomials), `<msup>`/`<msub>`/`<msubsup>`/`<mmultiscripts>`, `<msqrt>`/`<mroot>`, `<munder>`/`<mover>`/`<munderover>` (`movablelimits`), `<mtable>`/`<mtr>`/`<mtd>`, `<mfenced>`, `<mspace>`, `<mphantom>`, `<merror>`, `<menclose>`, `<semantics>`, stretchy vector delimiters, large-operator axis centering, Plane-1 Mathematical Alphanumeric fallback (`U+1D400..=U+1D7FF`) |
| [Japanese legislation](../../examples/legislation/README.md) | Vertical columns with rules, hanging article labels, repeating comparison headers and a CLI for five legislative papers from one `.law.json` manuscript |
| **Japanese Vertical & Horizontal Ruby** | `vertical-rl` RTL spread parity (`:left`/`:right`), OpenType `vert` GSUB, Format 14 IVS preservation, UAX #50 rotation, tate-chu-yoko (`text-combine-upright: all`), emphasis marks (圏点), JLREQ kinsoku & hanging punctuation, consecutive punctuation compression (約物詰め, §3.1.4), line-start opening bracket half-width kerning (行頭始め括弧半角起こし, §3.1.5, vertical & horizontal), CJK-Latin spacing (和欧間アキ, §3.2.2), vertical & horizontal 2-tier ruby (`ruby-position: over \| under`, `ruby-align: start \| center \| space-around \| space-between`, `<rp>` suppression, mono-ruby pairs) & jukugo ruby overhang (§3.3), vertical `text-align: justify`, horizontal islands (`<pre>`, `<table>`, `<svg>`, `<math display="block">`) |
| **Commercial Print & Standards** | `bleed` & `marks` (`/TrimBox`/`/BleedBox`, crop & registration marks), `DeviceCMYK` & PDF `Separation` spot colors, Tagged PDF (`/StructTreeRoot`), outlines, clickable links, `PDF/A-2b` & `PDF/UA-1` validation |
| **Multi-chapter WebPub** | `publication.json` manifest loading and concatenation via `render_webpub_directory_to_pdf` |

## Rust Library Usage

```rust
use sorane_typeset::{
    font::{FontBundle, FontRole},
    pdf::PdfOptions,
    render_html_to_pdf,
};

let mut fonts = FontBundle::new();
fonts.add_font(FontRole::Regular, std::fs::read("DejaVuSans.ttf")?, 0)?;
fonts.add_font(FontRole::CjkFallback, std::fs::read("ipag.ttf")?, 0)?;

let html = r#"<!doctype html><html lang="ja"><body><h1>Hello</h1><p>組版テスト</p></body></html>"#;
let (_fragment_tree, pdf_bytes) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default())?;
std::fs::write("out.pdf", pdf_bytes)?;
```

## CLI Usage (`--features cli`)

```sh
# Render Markdown to PDF using common OS fonts
cargo run --locked -p sorane-typeset --features cli -- --auto-fonts --highlight --page-size A4 -o out.pdf page.md

# Explicit deterministic fonts + named font family + IR JSON dump
cargo run --locked -p sorane-typeset --features cli -- \
  --font-regular DejaVuSans.ttf \
  --font-cjk ipag.ttf \
  --font-family "Body=DejaVuSerif.ttf" \
  --writing-mode vertical \
  --page-size JIS-B5 \
  --dump-ir layout.json \
  -o book.pdf book.md

# Render a W3C / Vivliostyle WebPub directory
cargo run --locked -p sorane-typeset --features cli -- --webpub --auto-fonts -o book.pdf examples/publication-book/

# Stream standalone HTML from stdin to PDF on stdout
cat page.html | sorane-typeset --from html --auto-fonts - -o - > page.pdf
```

## WebAssembly (`@sorane/typeset`)

Build both `full` and `compact` bundles with `crates/sorane-typeset/wasm/build.sh` and verify native/WASM byte-identical parity with:

```sh
node scripts/test-typeset-wasm.mjs <wasm-out-dir> target/debug/sorane-typeset
node scripts/test-typeset-wasm.mjs <wasm-out-dir> target/debug/sorane-typeset --compact
```

See [`wasm/README.md`](wasm/README.md) for the JavaScript/TypeScript API (`addFont`, `addNamedFont`, `renderHtmlToPdf`, `renderWebPubToPdf`).

## `sorane-preview` Integration

`sorane-preview` exposes `GET /<token>/export.pdf` (and an **Export PDF** button in the header toolbar) that renders the active document (including live `--editor-sync` overlays, `audience`, and `target` overrides) into standalone HTML and pipes it through the `sorane-typeset` CLI binary:

```sh
cargo build --locked -p sorane-typeset --features cli
cargo run --locked --features preview-server --bin sorane-preview -- \
  --watch --typeset-bin target/debug/sorane-typeset --pdf-page-size A4 examples/preview.md
```

Additional flags: `--pdf-writing-mode horizontal|vertical`, `--pdf-font-regular`, `--pdf-font-bold`, `--pdf-font-italic`, `--pdf-font-bold-italic`, `--pdf-font-mono`, and `--pdf-font-cjk`.

## Feature Flags

| Feature | Purpose |
| --- | --- |
| `default` (`svg`) | Embedded SVG rendering via `krilla-svg` and `usvg` |
| `sea-line-break` | Dictionary-backed Thai/Lao/Khmer/Burmese line breaking via `icu_segmenter/auto` |
| `cli` | Builds the standalone `sorane-typeset` CLI binary (with optional `sorane-mark` Markdown input) |
| `wasm` | Exposes `wasm-bindgen` bindings for `wasm32-unknown-unknown` |

## License

Licensed under either the [MIT license](../../LICENSE-MIT) or the [Apache License, Version 2.0](../../LICENSE-APACHE), at your option.
