# `@sorane/typeset`

Pure Rust, zero-MPL CSS Paged Media typesetting and deterministic PDF engine compiled to WebAssembly.

All fonts must be supplied explicitly as raw TTF/OTF/TTC bytes (`Uint8Array` / `ArrayBuffer`) so output is byte-identical across browsers, Node.js, and native x86_64/arm64 hosts.

## Variants

- **`full`** (default): includes embedded SVG vector rendering via `usvg` + `krilla-svg`.
- **`compact`**: built with `--no-default-features --features wasm` (omits `usvg` / `resvg` / `krilla-svg` for smaller bundles while preserving text, tables, footnotes, `vertical-rl`, raster PNG/JPEG/WebP, CMYK/spot colors, PDF/A-2b, and PDF/UA-1).

Both variants default to the non-LSTM UAX #14 segmenter (`icu_segmenter/compiled_data`) for compact bundle size; complex Southeast Asian line breaking (Thai/Lao/Khmer/Myanmar) can be enabled in Rust builds via `--features sea-line-break`.

## Usage

```js
import { createFontBundle, renderHtmlToPdf, renderWebPubToPdf } from "@sorane/typeset";

const fonts = await createFontBundle([
  { role: "regular", bytes: regularTtf },
  { role: "bold", bytes: boldTtf },
  { role: "cjk-fallback", bytes: cjkTtf },
]);

try {
  const pdf = await renderHtmlToPdf("<!doctype html><h1>Hello 組版</h1>", fonts, {
    title: "Sample",
    lang: "ja",
    variant: "full", // or "compact"
  });
} finally {
  fonts.free();
}
```
