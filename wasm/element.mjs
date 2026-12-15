// SPDX-License-Identifier: MIT OR Apache-2.0

import { renderJson, renderThemedJson } from "./loader.mjs";

const BaseElement = globalThis.HTMLElement ?? class {};
const CSS_URL = new URL("./sorane-mark.css", import.meta.url).href;

export class SoraneMarkElement extends BaseElement {
  static get observedAttributes() {
    return [
      "value",
      "audience",
      "manual-profile",
      "heading-ids",
      "critic-markup",
      "theme-yaml",
    ];
  }

  #markdown = null;
  #options = null;
  #themeYaml = null;
  #themeTokens = null;
  #extensions = null;
  #document = null;
  #seq = 0;
  #container = null;
  #themeSheet = null;
  #fallbackStyle = null;

  constructor() {
    super();
    if (typeof this.attachShadow === "function") {
      const shadow = this.attachShadow({ mode: "open" });
      const link = document.createElement("link");
      link.rel = "stylesheet";
      link.href = CSS_URL;
      this.#container = document.createElement("article");
      this.#container.className = "sorane-document";
      shadow.append(link, this.#container);
    }
  }

  get markdown() {
    return this.#markdown;
  }

  set markdown(value) {
    this.#markdown = value == null ? null : String(value);
    void this.render();
  }

  get options() {
    return this.#options;
  }

  set options(value) {
    this.#options = value ?? null;
    void this.render();
  }

  get themeYaml() {
    return this.#themeYaml;
  }

  set themeYaml(value) {
    this.#themeYaml = value ?? null;
    void this.render();
  }

  get themeTokens() {
    return this.#themeTokens;
  }

  set themeTokens(value) {
    this.#themeTokens = value ?? null;
    void this.render();
  }

  get extensions() {
    return this.#extensions;
  }

  set extensions(value) {
    this.#extensions = value ?? null;
    void this.render();
  }

  get document() {
    return this.#document;
  }

  connectedCallback() {
    void this.render();
  }

  attributeChangedCallback() {
    if (this.isConnected) {
      void this.render();
    }
  }

  #sourceMarkdown() {
    if (this.#markdown !== null) {
      return this.#markdown;
    }
    const attrValue = typeof this.getAttribute === "function" ? this.getAttribute("value") : null;
    if (attrValue !== null) {
      return attrValue;
    }
    if (typeof this.querySelector === "function") {
      const script = this.querySelector('script[type="text/markdown"]');
      if (script) {
        return script.textContent ?? "";
      }
    }
    return this.textContent ?? "";
  }

  #effectiveOptionsJson() {
    const merged = this.#options ? { ...this.#options } : {};
    if (typeof this.getAttribute === "function") {
      for (const [attr, key] of [
        ["audience", "audience"],
        ["manual-profile", "manual_profile"],
        ["heading-ids", "heading_ids"],
        ["critic-markup", "critic_markup"],
      ]) {
        const val = this.getAttribute(attr);
        if (val !== null && !(key in merged)) {
          merged[key] = val;
        }
      }
    }
    return Object.keys(merged).length ? JSON.stringify(merged) : undefined;
  }

  #effectiveThemeYaml() {
    if (this.#themeYaml !== null) {
      return this.#themeYaml;
    }
    return typeof this.getAttribute === "function" ? this.getAttribute("theme-yaml") : null;
  }

  #applyThemeCss(css) {
    const shadow = this.shadowRoot;
    if (!shadow) return;
    if (typeof CSSStyleSheet !== "undefined" && "adoptedStyleSheets" in shadow) {
      if (!css) {
        shadow.adoptedStyleSheets = [];
        return;
      }
      if (!this.#themeSheet) {
        this.#themeSheet = new CSSStyleSheet();
      }
      this.#themeSheet.replaceSync(css);
      shadow.adoptedStyleSheets = [this.#themeSheet];
      return;
    }
    if (!css) {
      this.#fallbackStyle?.remove();
      this.#fallbackStyle = null;
      return;
    }
    if (!this.#fallbackStyle) {
      this.#fallbackStyle = document.createElement("style");
      shadow.insertBefore(this.#fallbackStyle, this.#container);
    }
    this.#fallbackStyle.textContent = css;
  }

  async render() {
    if (!this.isConnected && !this.#container) {
      return null;
    }
    const seq = ++this.#seq;
    const source = this.#sourceMarkdown();
    const optionsJson = this.#effectiveOptionsJson();
    const themeYaml = this.#effectiveThemeYaml();

    try {
      const json = (themeYaml !== null || this.#themeTokens !== null)
        ? await renderThemedJson(
            source,
            themeYaml ?? "",
            this.#themeTokens ?? undefined,
            optionsJson,
            this.#extensions ?? undefined,
          )
        : await renderJson(source, optionsJson, this.#extensions ?? undefined);

      if (seq !== this.#seq) {
        return null;
      }

      const doc = JSON.parse(json);
      this.#document = doc;
      if (this.#container) {
        this.#applyThemeCss(doc.stylesheet?.css ?? null);
        this.#container.innerHTML = doc.html ?? "";
      }
      if (typeof CustomEvent !== "undefined" && typeof this.dispatchEvent === "function") {
        this.dispatchEvent(
          new CustomEvent("sorane-render", { detail: doc, bubbles: true, composed: true }),
        );
      }
      return doc;
    } catch (error) {
      if (seq !== this.#seq) {
        return null;
      }
      if (typeof CustomEvent !== "undefined" && typeof this.dispatchEvent === "function") {
        this.dispatchEvent(
          new CustomEvent("sorane-error", { detail: error, bubbles: true, composed: true }),
        );
      }
      throw error;
    }
  }
}

export function defineSoraneMarkElement(tagName = "sorane-mark") {
  if (typeof customElements !== "undefined" && !customElements.get(tagName)) {
    customElements.define(tagName, SoraneMarkElement);
  }
  return SoraneMarkElement;
}

if (typeof customElements !== "undefined") {
  defineSoraneMarkElement();
}
