// SPDX-License-Identifier: MIT OR Apache-2.0

const imports = new Map([
  ["core", () => import("./core/sorane_markup.js")],
  ["diagrams", () => import("./diagrams/sorane_markup.js")],
  ["maps", () => import("./maps/sorane_markup.js")],
  ["plantuml", () => import("./plantuml/sorane_markup.js")],
  ["specifications", () => import("./specifications/sorane_markup.js")],
  ["browser-mockups", () => import("./browser-mockups/sorane_markup.js")],
  ["calendars", () => import("./calendars/sorane_markup.js")],
  ["canvases", () => import("./canvases/sorane_markup.js")],
  ["rdf", () => import("./rdf/sorane_markup.js")],
  ["terminals", () => import("./terminals/sorane_markup.js")],
  ["references", () => import("./references/sorane_markup.js")],
  ["grammars", () => import("./grammars/sorane_markup.js")],
]);
const modules = new Map();

function load(name) {
  const existing = modules.get(name);
  if (existing) return existing;
  const importModule = imports.get(name);
  if (!importModule) throw new Error(`Unknown fence module ${name}`);
  const ready = (async () => {
    const module = await importModule();
    const wasm = new URL(`./${name}/sorane_markup_bg.wasm`, import.meta.url);
    if (wasm.protocol === "file:" && typeof process !== "undefined" && process.versions?.node) {
      const { readFile } = await import("node:fs/promises");
      await module.default({ module_or_path: await readFile(wasm) });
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

/** Same JSON as the synchronous Rust renderer, with renderer loads on demand. */
export async function renderJson(source, optionsJson) {
  const core = await load("core");
  const requests = JSON.parse(core.fence_requests_json(source, optionsJson));
  if (!requests.length) return core.render_json(source, optionsJson);

  const results = await Promise.all(requests.map(async (request) => {
    try {
      const module = await load(request.module);
      return [request.offset, module.fence_html(request.source, request.info) ?? null];
    } catch {
      return [request.offset, null];
    }
  }));
  return core.render_with_fences_json(source, JSON.stringify(Object.fromEntries(results)), optionsJson);
}

/** Render a standalone fence with the same diagnostics as the synchronous API. */
export async function fenceHtml(source, info) {
  const core = await load("core");
  const name = core.fence_module(info);
  const module = name ? await load(name) : core;
  return module.fence_html(source, info);
}

/** Render a structured preview without loading any fence modules. */
export async function previewJson(source, format) {
  const core = await load("core");
  return core.preview_json(source, format);
}
