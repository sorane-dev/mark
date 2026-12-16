// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = resolve(import.meta.dirname, "..");

function normalizeYaml(text) {
  return text
    .split("\n")
    .filter((line) => !line.trimStart().startsWith("#"))
    .map((line) => line.trimEnd())
    .join("\n")
    .trim();
}

const elementSource = readFileSync(resolve(root, "wasm/element.mjs"), "utf8");
const lightMatch = elementSource.match(/light:\s*`([\s\S]*?)`,\s*\n\s*dark:\s*`([\s\S]*?)`,/);
assert.ok(lightMatch, "BUILTIN_THEMES light and dark presets found in wasm/element.mjs");
assert.equal(
  normalizeYaml(lightMatch[1]),
  normalizeYaml(readFileSync(resolve(root, "assets/themes/light.yaml"), "utf8")),
  "BUILTIN_THEMES.light matches assets/themes/light.yaml",
);
assert.equal(
  normalizeYaml(lightMatch[2]),
  normalizeYaml(readFileSync(resolve(root, "assets/themes/dark.yaml"), "utf8")),
  "BUILTIN_THEMES.dark matches assets/themes/dark.yaml",
);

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
