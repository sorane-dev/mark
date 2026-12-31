// SPDX-License-Identifier: MIT OR Apache-2.0

const imports = new Map([
  ["core", () => import("./core/sorane_mark.js")],
  ["diagrams", () => import("./diagrams/sorane_mark.js")],
  ["maps", () => import("./maps/sorane_mark.js")],
  ["plantuml", () => import("./plantuml/sorane_mark.js")],
  ["specifications", () => import("./specifications/sorane_mark.js")],
  ["browser-mockups", () => import("./browser-mockups/sorane_mark.js")],
  ["calendars", () => import("./calendars/sorane_mark.js")],
  ["canvases", () => import("./canvases/sorane_mark.js")],
  ["rdf", () => import("./rdf/sorane_mark.js")],
  ["terminals", () => import("./terminals/sorane_mark.js")],
  ["references", () => import("./references/sorane_mark.js")],
  ["grammars", () => import("./grammars/sorane_mark.js")],
]);
const modules = new Map();
const SHA384_SRI_RE = /^sha384-[A-Za-z0-9+/]{64}$/;
const BUILTIN_WASM_INTEGRITY = /* @WASM_INTEGRITY_MAP@ */ null;
const manifestCache = new Map();
const textEncoder = new TextEncoder();

let integrityConfig = {
  integrityMap: null,
  manifestUrl: null,
  allowUnverified: false,
};

function toDigestBytes(input) {
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  if (typeof input === "string") return textEncoder.encode(input);
  throw new TypeError("input must be a Uint8Array, ArrayBuffer, ArrayBufferView, or string");
}

function bytesToBase64Integrity(bytes) {
  if (typeof Buffer !== "undefined") {
    return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString("base64");
  }
  let binary = "";
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) {
    binary += String.fromCharCode(...bytes.subarray(i, i + step));
  }
  return btoa(binary);
}

/**
 * Compute a CNSA 2.0 compliant SHA-384 SRI digest (`sha384-<base64>`) for raw bytes.
 */
export async function computeBytesSha384Sri(input) {
  const subtle = globalThis.crypto?.subtle;
  if (!subtle) {
    throw new Error("SubtleCrypto is required to verify WebAssembly integrity");
  }
  const bytes = toDigestBytes(input);
  const digest = new Uint8Array(await subtle.digest("SHA-384", bytes));
  return `sha384-${bytesToBase64Integrity(digest)}`;
}

/**
 * Verify raw bytes against an expected SHA-384 SRI digest (`sha384-<64 base64 chars>`).
 * Fails closed on invalid digest format or mismatch.
 */
export async function verifyBytesSha384(input, expectedSri, label = "@sorane/mark WebAssembly artifact") {
  if (typeof expectedSri !== "string" || !SHA384_SRI_RE.test(expectedSri)) {
    throw new Error(`Invalid SHA-384 SRI digest for ${label}: ${String(expectedSri)}`);
  }
  const actual = await computeBytesSha384Sri(input);
  if (actual !== expectedSri) {
    throw new Error(`SHA-384 integrity mismatch for ${label} (expected ${expectedSri}, got ${actual})`);
  }
  return actual;
}

/**
 * Configure SHA-384 integrity verification for `@sorane/mark` split Wasm modules.
 */
export function configureWasmIntegrity(options = {}) {
  const nextMap = options.integrityMap ? { ...options.integrityMap } : null;
  if (nextMap) {
    for (const [k, v] of Object.entries(nextMap)) {
      if (typeof v !== "string" || !SHA384_SRI_RE.test(v)) {
        throw new Error(`Invalid SHA-384 SRI digest for module "${k}": ${String(v)}`);
      }
    }
  }
  integrityConfig = {
    integrityMap: nextMap,
    manifestUrl: options.manifestUrl ?? null,
    allowUnverified: options.allowUnverified === true,
  };
  manifestCache.clear();
}

