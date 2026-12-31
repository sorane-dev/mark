// SPDX-License-Identifier: MIT OR Apache-2.0

import type { RenderOptions, RenderedDocument } from "./loader.d.mts";

export type { RenderOptions, RenderedDocument };

/** Render Markdown to a sanitized HTML fragment string using the minimal `lite` Wasm bundle. */
export function renderHtml(
  source: string,
  options?: RenderOptions | string,
): Promise<string>;

/** Render Markdown to the standard `Document` JSON string using the minimal `lite` Wasm bundle. */
export function renderJson(
  source: string,
  options?: RenderOptions | string,
): Promise<string>;

/** Render Markdown to a parsed `RenderedDocument` object using the minimal `lite` Wasm bundle. */
export function render(
  source: string,
  options?: RenderOptions | string,
): Promise<RenderedDocument>;

/** Return the embedded YAML source for a built-in theme preset (`"light"` or `"dark"`). */
export function builtinThemeYaml(name: "light" | "dark" | string): Promise<string | undefined>;
