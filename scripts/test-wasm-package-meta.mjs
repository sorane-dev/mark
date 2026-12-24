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
assert.ok(
  loaderSource.includes("export async function builtinThemeYaml(")
    && loaderSource.includes("core.builtin_theme_yaml("),
  "wasm/loader.mjs exports builtinThemeYaml delegating to core.builtin_theme_yaml",
);

const loaderTypes = readFileSync(resolve(root, "wasm/loader.d.mts"), "utf8");
assert.ok(
  loaderTypes.includes("export function builtinThemeYaml("),
  "wasm/loader.d.mts declares builtinThemeYaml",
);

const themeRsSource = readFileSync(resolve(root, "src/theme.rs"), "utf8");
assert.ok(
  themeRsSource.includes('include_str!("../assets/themes/light.yaml")')
    && themeRsSource.includes('include_str!("../assets/themes/dark.yaml")')
    && themeRsSource.includes("pub fn builtin_yaml("),
  "src/theme.rs embeds built-in YAML presets via Theme::builtin_yaml",
);

const wasmRsSource = readFileSync(resolve(root, "src/wasm.rs"), "utf8");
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
assert.ok(buildScript.includes("README.md"), "wasm/build.sh bundles README.md");

const elementTypes = readFileSync(resolve(root, "wasm/element.d.mts"), "utf8");
assert.ok(elementTypes.includes("targets:"), "element.d.mts declares targets");
assert.ok(
  elementTypes.includes("preserveSpeakerNotes:"),
  "element.d.mts declares preserveSpeakerNotes",
);

const { SoraneMarkElement } = await import(
  pathToFileURL(resolve(root, "wasm/element.mjs")).href
);
assert.ok(SoraneMarkElement.observedAttributes.includes("theme"));
assert.ok(SoraneMarkElement.observedAttributes.includes("highlight"));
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

// @sorane/typeset WASM package contract
const typesetBuildScript = readFileSync(resolve(root, "crates/sorane-typeset/wasm/build.sh"), "utf8");
assert.ok(
  typesetBuildScript.includes('"name": "@sorane/typeset"'),
  "typeset wasm/build.sh declares @sorane/typeset",
);
assert.ok(
  typesetBuildScript.includes('"license": "MIT OR Apache-2.0"'),
  "typeset wasm/build.sh declares MIT OR Apache-2.0 license",
);
assert.ok(
  typesetBuildScript.includes("./full/*") && typesetBuildScript.includes("./compact/*"),
  "typeset wasm/build.sh exports ./full/* and ./compact/*",
);
for (const file of ["README.md", "LICENSE-APACHE", "LICENSE-MIT"]) {
  assert.ok(
    typesetBuildScript.includes(file),
    `typeset wasm/build.sh bundles ${file}`,
  );
}

const typesetLoaderSource = readFileSync(resolve(root, "crates/sorane-typeset/wasm/loader.mjs"), "utf8");
const typesetLoaderTypes = readFileSync(resolve(root, "crates/sorane-typeset/wasm/loader.d.mts"), "utf8");
for (const fn of [
  "initTypeset",
  "createFontBundle",
  "renderHtmlToPdf",
  "renderHtmlToFragmentJson",
  "renderWebPubToPdf",
]) {
  assert.ok(
    typesetLoaderSource.includes(`export async function ${fn}(`),
    `typeset wasm/loader.mjs exports ${fn}`,
  );
  assert.ok(
    typesetLoaderTypes.includes(`export function ${fn}(`),
    `typeset wasm/loader.d.mts declares ${fn}`,
  );
}
for (const method of ["addFont(", "addNamedFont("]) {
  assert.ok(
    typesetLoaderSource.includes(method),
    `typeset wasm/loader.mjs exposes ${method}`,
  );
  assert.ok(
    typesetLoaderTypes.includes(method),
    `typeset wasm/loader.d.mts declares ${method}`,
  );
}

