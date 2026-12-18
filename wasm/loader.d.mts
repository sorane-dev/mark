// SPDX-License-Identifier: MIT OR Apache-2.0

export interface FenceCache {
  get(key: string): string | undefined;
  set(key: string, value: string): unknown;
}

export interface CustomFenceRequest {
  offset: number;
  language: string;
  info: string;
  source: string;
  module: string | null;
  themeTokens?: string;
}

export interface RenderExtensions {
  customFence?: (
    request: CustomFenceRequest,
  ) => string | null | undefined | Promise<string | null | undefined>;
  cache?: FenceCache;
}

export function selectBodyJson(source: string, optionsJson?: string): Promise<string>;
export function analyzeJson(source: string, optionsJson?: string): Promise<string>;
export function lintJson(
  source: string, optionsJson?: string, lintOptionsJson?: string,
): Promise<string>;
export function chunksJson(
  source: string, optionsJson?: string, chunkOptionsJson?: string,
): Promise<string>;
export function resolveMarkdown(
  source: string, optionsJson?: string, resolveOptionsJson?: string,
): Promise<string>;
export function checkTraceabilityJson(
  source: string, targetsJson: string, optionsJson?: string,
): Promise<string>;
export function extractSpecsJson(source: string, optionsJson?: string): Promise<string>;
export function buildSpecGraphJson(
  files: string | Array<{ path: string; source: string }>,
  optionsJson?: string,
): Promise<string>;
export function fenceCacheKey(
  source: string, info: string, themeTokensJson?: string,
): Promise<string>;
export function renderJson(
  source: string, optionsJson?: string, extensions?: RenderExtensions,
): Promise<string>;
export function renderThemedJson(
  source: string,
  themeYaml: string,
  themeTokens?: { format: "css" | "dtcg"; source: string },
  optionsJson?: string,
  extensions?: RenderExtensions,
): Promise<string>;
export function fenceHtml(
  source: string,
  info: string,
  themeYaml?: string,
  themeTokens?: { format: "css" | "dtcg"; source: string },
  extensions?: RenderExtensions,
): Promise<string | undefined>;
export function builtinThemeYaml(name: string): Promise<string | undefined>;
export function previewJson(source: string, format: string): Promise<string>;
export function renderStandaloneHtml(
  source: string,
  optionsJson?: string,
  standaloneOptionsJson?: string,
  themeYaml?: string,
  themeTokens?: { format: "css" | "dtcg"; source: string },
  extensions?: RenderExtensions,
): Promise<string>;
