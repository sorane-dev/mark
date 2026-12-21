# @sorane/gov-xml

Clean-room, permissive-licensed (`MIT OR Apache-2.0`) Japanese official XML reader and pure-Rust XSLT 1.0 form renderer compiled to WebAssembly.

## Variants

| Variant | Exports | Included Features |
| --- | --- | --- |
| `full` (default) | `inspectXml*`, `renderXmlWithXslJson`, `renderPackageJson` | XML inspection, pure-Rust XSLT 1.0 engine, HTML sanitizer, ZIP package reader |
| `compact` | `inspectXml*` | XML inspection only (smaller bundle without XSLT or ZIP) |

## Usage

```js
import {
  inspectXmlJson,
  inspectXmlMarkdown,
  inspectXmlHtml,
  inspectXmlSvg,
  renderXmlWithXslJson,
  renderPackageJson,
} from "@sorane/gov-xml";

// Inspect an e-Gov / e-Tax / MynaPortal / JP PINT / JMA / JPO / CALS XML document
const summaryJson = await inspectXmlJson(xmlBytes);
const markdown = await inspectXmlMarkdown(xmlBytes);
const html = await inspectXmlHtml(xmlBytes);
const svg = await inspectXmlSvg(xmlBytes);

// Transform XML with an explicit XSL stylesheet (full variant)
const renderedJson = await renderXmlWithXslJson(xmlBytes, xslBytes);

// Render an official document ZIP package (full variant)
const packageJson = await renderPackageJson(zipBytes);

// Use the smaller inspection-only bundle
const compactJson = await inspectXmlJson(xmlBytes, { variant: "compact" });
```

## License

Licensed under either the [MIT license](./LICENSE-MIT) or the [Apache License, Version 2.0](./LICENSE-APACHE), at your option.