async function readManifestIntegrity(manifestUrl, key) {
  const url = typeof manifestUrl === "string" ? new URL(manifestUrl, import.meta.url) : manifestUrl;
  let pending = manifestCache.get(url.href);
  if (!pending) {
    pending = (async () => {
      if (url.protocol === "file:" && typeof process !== "undefined" && process.versions?.node) {
        const { readFile } = await import("node:fs/promises");
        return JSON.parse(await readFile(url, "utf8"));
      }
      const res = await fetch(url, { credentials: "same-origin", redirect: "error" });
      if (!res.ok) {
        throw new Error(`Failed to fetch @sorane/mark manifest (${res.status}): ${url.href}`);
      }
      return res.json();
    })();
    manifestCache.set(url.href, pending);
    pending.catch(() => {
      if (manifestCache.get(url.href) === pending) manifestCache.delete(url.href);
    });
  }
  const manifest = await pending;
  const entry = manifest?.files?.[key];
  const sri = typeof entry?.integrity === "string"
    ? entry.integrity
    : typeof entry?.sha384 === "string"
      ? entry.sha384
      : null;
  if (!sri || !SHA384_SRI_RE.test(sri)) {
    throw new Error(`Missing or invalid SHA-384 integrity entry for "${key}" in ${url.href}`);
  }
  return sri;
}

async function resolveExpectedIntegrity(name) {
  const key = `${name}/sorane_mark_bg.wasm`;
  if (integrityConfig.integrityMap) {
    const pinned = integrityConfig.integrityMap[key] ?? integrityConfig.integrityMap[name];
    if (pinned !== undefined) {
      if (typeof pinned !== "string" || !SHA384_SRI_RE.test(pinned)) {
        throw new Error(`Invalid SHA-384 SRI digest for module "${name}": ${String(pinned)}`);
      }
      return pinned;
    }
  }
  if (integrityConfig.allowUnverified === true) {
    return null;
  }
  const builtin = BUILTIN_WASM_INTEGRITY && typeof BUILTIN_WASM_INTEGRITY === "object"
    ? BUILTIN_WASM_INTEGRITY[key]
    : undefined;
  if (typeof builtin === "string" && SHA384_SRI_RE.test(builtin)) {
    return builtin;
  }
  const manifestTarget = integrityConfig.manifestUrl ?? new URL("./manifest.json", import.meta.url);
  return readManifestIntegrity(manifestTarget, key);
}

function load(name) {
  const existing = modules.get(name);
  if (existing) return existing;
  const importModule = imports.get(name);
  if (!importModule) throw new Error(`Unknown fence module ${name}`);
  const ready = (async () => {
    const expectedSri = await resolveExpectedIntegrity(name);
    const module = await importModule();
    const wasm = new URL(`./${name}/sorane_mark_bg.wasm`, import.meta.url);
    if (wasm.protocol === "file:" && typeof process !== "undefined" && process.versions?.node) {
      const { readFile } = await import("node:fs/promises");
      const bytes = await readFile(wasm);
      if (expectedSri) {
        await verifyBytesSha384(bytes, expectedSri, wasm.href);
        const compiled = await WebAssembly.compile(bytes);
        await module.default({ module_or_path: compiled });
      } else {
        await module.default({ module_or_path: bytes });
      }
    } else if (expectedSri) {
      const res = await fetch(wasm, {
        integrity: expectedSri,
        credentials: "same-origin",
        redirect: "error",
      });
      if (!res.ok) {
        throw new Error(`Failed to fetch @sorane/mark Wasm (${res.status}): ${wasm.href}`);
      }
      const bytes = new Uint8Array(await res.arrayBuffer());
      await verifyBytesSha384(bytes, expectedSri, wasm.href);
      const compiled = await WebAssembly.compile(bytes);
      await module.default({ module_or_path: compiled });
    } else {
      await module.default({ module_or_path: wasm });
    }
    return module;
  })();
  modules.set(name, ready);
  ready.catch(() => {
    if (modules.get(name) === ready) modules.delete(name);
  });
  return ready;
}

