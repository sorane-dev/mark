# `@sorane/mark`

WebAssembly Markdown renderer with Sorane extensions, dual light/dark themes, split lazy-loaded diagram modules, and a `<sorane-mark>` Web Component.

## Exports

- `@sorane/mark` (`./loader.mjs`):
  - **Typed high-level API**: `render`, `renderThemed`, `lint`, `chunks`, `exportAiMarkdown`, `extractSpecs`, `buildSpecGraph`, `verifyDecisionTables`, `diffSpecs`, `analyze`, `selectBody`, `parseSlideDeck`, `preview`, `jsonSchema`.
  - **Low-level JSON / string API**: `renderJson`, `renderThemedJson`, `renderStandaloneHtml`, `fenceHtml`, `previewJson`, `chunksJson`, `resolveMarkdown`, `selectBodyJson`, `analyzeJson`, `lintJson`, `fenceCacheKey`.
- `@sorane/mark/lite` (`./lite.mjs`): minimal render-only Wasm bundle (`render`, `renderHtml`, `renderJson`, `builtinThemeYaml`) built with `--no-default-features --features wasm-lite` for lightweight browser viewers.
- `@sorane/mark/element` (`./element.mjs`): `<sorane-mark>` Custom Element with Shadow DOM styling.
- `@sorane/mark/css` (`./sorane-mark.css`): base Japanese composition, dual-theme toggle, and syntax highlighting stylesheet.
- `@sorane/mark/themes/*`: bundled theme YAML presets (`light.yaml`, `dark.yaml`, `dads.yaml`, `carbon.yaml`).

## Quick Examples

### Typed ES Module API

```ts
import { render, lint, chunks } from "@sorane/mark";

const cache = new Map<string, string>();
const doc = await render(markdown, { highlight_code: true, audience: "external" }, {
  cache,
  customFence(req) {
    if (req.language !== "badge") return null;
    return `<span class="badge">${req.source.trim()}</span>`;
  },
});

const report = await lint(markdown, { audience: "external" }, { profile: "standards" });
const rag = await chunks(markdown, { audience: "external" }, { max_chars: 1000, repeat_table_headers: true });
```

### Web Component

```html
<script type="module" src="@sorane/mark/element"></script>
<sorane-mark theme="auto" highlight>
  <script type="text/markdown">
# 案内

```rust
fn main() {
    println!("hello");
}
```
  </script>
</sorane-mark>
```

`<sorane-mark>` supports `theme="auto" | "light" | "dark"` (tracking OS `prefers-color-scheme` changes automatically in `auto` mode), `theme-yaml`, `highlight`, `audience`, `manual-profile`, `heading-ids`, `critic-markup`, `targets`, `preserve-speaker-notes`, and `value` attributes (alongside `targets` and `preserveSpeakerNotes` JS properties).
