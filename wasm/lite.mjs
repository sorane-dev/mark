// SPDX-License-Identifier: MIT OR Apache-2.0

let ready = null;

function loadLite() {
  if (ready) return ready;
  ready = (async () => {
    const module = await import("./lite/sorane_mark.js");
    const wasm = new URL("./lite/sorane_mark_bg.wasm", import.meta.url);
    if (wasm.protocol === "file:" && typeof process !== "undefined" && process.versions?.node) {
      const { readFile } = await import("node:fs/promises");
      await module.default({ module_or_path: await readFile(wasm) });
    } else {
      await module.default({ module_or_path: wasm });
    }
    return module;
  })();
  ready.catch(() => {
    ready = null;
  });
  return ready;
}

function toJsonOpt(value) {
  if (value === undefined || value === null) return undefined;
  return typeof value === "string" ? value : JSON.stringify(value);
}

/** Render Markdown to a sanitized HTML fragment string using the minimal `lite` Wasm bundle. */
export async function renderHtml(source, options) {
  const lite = await loadLite();
  return lite.render_html(source, toJsonOpt(options));
}

/** Render Markdown to the standard `Document` JSON string using the minimal `lite` Wasm bundle. */
export async function renderJson(source, options) {
  const lite = await loadLite();
  return lite.render_json(source, toJsonOpt(options));
}

/** Render Markdown to a parsed `RenderedDocument` object using the minimal `lite` Wasm bundle. */
export async function render(source, options) {
  return JSON.parse(await renderJson(source, options));
}

/** Return the embedded YAML source for a built-in theme preset (`"light"` or `"dark"`). */
export async function builtinThemeYaml(name) {
  const lite = await loadLite();
  return lite.builtin_theme_yaml(name);
}