/** Get the selected Markdown and source map using the core module alone. */
export async function selectBodyJson(source, optionsJson) {
  const core = await load("core");
  return core.select_body_json(source, optionsJson);
}

/** Analyze document structure using the core module alone. */
export async function analyzeJson(source, optionsJson) {
  const core = await load("core");
  return core.analyze_json(source, optionsJson);
}

/** Lint a Markdown document using the core module alone. */
export async function lintJson(source, optionsJson, lintOptionsJson) {
  const core = await load("core");
  return core.lint_json(source, optionsJson, lintOptionsJson);
}

/** Split the selected document edition into structured chunks using the core module alone. */
export async function chunksJson(source, optionsJson, chunkOptionsJson) {
  const core = await load("core");
  return core.chunks_json(source, optionsJson, chunkOptionsJson);
}

/** Export edition-filtered, variable-expanded Markdown using the core module alone. */
export async function resolveMarkdown(source, optionsJson, resolveOptionsJson) {
  const core = await load("core");
  return core.resolve_markdown(source, optionsJson, resolveOptionsJson);
}

/** Check a traceability fence against explicit Markdown and Gherkin sources. */
export async function checkTraceabilityJson(source, targetsJson, optionsJson) {
  const specifications = await load("specifications");
  return specifications.check_traceability_json(source, targetsJson, optionsJson);
}

/** Extract typed structured specifications from a Markdown document. */
export async function extractSpecsJson(source, optionsJson) {
  const specifications = await load("specifications");
  return specifications.extract_specs_json(source, optionsJson);
}

/** Build a cross-document specification dependency graph from an array of {path, source} files. */
export async function buildSpecGraphJson(files, optionsJson) {
  const specifications = await load("specifications");
  const filesJson = typeof files === "string" ? files : JSON.stringify(files);
  return specifications.build_spec_graph_json(filesJson, optionsJson);
}

/** Verify decision tables against FEEL static checks and linked test vectors. */
export async function verifyDecisionTablesJson(source, optionsJson) {
  const specifications = await load("specifications");
  return specifications.verify_decision_tables_json(source, optionsJson);
}

/** Compare two Markdown documents semantically and return the JSON diff report. */
export async function diffSpecsJson(before, after, optionsJson) {
  const specifications = await load("specifications");
  return specifications.diff_specs_json(before, after, optionsJson);
}

/** Export a legal document (e-Gov XML, Akoma Ntoso XML, or YAML/JSON) as `egov` or `akoma-ntoso` XML. */
export async function exportLawXml(source, format) {
  const specifications = await load("specifications");
  return specifications.export_law_xml(source, format);
}

/** Diff two legal documents and emit YAML compatible with the `amendment` fence. */
export async function diffLawsToAmendmentYaml(before, after) {
  const specifications = await load("specifications");
  return specifications.diff_laws_to_amendment_yaml(before, after);
}

/** Export AI-ready normalized Markdown, title, description, and token count as JSON. */
export async function exportAiMarkdownJson(source, optionsJson, aiOptionsJson) {
  const core = await load("core");
  return core.export_ai_markdown_json(source, optionsJson, aiOptionsJson);
}

/** Format a `llms.txt` index from JSON-encoded or array `LlmsEntry` items. */
export async function generateLlmsTxt(entries, llmsOptionsJson) {
  const core = await load("core");
  const entriesJson = typeof entries === "string" ? entries : JSON.stringify(entries);
  return core.generate_llms_txt(entriesJson, llmsOptionsJson);
}

/** Detect the most appropriate lint profile name from source content and optional file path. */
export async function detectLintProfile(source, filePath) {
  const core = await load("core");
  return core.detect_lint_profile(source, filePath);
}

/** Extract structured CriticMarkup changes from the selected document edition as JSON. */
export async function extractCriticMarkupJson(source, optionsJson) {
  const core = await load("core");
  return core.extract_critic_markup_json(source, optionsJson);
}

