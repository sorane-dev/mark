// SPDX-License-Identifier: MIT OR Apache-2.0

import type { RenderExtensions } from "./loader.mjs";

export class SoraneMarkElement extends HTMLElement {
  static readonly observedAttributes: readonly string[];
  markdown: string | null;
  options: Record<string, unknown> | null;
  theme: "auto" | "light" | "dark" | null;
  themeYaml: string | null;
  themeTokens: { format: "css" | "dtcg"; source: string } | null;
  highlight: boolean | null;
  targets: string | string[] | null;
  preserveSpeakerNotes: boolean | null;
  extensions: RenderExtensions | null;
  readonly document: unknown | null;
  render(): Promise<unknown | null>;
}

export function defineSoraneMarkElement(tagName?: string): typeof SoraneMarkElement;