// @sorane/xml WASM package contract
const xmlBuildScript = readFileSync(resolve(root, "crates/sorane-xml/wasm/build.sh"), "utf8");
assert.ok(
  xmlBuildScript.includes('"name": "@sorane/xml"'),
  "xml wasm/build.sh declares @sorane/xml",
);
assert.ok(
  xmlBuildScript.includes('"license": "MIT OR Apache-2.0"'),
  "xml wasm/build.sh declares MIT OR Apache-2.0 license",
);
assert.ok(
  xmlBuildScript.includes("./full/*") && xmlBuildScript.includes("./compact/*"),
  "xml wasm/build.sh exports ./full/* and ./compact/*",
);
for (const file of ["README.md", "LICENSE-APACHE", "LICENSE-MIT"]) {
  assert.ok(
    xmlBuildScript.includes(file),
    `xml wasm/build.sh bundles ${file}`,
  );
}

const xmlLoaderSource = readFileSync(resolve(root, "crates/sorane-xml/wasm/loader.mjs"), "utf8");
const xmlLoaderTypes = readFileSync(resolve(root, "crates/sorane-xml/wasm/loader.d.mts"), "utf8");
for (const fn of [
  "initXml",
  "auditXmlSecurityJson",
  "inspectXmlJson",
  "verifyXmlSignaturesJson",
  "inspectXmlMarkdown",
  "inspectXmlHtml",
  "inspectXmlPrintableHtml",
  "inspectXmlSvg",
  "inspectXmlWithViewsJson",
  "inspectXmlWithViewsMarkdown",
  "inspectXmlWithViewsHtml",
  "inspectXmlWithViewsPrintableHtml",
  "listFormatsJson",
  "validateViewJson",
  "matchViewsJson",
  "renderXmlWithXslJson",
  "renderXmlWithXslWithViewsJson",
  "renderPackageJson",
  "renderPackageWithViewsJson",
]) {
  assert.ok(
    xmlLoaderSource.includes(`export async function ${fn}(`),
    `xml wasm/loader.mjs exports ${fn}`,
  );
  assert.ok(
    xmlLoaderTypes.includes(`export function ${fn}(`),
    `xml wasm/loader.d.mts declares ${fn}`,
  );
}

// @sorane/gov-xml WASM package contract
const govXmlBuildScript = readFileSync(resolve(root, "crates/sorane-gov-xml/wasm/build.sh"), "utf8");
assert.ok(
  govXmlBuildScript.includes('"name": "@sorane/gov-xml"'),
  "gov-xml wasm/build.sh declares @sorane/gov-xml",
);
assert.ok(
  govXmlBuildScript.includes('"license": "MIT OR Apache-2.0"'),
  "gov-xml wasm/build.sh declares MIT OR Apache-2.0 license",
);
assert.ok(
  govXmlBuildScript.includes("./full/*") && govXmlBuildScript.includes("./compact/*"),
  "gov-xml wasm/build.sh exports ./full/* and ./compact/*",
);
assert.ok(govXmlBuildScript.includes('"./viewer.html": "./viewer.html"'));
for (const file of ["viewer.html", "README.md", "LICENSE-APACHE", "LICENSE-MIT"]) {
  assert.ok(
    govXmlBuildScript.includes(file),
    `gov-xml wasm/build.sh bundles ${file}`,
  );
}

const govXmlLoaderSource = readFileSync(resolve(root, "crates/sorane-gov-xml/wasm/loader.mjs"), "utf8");
const govXmlLoaderTypes = readFileSync(resolve(root, "crates/sorane-gov-xml/wasm/loader.d.mts"), "utf8");
for (const fn of [
  "initGovXml",
  "auditXmlSecurityJson",
  "inspectXmlJson",
  "verifyXmlSignaturesJson",
  "inspectXmlMarkdown",
  "inspectXmlHtml",
  "inspectXmlPrintableHtml",
  "inspectXmlSvg",
  "inspectXmlWithViewsJson",
  "inspectXmlWithViewsMarkdown",
  "inspectXmlWithViewsHtml",
  "inspectXmlWithViewsPrintableHtml",
  "listFormatsJson",
  "validateViewJson",
  "matchViewsJson",
  "renderXmlWithXslJson",
  "renderXmlWithXslWithViewsJson",
  "renderPackageJson",
  "renderPackageWithViewsJson",
]) {
  assert.ok(
    govXmlLoaderSource.includes(`export async function ${fn}(`),
    `gov-xml wasm/loader.mjs exports ${fn}`,
  );
  assert.ok(
    govXmlLoaderTypes.includes(`export function ${fn}(`),
    `gov-xml wasm/loader.d.mts declares ${fn}`,
  );
}