/** Return the block-level source map JSON for the selected document edition. */
export async function sourceMapJson(source, optionsJson) {
  const core = await load("core");
  return core.source_map_json(source, optionsJson);
}

/** Export a soraneMark document as a pure-Rust Typst (`.typ`) source string. */
export async function exportTypst(source, optionsJson, typstOptionsJson) {
  const core = await load("core");
  return core.export_typst(source, optionsJson, typstOptionsJson);
}

/** Build a W3C / Vivliostyle Web Publication Manifest (`publication.json`) as JSON. */
export async function generateWebpubManifestJson(config, entries, resources) {
  const core = await load("core");
  const configJson = typeof config === "string" ? config : JSON.stringify(config);
  const entriesJson = typeof entries === "string" ? entries : JSON.stringify(entries);
  const resourcesJson = typeof resources === "string" ? resources : JSON.stringify(resources);
  return core.generate_webpub_manifest_json(configJson, entriesJson, resourcesJson);
}

/** Export a soraneMark document as RFC 7991 xml2rfc v3 XML. */
export async function exportXml2rfcV3(source, optionsJson) {
  const core = await load("core");
  return core.export_xml2rfc_v3(source, optionsJson);
}

/** Return the Markdown catalog table of all registered built-in fence languages. */
export async function fenceCatalogMarkdown() {
  const core = await load("core");
  return core.fence_catalog_markdown();
}

/** Return the Markdown catalog table of all documented lint rules. */
export async function lintRulesMarkdown() {
  const core = await load("core");
  return core.lint_rules_markdown();
}

/** Return the Draft 2020-12 JSON Schema for `config`, `options`, `lint`, or `spec-suite`. */
export async function jsonSchemaJson(target) {
  const core = await load("core");
  return core.json_schema_json(target);
}

/** Split a Markdown slide deck body into lightweight `SlideSpan` byte ranges as JSON. */
export async function splitSlidesJson(body, headingDivider) {
  const core = await load("core");
  const headingDividerJson = headingDivider === undefined
    ? undefined
    : typeof headingDivider === "string"
      ? headingDivider
      : JSON.stringify(headingDivider);
  return core.split_slides_json(body, headingDividerJson);
}

/** Parse a Marp-compatible Markdown deck into structured `SlideDeckIr` JSON. */
export async function parseSlideDeckJson(source, optionsJson) {
  const core = await load("core");
  return core.parse_slide_deck_json(source, optionsJson);
}

/** Return structured capability metadata for a fence info string, or `undefined` if unknown. */
export async function fenceCapabilitiesJson(info) {
  const core = await load("core");
  return core.fence_capabilities_json(info);
}

/** Compute a deterministic cache key for a fence and optional theme tokens JSON. */
export async function fenceCacheKey(source, info, themeTokensJson) {
  const core = await load("core");
  return core.fence_cache_key(source, info, themeTokensJson);
}

/** Same JSON as the synchronous Rust renderer, with renderer loads on demand. */
export async function renderJson(source, optionsJson, extensions) {
  const core = await load("core");
  const results = await renderFences(core, source, optionsJson, undefined, extensions);
  return results === undefined ? core.render_json(source, optionsJson)
    : core.render_with_fences_json(source, results, optionsJson);
}

