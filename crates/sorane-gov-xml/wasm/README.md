# @sorane/gov-xml

Clean-room, permissive-licensed (`MIT OR Apache-2.0`) Japanese official XML reader and pure-Rust XSLT 1.0 form renderer compiled to WebAssembly.

## Variants

| Variant | Exports | Included Features |
| --- | --- | --- |
| `full` (default) | `inspectXml*`, `inspectXmlWithViews*`, `renderXmlWithXslJson`, `renderPackageJson` | XML inspection (incl. custom `xml_view` v1/v2 JSON views), pure-Rust XSLT 1.0 engine, HTML sanitizer, ZIP package reader |
| `compact` | `inspectXml*`, `inspectXmlWithViews*` | XML inspection (incl. custom `xml_view` v1/v2 JSON views) only (smaller bundle without XSLT or ZIP) |

## Usage

```js
import {
  inspectXmlJson,
  inspectXmlMarkdown,
  inspectXmlHtml,
  inspectXmlSvg,
  inspectXmlWithViewsJson,
  inspectXmlWithViewsMarkdown,
  inspectXmlWithViewsHtml,
  renderXmlWithXslJson,
  renderPackageJson,
} from "@sorane/gov-xml";

// Inspect an e-Gov / e-Tax / MynaPortal / JP PINT / JMA / JPO / CALS / MOJ XML document
const summaryJson = await inspectXmlJson(xmlBytes);
const markdown = await inspectXmlMarkdown(xmlBytes);
const html = await inspectXmlHtml(xmlBytes);
const svg = await inspectXmlSvg(xmlBytes);

// Inspect with custom xml_view v1/v2 JSON definitions (object, array, or JSON string)
const customJson = await inspectXmlWithViewsJson(xmlBytes, viewDef);
const customMd = await inspectXmlWithViewsMarkdown(xmlBytes, [viewDef]);
const customHtml = await inspectXmlWithViewsHtml(xmlBytes, viewDef);

// Transform XML with an explicit XSL stylesheet (full variant)
const renderedJson = await renderXmlWithXslJson(xmlBytes, xslBytes);

// Render an official document ZIP package (full variant)
const packageJson = await renderPackageJson(zipBytes);

// Use the smaller inspection-only bundle
const compactJson = await inspectXmlJson(xmlBytes, { variant: "compact" });
```

## License

Licensed under either the [MIT license](./LICENSE-MIT) or the [Apache License, Version 2.0](./LICENSE-APACHE), at your option.
