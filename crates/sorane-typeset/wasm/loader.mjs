// SPDX-License-Identifier: MIT OR Apache-2.0

const loaded = new Map();

function resolveVariant(variant) {
  const name = variant ?? "full";
  if (name !== "full" && name !== "compact") {
    throw new Error(`Unknown @sorane/typeset variant: ${name} (expected "full" or "compact")`);
  }
  return name;
}

/**
 * Initialize and cache the `@sorane/typeset` WebAssembly module.
 * Works seamlessly in both browsers (`fetch`) and Node.js (`file://`).
 */
export async function initTypeset(options = {}) {
  const variant = resolveVariant(options.variant);
  const customKey =
    options.moduleUrl || options.wasmUrl || options.wasmBytes
      ? `${variant}:${String(options.moduleUrl ?? "")}:${String(options.wasmUrl ?? "")}:${options.wasmBytes ? "bytes" : ""}`
      : variant;

  const existing = loaded.get(customKey);
  if (existing && !options.wasmBytes) return existing;

  const ready = (async () => {
    const moduleTarget = options.moduleUrl ?? new URL(`./${variant}/sorane_typeset.js`, import.meta.url);
    const mod = await import(typeof moduleTarget === "string" ? moduleTarget : moduleTarget.href);

    if (options.wasmBytes) {
      await mod.default({ module_or_path: options.wasmBytes });
    } else {
      const wasmTarget = options.wasmUrl ?? new URL(`./${variant}/sorane_typeset_bg.wasm`, import.meta.url);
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

function isFontBundleHandle(value) {
  return value !== null && typeof value === "object" && !Array.isArray(value) && "raw" in value;
}

function toPdfOptionsJson(options) {
  if (!options) return undefined;
  const payload = {};
  if (options.title !== undefined) payload.title = options.title;
  if (options.lang !== undefined) payload.lang = options.lang;
  if (options.tagged !== undefined) payload.tagged = options.tagged;
  if (options.standard !== undefined) payload.standard = options.standard;
  if (options.enableLinks !== undefined) payload.enable_links = options.enableLinks;
  return Object.keys(payload).length > 0 ? JSON.stringify(payload) : undefined;
}

function addFontEntry(bundle, entry) {
  const view = entry.bytes instanceof Uint8Array ? entry.bytes : new Uint8Array(entry.bytes);
  const faceIndex = entry.faceIndex ?? 0;
  if ("family" in entry && entry.family !== undefined) {
    return bundle.addNamedFont(entry.family, entry.weight ?? 400, Boolean(entry.italic), view, faceIndex);
  }
  return bundle.addFont(entry.role, view, faceIndex);
}

function wrapFontBundle(raw) {
  const handle = {
    raw,
    addFont(role, bytes, faceIndex = 0) {
      const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
      return raw.addFont(role, view, faceIndex);
    },
    addNamedFont(family, bytes, options = {}) {
      const view = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
      return raw.addNamedFont(
        family,
        options.weight ?? 400,
        Boolean(options.italic),
        view,
        options.faceIndex ?? 0,
      );
    },
    len() {
      return raw.len();
    },
    isEmpty() {
      return raw.isEmpty();
    },
    free() {
      raw.free();
    },
  };
  if (typeof Symbol.dispose === "symbol") {
    handle[Symbol.dispose] = () => raw.free();
  }
  return handle;
}

/**
 * Create a reusable explicit font bundle backed by WASM memory.
 * Remember to call `bundle.free()` when finished (or pass an array directly to render functions).
 */
export async function createFontBundle(fonts = [], initOptions = {}) {
  const mod = await initTypeset(initOptions);
  const raw = new mod.WasmFontBundle();
  const handle = wrapFontBundle(raw);
  try {
    for (const entry of fonts) {
      addFontEntry(raw, entry);
    }
    return handle;
  } catch (err) {
    handle.free();
    throw err;
  }
}

async function withFontBundle(mod, fonts, fn) {
  if (isFontBundleHandle(fonts)) {
    return fn(fonts.raw);
  }
  if (!Array.isArray(fonts)) {
    throw new TypeError("fonts must be a FontBundle handle or an array of { role | family, bytes, ... }");
  }
  const bundle = new mod.WasmFontBundle();
  try {
    for (const entry of fonts) {
      addFontEntry(bundle, entry);
    }
    return fn(bundle);
  } finally {
    bundle.free();
  }
}

/**
 * Lay out and serialize HTML5 + CSS Paged Media directly into deterministic PDF bytes.
 */
export async function renderHtmlToPdf(html, fonts, options = {}) {
  const mod = await initTypeset(options);
  const optionsJson = toPdfOptionsJson(options);
  return withFontBundle(mod, fonts, (bundle) =>
    mod.renderHtmlToPdf(html, options.extraCss ?? undefined, bundle, optionsJson),
  );
}

/**
 * Lay out HTML5 + CSS Paged Media and return the paginated FragmentTree as JSON text.
 */
export async function renderHtmlToFragmentJson(html, fonts, options = {}) {
  const mod = await initTypeset(options);
  return withFontBundle(mod, fonts, (bundle) =>
    mod.renderHtmlToFragmentJson(html, options.extraCss ?? undefined, bundle),
  );
}

/**
 * Concatenate an in-memory W3C / Vivliostyle Web Publication (`publication.json` + resource map)
 * into a single deterministic PDF.
 */
export async function renderWebPubToPdf(manifest, resources, fonts, options = {}) {
  const mod = await initTypeset(options);
  const manifestJson = typeof manifest === "string" ? manifest : JSON.stringify(manifest);
  const resourcesJson = typeof resources === "string" ? resources : JSON.stringify(resources);
  const optionsJson = toPdfOptionsJson(options);
  return withFontBundle(mod, fonts, (bundle) =>
    mod.renderWebPubToPdf(manifestJson, resourcesJson, bundle, optionsJson),
  );
}
