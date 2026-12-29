// SPDX-License-Identifier: MIT OR Apache-2.0

import { builtinThemeYaml, renderJson, renderThemedJson } from "./loader.mjs";

const BaseElement = globalThis.HTMLElement ?? class {};
const CSS_URL = new URL("./sorane-mark.css", import.meta.url).href;

const builtinThemeCache = new Map();

async function resolveBuiltinTheme(name) {
  let pending = builtinThemeCache.get(name);
  if (!pending) {
    pending = builtinThemeYaml(name).then((yaml) => {
      if (typeof yaml !== "string") {
        throw new Error(`missing built-in theme preset "${name}"`);
      }
      return yaml;
    });
    builtinThemeCache.set(name, pending);
  }
  try {
    return await pending;
  } catch (error) {
    builtinThemeCache.delete(name);
    throw error;
  }
}

export class SoraneMarkElement extends BaseElement {
  static get observedAttributes() {
    return [
      "value",
      "audience",
      "manual-profile",
      "heading-ids",
      "critic-markup",
      "targets",
      "preserve-speaker-notes",
      "theme",
      "theme-yaml",
      "highlight",
      "allow-safe-html",
      "sectionize",
      "footnotes",
    ];
  }

  #markdown = null;
  #options = null;
  #theme = null;
  #themeYaml = null;
  #themeTokens = null;
  #highlight = null;
  #allowSafeHtml = null;
  #sectionize = null;
  #footnotes = null;
  #targets = null;
  #preserveSpeakerNotes = null;
  #extensions = null;
  #document = null;
  #seq = 0;
  #container = null;
  #themeSheet = null;
  #fallbackStyle = null;
  #mediaQuery = null;
  #onMediaChange = null;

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
    this.render().catch(() => {});
  }

  get options() {
    return this.#options;
  }

  set options(value) {
    this.#options = value ?? null;
    this.render().catch(() => {});
  }

  get theme() {
    return this.#theme;
  }

  set theme(value) {
    this.#theme = value == null ? null : String(value);
    this.#syncMediaListener();
    this.render().catch(() => {});
  }

  get themeYaml() {
    return this.#themeYaml;
  }

  set themeYaml(value) {
    this.#themeYaml = value == null ? null : String(value);
    this.render().catch(() => {});
  }

  get themeTokens() {
    return this.#themeTokens;
  }

  set themeTokens(value) {
    this.#themeTokens = value ?? null;
    this.render().catch(() => {});
  }

  get highlight() {
    return this.#highlight;
  }

  set highlight(value) {
    this.#highlight = value == null ? null : Boolean(value);
    this.render().catch(() => {});
  }

  get allowSafeHtml() {
    return this.#allowSafeHtml;
  }

  set allowSafeHtml(value) {
    this.#allowSafeHtml = value == null ? null : Boolean(value);
    this.render().catch(() => {});
  }

  get sectionize() {
    return this.#sectionize;
  }

  set sectionize(value) {
    this.#sectionize = value == null ? null : Boolean(value);
    this.render().catch(() => {});
  }

  get footnotes() {
    return this.#footnotes;
  }

  set footnotes(value) {
    this.#footnotes = value == null ? null : String(value);
    this.render().catch(() => {});
  }

  get targets() {
    return this.#targets;
  }

  set targets(value) {
    if (value == null) {
      this.#targets = null;
    } else if (Array.isArray(value)) {
      this.#targets = value.map((v) => String(v));
    } else {
      this.#targets = String(value);
    }
    this.render().catch(() => {});
  }

  get preserveSpeakerNotes() {
    return this.#preserveSpeakerNotes;
  }

  set preserveSpeakerNotes(value) {
    this.#preserveSpeakerNotes = value == null ? null : Boolean(value);
    this.render().catch(() => {});
  }

  get extensions() {
    return this.#extensions;
  }

  set extensions(value) {
    this.#extensions = value ?? null;
    this.render().catch(() => {});
  }

  get document() {
    return this.#document;
  }

  connectedCallback() {
    this.#syncMediaListener();
    this.render().catch(() => {});
  }

  disconnectedCallback() {
    ++this.#seq;
    this.#syncMediaListener();
  }

  attributeChangedCallback() {
    this.#syncMediaListener();
    if (this.isConnected) {
      this.render().catch(() => {});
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
    if (!("footnotes" in merged)) {
      const rawFootnotes = this.#footnotes !== null
        ? this.#footnotes
        : (typeof this.getAttribute === "function" ? this.getAttribute("footnotes") : null);
      if (rawFootnotes !== null && String(rawFootnotes).trim() !== "") {
        merged.footnotes = String(rawFootnotes).trim();
      }
    }
    if (!("targets" in merged)) {
      const rawTargets = this.#targets !== null
        ? this.#targets
        : (typeof this.getAttribute === "function" ? this.getAttribute("targets") : null);
      if (rawTargets !== null) {
        const list = Array.isArray(rawTargets) ? rawTargets : String(rawTargets).split(",");
        const seen = new Set();
        const parsed = [];
        for (const entry of list) {
          const norm = String(entry).trim().toLowerCase();
          if (norm && !seen.has(norm)) {
            seen.add(norm);
            parsed.push(norm);
          }
        }
        if (parsed.length) {
          merged.targets = parsed;
        }
      }
    }
    if (!("preserve_speaker_notes" in merged)) {
      if (this.#preserveSpeakerNotes !== null) {
        merged.preserve_speaker_notes = this.#preserveSpeakerNotes;
      } else if (typeof this.hasAttribute === "function" && this.hasAttribute("preserve-speaker-notes")) {
        merged.preserve_speaker_notes = this.getAttribute("preserve-speaker-notes") !== "false";
      }
    }
    if (!("highlight_code" in merged)) {
      if (this.#highlight !== null) {
        merged.highlight_code = this.#highlight;
      } else if (typeof this.hasAttribute === "function" && this.hasAttribute("highlight")) {
        merged.highlight_code = this.getAttribute("highlight") !== "false";
      }
    }
    if (!("allow_safe_html" in merged)) {
      if (this.#allowSafeHtml !== null) {
        merged.allow_safe_html = this.#allowSafeHtml;
      } else if (typeof this.hasAttribute === "function" && this.hasAttribute("allow-safe-html")) {
        merged.allow_safe_html = this.getAttribute("allow-safe-html") !== "false";
      }
    }
    if (!("sectionize" in merged)) {
      if (this.#sectionize !== null) {
        merged.sectionize = this.#sectionize;
      } else if (typeof this.hasAttribute === "function" && this.hasAttribute("sectionize")) {
        merged.sectionize = this.getAttribute("sectionize") !== "false";
      }
    }
    return Object.keys(merged).length ? JSON.stringify(merged) : undefined;
  }

  #effectiveThemeMode() {
    const raw = this.#theme
      ?? (typeof this.getAttribute === "function" ? this.getAttribute("theme") : null);
    if (raw == null) return null;
    const normalized = String(raw).trim().toLowerCase();
    return (normalized === "light" || normalized === "dark" || normalized === "auto")
      ? normalized
      : null;
  }

  #prefersDark() {
    return Boolean(globalThis.matchMedia?.("(prefers-color-scheme: dark)").matches);
  }

  #syncMediaListener() {
    const wantListen = Boolean(this.isConnected) && this.#effectiveThemeMode() === "auto";
    if (wantListen && !this.#mediaQuery && typeof globalThis.matchMedia === "function") {
      const mq = globalThis.matchMedia("(prefers-color-scheme: dark)");
      const handler = () => {
        if (this.isConnected) {
          this.render().catch(() => {});
        }
      };
      if (typeof mq.addEventListener === "function") {
        mq.addEventListener("change", handler);
      } else if (typeof mq.addListener === "function") {
        mq.addListener(handler);
      }
      this.#mediaQuery = mq;
      this.#onMediaChange = handler;
    } else if (!wantListen && this.#mediaQuery && this.#onMediaChange) {
      if (typeof this.#mediaQuery.removeEventListener === "function") {
        this.#mediaQuery.removeEventListener("change", this.#onMediaChange);
      } else if (typeof this.#mediaQuery.removeListener === "function") {
        this.#mediaQuery.removeListener(this.#onMediaChange);
      }
      this.#mediaQuery = null;
      this.#onMediaChange = null;
    }
  }

  #effectiveTheme() {
    const explicitYaml = this.#themeYaml
      ?? (typeof this.getAttribute === "function" ? this.getAttribute("theme-yaml") : null);
    if (explicitYaml !== null) {
      return { yaml: explicitYaml, preset: null, dataTheme: null };
    }
    const mode = this.#effectiveThemeMode();
    if (mode === "light" || mode === "dark") {
      return { yaml: null, preset: mode, dataTheme: mode };
    }
    if (mode === "auto") {
      const preset = this.#prefersDark() ? "dark" : "light";
      return { yaml: null, preset, dataTheme: preset };
    }
    return { yaml: null, preset: null, dataTheme: null };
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
    await Promise.resolve();
    if (seq !== this.#seq || (!this.isConnected && !this.#container)) {
      return null;
    }
    const source = this.#sourceMarkdown();
    const optionsJson = this.#effectiveOptionsJson();
    const { yaml: explicitThemeYaml, preset, dataTheme } = this.#effectiveTheme();

    try {
      let themeYaml = explicitThemeYaml;
      if (themeYaml === null && preset !== null) {
        themeYaml = await resolveBuiltinTheme(preset);
        if (seq !== this.#seq) {
          return null;
        }
      }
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
        if (dataTheme) {
          this.#container.setAttribute("data-theme", dataTheme);
        } else {
          this.#container.removeAttribute("data-theme");
        }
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
