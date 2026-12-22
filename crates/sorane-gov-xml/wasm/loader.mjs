// SPDX-License-Identifier: MIT OR Apache-2.0

const loaded = new Map();
const textEncoder = new TextEncoder();

function resolveVariant(variant) {
  const name = variant ?? "full";
  if (name !== "full" && name !== "compact") {
    throw new Error(`Unknown @sorane/gov-xml variant: ${name} (expected "full" or "compact")`);
  }
  return name;
}

function toBytes(input) {
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  if (typeof input === "string") return textEncoder.encode(input);
  throw new TypeError("input must be a Uint8Array, ArrayBuffer, ArrayBufferView, or string");
}

/**
 * Initialize and cache the `@sorane/gov-xml` WebAssembly module.
 * Works seamlessly in both browsers (`fetch`) and Node.js (`file://`).
 */
export async function initGovXml(options = {}) {
  const variant = resolveVariant(options.variant);
  const customKey =
    options.moduleUrl || options.wasmUrl || options.wasmBytes
      ? `${variant}:${String(options.moduleUrl ?? "")}:${String(options.wasmUrl ?? "")}:${options.wasmBytes ? "bytes" : ""}`
      : variant;

  const existing = loaded.get(customKey);
  if (existing && !options.wasmBytes) return existing;

  const ready = (async () => {
    const moduleTarget = options.moduleUrl ?? new URL(`./${variant}/sorane_gov_xml.js`, import.meta.url);
    const mod = await import(typeof moduleTarget === "string" ? moduleTarget : moduleTarget.href);

    if (options.wasmBytes) {
      await mod.default({ module_or_path: options.wasmBytes });
    } else {
      const wasmTarget = options.wasmUrl ?? new URL(`./${variant}/sorane_gov_xml_bg.wasm`, import.meta.url);
      const url = typeof wasmTarget === "string" ? new URL(wasmTarget, import.meta.url) : wasmTarget;
      if (url.protocol === "file:" && typeof process !== "undefined" && process.versions?.node) {
        const { readFile } = await import("node:fs/promises");
        await mod.default({ module_or_path: await readFile(url) });
      } else {
        await mod.default({ module_or_path: url });
      }
    }
    return mod;
  })();

  if (!options.wasmBytes) {
    loaded.set(customKey, ready);
    ready.catch(() => {
      if (loaded.get(customKey) === ready) loaded.delete(customKey);
    });
  }
  return ready;
}

/**
 * Inspect raw XML or ZIP bytes and return a JSON-serialized `GovDocument`.
 */
export async function inspectXmlJson(input, options = {}) {
  const mod = await initGovXml(options);
  return mod.inspect_xml_json(toBytes(input));
}

/**
 * Inspect raw XML or ZIP bytes and return rendered Markdown.
 */
export async function inspectXmlMarkdown(input, options = {}) {
  const mod = await initGovXml(options);
  return mod.inspect_xml_markdown(toBytes(input));
}

/**
 * Inspect raw XML or ZIP bytes and return rendered HTML summary markup.
 */
export async function inspectXmlHtml(input, options = {}) {
  const mod = await initGovXml(options);
  return mod.inspect_xml_html(toBytes(input));
}

/**
 * Inspect raw XML or ZIP bytes and return a summary SVG card.
 */
export async function inspectXmlSvg(input, options = {}) {
  const mod = await initGovXml(options);
  return mod.inspect_xml_svg(toBytes(input));
}

function serializeViews(views) {
  if (typeof views === "string") return views;
  if (views && typeof views === "object") return JSON.stringify(views);
  throw new TypeError("views must be a JSON string, view object, or array of view objects");
}

/**
 * Inspect raw XML or ZIP bytes with custom JSON view definitions (single object, array, or JSON string)
 * and return a JSON-serialized `GovDocument`.
 */
export async function inspectXmlWithViewsJson(input, views, options = {}) {
  const mod = await initGovXml(options);
  return mod.inspect_xml_with_views_json(toBytes(input), serializeViews(views));
}

/**
 * Inspect raw XML or ZIP bytes with custom JSON view definitions and return rendered Markdown.
 */
export async function inspectXmlWithViewsMarkdown(input, views, options = {}) {
  const mod = await initGovXml(options);
  return mod.inspect_xml_with_views_markdown(toBytes(input), serializeViews(views));
}

/**
 * Inspect raw XML or ZIP bytes with custom JSON view definitions and return rendered HTML summary markup.
 */
export async function inspectXmlWithViewsHtml(input, views, options = {}) {
  const mod = await initGovXml(options);
  return mod.inspect_xml_with_views_html(toBytes(input), serializeViews(views));
}

/**
 * Transform a single XML document using an explicit XSL stylesheet and return a JSON summary.
 * Requires the `"full"` variant.
 */
export async function renderXmlWithXslJson(xmlInput, xslInput, options = {}) {
  const variant = resolveVariant(options.variant);
  const mod = await initGovXml({ ...options, variant });
  if (typeof mod.render_xml_with_xsl_json !== "function") {
    throw new Error(
      `renderXmlWithXslJson requires the @sorane/gov-xml "full" variant (loaded "${variant}")`,
    );
  }
  return mod.render_xml_with_xsl_json(toBytes(xmlInput), toBytes(xslInput));
}

/**
 * Transform and sanitize an official document ZIP package and return a JSON summary object.
 * Requires the `"full"` variant.
 */
export async function renderPackageJson(zipBytes, options = {}) {
  const variant = resolveVariant(options.variant);
  const mod = await initGovXml({ ...options, variant });
  if (typeof mod.render_package_json !== "function") {
    throw new Error(
      `renderPackageJson requires the @sorane/gov-xml "full" variant (loaded "${variant}")`,
    );
  }
  return mod.render_package_json(toBytes(zipBytes));
}
