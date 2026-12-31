// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = resolve(import.meta.dirname, "..");

const elementSource = readFileSync(resolve(root, "wasm/element.mjs"), "utf8");
assert.ok(
  !elementSource.includes("BUILTIN_THEMES"),
  "wasm/element.mjs must not duplicate theme YAML presets",
);
assert.ok(
  elementSource.includes("builtinThemeYaml"),
  "wasm/element.mjs resolves built-in themes via builtinThemeYaml",
);

const loaderSource = readFileSync(resolve(root, "wasm/loader.mjs"), "utf8");
const loaderTypes = readFileSync(resolve(root, "wasm/loader.d.mts"), "utf8");
const wasmRsSource = readFileSync(resolve(root, "src/wasm.rs"), "utf8");

for (const [jsName, rustName] of [
  ["selectBodyJson", "select_body_json"],
  ["analyzeJson", "analyze_json"],
  ["lintJson", "lint_json"],
  ["chunksJson", "chunks_json"],
  ["resolveMarkdown", "resolve_markdown"],
  ["checkTraceabilityJson", "check_traceability_json"],
  ["extractSpecsJson", "extract_specs_json"],
  ["buildSpecGraphJson", "build_spec_graph_json"],
  ["verifyDecisionTablesJson", "verify_decision_tables_json"],
  ["diffSpecsJson", "diff_specs_json"],
  ["exportLawXml", "export_law_xml"],
  ["diffLawsToAmendmentYaml", "diff_laws_to_amendment_yaml"],
  ["exportAiMarkdownJson", "export_ai_markdown_json"],
  ["generateLlmsTxt", "generate_llms_txt"],
  ["detectLintProfile", "detect_lint_profile"],
  ["extractCriticMarkupJson", "extract_critic_markup_json"],
  ["sourceMapJson", "source_map_json"],
  ["exportTypst", "export_typst"],
  ["exportXml2rfcV3", "export_xml2rfc_v3"],
  ["fenceCatalogMarkdown", "fence_catalog_markdown"],
  ["lintRulesMarkdown", "lint_rules_markdown"],
  ["generateWebpubManifestJson", "generate_webpub_manifest_json"],
  ["jsonSchemaJson", "json_schema_json"],
  ["splitSlidesJson", "split_slides_json"],
  ["parseSlideDeckJson", "parse_slide_deck_json"],
  ["fenceCapabilitiesJson", "fence_capabilities_json"],
  ["builtinThemeYaml", "builtin_theme_yaml"],
  ["previewJson", "preview_json"],
]) {
  assert.ok(
    loaderSource.includes(`export async function ${jsName}(`),
    `wasm/loader.mjs exports ${jsName}`,
  );
  assert.ok(
    loaderTypes.includes(`export function ${jsName}(`),
    `wasm/loader.d.mts declares ${jsName}`,
  );
  assert.ok(
    wasmRsSource.includes(`pub fn ${rustName}(`),
    `src/wasm.rs exports ${rustName}`,
  );
}

for (const highLevelName of [
  "render",
  "renderThemed",
  "selectBody",
  "analyze",
  "lint",
  "chunks",
  "exportAiMarkdown",
  "extractSpecs",
  "buildSpecGraph",
  "verifyDecisionTables",
  "diffSpecs",
  "parseSlideDeck",
  "jsonSchema",
  "preview",
]) {
  assert.ok(
    loaderSource.includes(`export async function ${highLevelName}(`),
    `wasm/loader.mjs exports high-level ${highLevelName}`,
  );
  assert.ok(
    loaderTypes.includes(`export function ${highLevelName}(`),
    `wasm/loader.d.mts declares high-level ${highLevelName}`,
  );
}

const themeRsSource = readFileSync(resolve(root, "src/theme.rs"), "utf8");
assert.ok(
  themeRsSource.includes('include_str!("../assets/themes/light.yaml")')
    && themeRsSource.includes('include_str!("../assets/themes/dark.yaml")')
    && themeRsSource.includes("pub fn builtin_yaml("),
  "src/theme.rs embeds built-in YAML presets via Theme::builtin_yaml",
);

assert.ok(
  wasmRsSource.includes("pub fn builtin_theme_yaml(")
    && wasmRsSource.includes("Theme::builtin_yaml("),
  "src/wasm.rs exports builtin_theme_yaml from Theme::builtin_yaml",
);

const lightYaml = readFileSync(resolve(root, "assets/themes/light.yaml"), "utf8");
const darkYaml = readFileSync(resolve(root, "assets/themes/dark.yaml"), "utf8");
assert.ok(lightYaml.includes("name: light"), "light.yaml declares name: light");
assert.ok(darkYaml.includes("name: dark"), "dark.yaml declares name: dark");

const buildScript = readFileSync(resolve(root, "wasm/build.sh"), "utf8");
assert.ok(buildScript.includes("./themes/*"), "wasm/build.sh exports ./themes/*");
assert.ok(buildScript.includes("./lite"), "wasm/build.sh exports ./lite");
assert.ok(buildScript.includes("build_module lite wasm-lite"), "wasm/build.sh builds wasm-lite");
assert.ok(buildScript.includes("README.md"), "wasm/build.sh bundles README.md");