async function renderFences(core, source, optionsJson, diagramTokens, extensions) {
  const hasCustom = typeof extensions?.customFence === "function";
  const requests = JSON.parse(
    hasCustom
      ? core.all_fence_requests_json(source, optionsJson)
      : core.fence_requests_json(source, optionsJson),
  );
  if (!requests.length) return undefined;

  const cache = extensions?.cache;
  const entries = (await Promise.all(requests.map(async (request) => {
    const resultKey = request.key ?? String(request.offset);
    const language = request.language ?? request.info.split(/\s+/, 1)[0] ?? "";
    const key = cache ? core.fence_cache_key(request.source, request.info, diagramTokens ?? undefined) : undefined;
    if (key !== undefined) {
      const cached = cache.get(key);
      if (typeof cached === "string") {
        return [resultKey, cached];
      }
    }
    if (hasCustom) {
      try {
        const customHtml = await extensions.customFence({
          offset: request.offset,
          language,
          info: request.info,
          source: request.source,
          module: request.module ?? null,
          themeTokens: diagramTokens,
        });
        if (typeof customHtml === "string") {
          if (key !== undefined) cache.set(key, customHtml);
          return [resultKey, customHtml];
        }
      } catch (error) {
        return [resultKey, { error: error?.message ?? String(error) }];
      }
    }
    if (!request.module) {
      return null;
    }
    try {
      const module = await load(request.module);
      const html = diagramTokens && typeof module.themed_fence_html === "function"
        ? module.themed_fence_html(request.source, request.info, diagramTokens)
        : module.fence_html(request.source, request.info);
      if (typeof html === "string" && key !== undefined) {
        cache.set(key, html);
      }
      return [resultKey, html ?? null];
    } catch (error) {
      return [resultKey, { error: error?.message ?? String(error) }];
    }
  }))).filter((entry) => entry !== null);

  return entries.length ? JSON.stringify(Object.fromEntries(entries)) : undefined;
}

function createTheme(core, themeYaml, themeTokens) {
  if (themeTokens && themeTokens.format !== "css" && themeTokens.format !== "dtcg") {
    throw new Error(`Unknown theme token format ${themeTokens.format}`);
  }
  return new core.CompiledTheme(
    themeYaml,
    themeTokens?.format === "css" ? themeTokens.source : undefined,
    themeTokens?.format === "dtcg" ? themeTokens.source : undefined,
  );
}

/** Render a document with a host-supplied theme and its scoped stylesheet. */
export async function renderThemedJson(source, themeYaml, themeTokens, optionsJson, extensions) {
  const core = await load("core");
  const theme = createTheme(core, themeYaml, themeTokens);
  try {
    const results = await renderFences(core, source, optionsJson, theme.fence_tokens_json(), extensions);
    return theme.render_with_fences_json(source, results ?? "{}", optionsJson);
  } finally {
    theme.free();
  }
}

/** Render a standalone fence with the same diagnostics as the synchronous API. */
export async function fenceHtml(source, info, themeYaml, themeTokens, extensions) {
  const core = await load("core");
  const name = core.fence_module(info);
  const cache = extensions?.cache;
  const hasCustom = typeof extensions?.customFence === "function";

  let tokensJson;
  let theme = null;
  if (themeYaml != null || themeTokens != null) {
    theme = createTheme(core, themeYaml ?? "", themeTokens);
    tokensJson = theme.fence_tokens_json();
  }

  try {
    const key = cache ? core.fence_cache_key(source, info, tokensJson ?? undefined) : undefined;
    if (key !== undefined) {
      const cached = cache.get(key);
      if (typeof cached === "string") {
        return cached;
      }
    }
    if (hasCustom) {
      const language = info.trim().split(/\s+/, 1)[0] ?? "";
      const customHtml = await extensions.customFence({
        offset: 0,
        language,
        info,
        source,
        module: name ?? null,
        themeTokens: tokensJson,
      });
      if (typeof customHtml === "string") {
        if (key !== undefined) cache.set(key, customHtml);
        return customHtml;
      }
    }

    const module = name ? await load(name) : core;
    let html;
    if (!theme) {
      html = module.fence_html(source, info);
    } else if (!name) {
      html = theme.fence_html(source, info);
    } else if (typeof module.themed_fence_html === "function" && tokensJson) {
      html = module.themed_fence_html(source, info, tokensJson);
    } else {
      html = module.fence_html(source, info);
    }
    if (typeof html === "string" && key !== undefined) {
      cache.set(key, html);
    }
    return html;
  } finally {
    theme?.free();
  }
}

/** Return the embedded YAML source for a built-in theme preset ("light" or "dark"). */
export async function builtinThemeYaml(name) {
  const core = await load("core");
  return core.builtin_theme_yaml(name);
}

/** Render a structured preview without loading any fence modules. */
export async function previewJson(source, format) {
  const core = await load("core");
  return core.preview_json(source, format);
}

/** Render a standalone HTML5 document with lazy-loaded fence modules and optional theme. */
export async function renderStandaloneHtml(
  source,
  optionsJson,
  standaloneOptionsJson,
  themeYaml,
  themeTokens,
  extensions,
) {
  const core = await load("core");
  const documentJson = (themeYaml != null || themeTokens != null)
    ? await renderThemedJson(source, themeYaml ?? "", themeTokens, optionsJson, extensions)
    : await renderJson(source, optionsJson, extensions);
  const parsed = JSON.parse(documentJson);
  return core.wrap_standalone_html(documentJson, parsed.stylesheet?.css, standaloneOptionsJson);
}

function toJsonOpt(value) {
  if (value === undefined || value === null) return undefined;
  return typeof value === "string" ? value : JSON.stringify(value);
}

/** Render Markdown to a parsed document object (ergonomic wrapper around `renderJson`). */
export async function render(source, options, extensions) {
  return JSON.parse(await renderJson(source, toJsonOpt(options), extensions));
}

/** Render Markdown with a theme to a parsed themed document object. */
export async function renderThemed(source, themeYaml, themeTokens, options, extensions) {
  return JSON.parse(
    await renderThemedJson(source, themeYaml, themeTokens, toJsonOpt(options), extensions),
  );
}

/** Select the active Markdown edition body and source map as a parsed object. */
export async function selectBody(source, options) {
  return JSON.parse(await selectBodyJson(source, toJsonOpt(options)));
}

/** Analyze Markdown structure without rendering fences, returning a parsed object. */
export async function analyze(source, options) {
  return JSON.parse(await analyzeJson(source, toJsonOpt(options)));
}

/** Lint Markdown and return a parsed `LintReport` object. */
export async function lint(source, options, lintOptions) {
  return JSON.parse(await lintJson(source, toJsonOpt(options), toJsonOpt(lintOptions)));
}

/** Split the selected edition into audience-isolated RAG chunks as a parsed object. */
export async function chunks(source, options, chunkOptions) {
  return JSON.parse(await chunksJson(source, toJsonOpt(options), toJsonOpt(chunkOptions)));
}

/** Export normalized AI-ready Markdown and metadata as a parsed object. */
export async function exportAiMarkdown(source, options, aiOptions) {
  return JSON.parse(await exportAiMarkdownJson(source, toJsonOpt(options), toJsonOpt(aiOptions)));
}

/** Extract typed semantic specification IR as a parsed object. */
export async function extractSpecs(source, options) {
  return JSON.parse(await extractSpecsJson(source, toJsonOpt(options)));
}

/** Build a cross-document specification dependency graph as a parsed object. */
export async function buildSpecGraph(files, options) {
  return JSON.parse(await buildSpecGraphJson(files, toJsonOpt(options)));
}

/** Verify embedded FEEL decision tables and return a parsed verification report. */
export async function verifyDecisionTables(source, options) {
  return JSON.parse(await verifyDecisionTablesJson(source, toJsonOpt(options)));
}

/** Semantically diff two Markdown specification revisions as a parsed report. */
export async function diffSpecs(before, after, options) {
  return JSON.parse(await diffSpecsJson(before, after, toJsonOpt(options)));
}

/** Parse a Marp-compatible Markdown slide deck into a parsed IR object. */
export async function parseSlideDeck(source, options) {
  return JSON.parse(await parseSlideDeckJson(source, toJsonOpt(options)));
}

/** Return the Draft 2020-12 JSON Schema object for the requested target. */
export async function jsonSchema(target) {
  return JSON.parse(await jsonSchemaJson(target));
}

/** Render a structured data preview (json, yaml, toml, csv, tsv, xml) as a parsed object. */
export async function preview(source, format) {
  return JSON.parse(await previewJson(source, format));
}