const liteSource = readFileSync(resolve(root, "wasm/lite.mjs"), "utf8");
const liteTypes = readFileSync(resolve(root, "wasm/lite.d.mts"), "utf8");
for (const fnName of ["renderHtml", "renderJson", "render", "builtinThemeYaml"]) {
  assert.ok(
    liteSource.includes(`export async function ${fnName}(`),
    `wasm/lite.mjs exports ${fnName}`,
  );
  assert.ok(
    liteTypes.includes(`export function ${fnName}(`),
    `wasm/lite.d.mts declares ${fnName}`,
  );
}

const elementTypes = readFileSync(resolve(root, "wasm/element.d.mts"), "utf8");
assert.ok(elementTypes.includes("targets:"), "element.d.mts declares targets");
assert.ok(
  elementTypes.includes("preserveSpeakerNotes:"),
  "element.d.mts declares preserveSpeakerNotes",
);
assert.ok(
  elementTypes.includes("allowSafeHtml:"),
  "element.d.mts declares allowSafeHtml",
);
assert.ok(
  elementTypes.includes("sectionize:"),
  "element.d.mts declares sectionize",
);
assert.ok(
  elementTypes.includes("footnotes:"),
  "element.d.mts declares footnotes",
);

const { SoraneMarkElement } = await import(
  pathToFileURL(resolve(root, "wasm/element.mjs")).href
);
assert.ok(SoraneMarkElement.observedAttributes.includes("theme"));
assert.ok(SoraneMarkElement.observedAttributes.includes("highlight"));
assert.ok(SoraneMarkElement.observedAttributes.includes("allow-safe-html"));
assert.ok(SoraneMarkElement.observedAttributes.includes("sectionize"));
assert.ok(SoraneMarkElement.observedAttributes.includes("footnotes"));
assert.ok(SoraneMarkElement.observedAttributes.includes("targets"));
assert.ok(SoraneMarkElement.observedAttributes.includes("preserve-speaker-notes"));

let activeListeners = 0;
let prefersDark = false;
let currentListener = null;
const originalMatchMedia = globalThis.matchMedia;
globalThis.matchMedia = (query) => {
  assert.equal(query, "(prefers-color-scheme: dark)");
  return {
    get matches() {
      return prefersDark;
    },
    addEventListener(event, fn) {
      assert.equal(event, "change");
      activeListeners++;
      currentListener = fn;
    },
    removeEventListener(event, fn) {
      assert.equal(event, "change");
      assert.equal(fn, currentListener);
      activeListeners--;
      currentListener = null;
    },
  };
};

try {
  let renderCalls = 0;
  class TestElement extends SoraneMarkElement {
    #connected = true;
    #attrs = new Map();

    get isConnected() {
      return this.#connected;
    }

    set connectedState(value) {
      this.#connected = value;
    }

    setAttr(name, val) {
      const old = this.#attrs.get(name) ?? null;
      this.#attrs.set(name, val);
      this.attributeChangedCallback(name, old, val);
    }

    getAttribute(name) {
      return this.#attrs.get(name) ?? null;
    }

    hasAttribute(name) {
      return this.#attrs.has(name);
    }

    async render() {
      renderCalls++;
      return null;
    }
  }

  const el = new TestElement();
  el.setAttr("theme", "auto");
  el.connectedCallback();
  assert.equal(activeListeners, 1, "theme=auto registers matchMedia listener on connect");
  assert.ok(renderCalls >= 1);

  const beforeChange = renderCalls;
  prefersDark = true;
  currentListener({ matches: true });
  assert.equal(renderCalls, beforeChange + 1, "matchMedia change re-renders auto element");

  const beforeTargetsAttr = renderCalls;
  el.setAttr("targets", "doc, slides");
  el.setAttr("preserve-speaker-notes", "");
  assert.equal(
    renderCalls,
    beforeTargetsAttr + 2,
    "targets and preserve-speaker-notes attribute changes trigger re-render",
  );

  el.targets = ["Slides", "summary"];
  el.preserveSpeakerNotes = false;
  assert.deepEqual(el.targets, ["Slides", "summary"]);
  assert.equal(el.preserveSpeakerNotes, false);
  assert.equal(
    renderCalls,
    beforeTargetsAttr + 4,
    "targets and preserveSpeakerNotes property setters trigger re-render",
  );

  const beforeV11Attrs = renderCalls;
  el.setAttr("allow-safe-html", "");
  el.setAttr("sectionize", "");
  el.setAttr("footnotes", "inline-paged");
  assert.equal(
    renderCalls,
    beforeV11Attrs + 3,
    "allow-safe-html, sectionize, and footnotes attribute changes trigger re-render",
  );

  el.allowSafeHtml = true;
  el.sectionize = true;
  el.footnotes = "endnotes";
  assert.equal(el.allowSafeHtml, true);
  assert.equal(el.sectionize, true);
  assert.equal(el.footnotes, "endnotes");
  assert.equal(
    renderCalls,
    beforeV11Attrs + 6,
    "allowSafeHtml, sectionize, and footnotes property setters trigger re-render",
  );

  el.theme = "light";
  assert.equal(activeListeners, 0, "switching from auto to light unregisters matchMedia listener");

  el.theme = "auto";
  assert.equal(activeListeners, 1, "switching back to auto registers matchMedia listener");

  el.connectedState = false;
  el.disconnectedCallback();
  assert.equal(activeListeners, 0, "disconnectedCallback unregisters matchMedia listener cleanly");
} finally {
  if (originalMatchMedia === undefined) {
    delete globalThis.matchMedia;
  } else {
    globalThis.matchMedia = originalMatchMedia;
  }
}

