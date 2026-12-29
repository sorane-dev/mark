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
export function verifyDecisionTablesJson(source: string, optionsJson?: string): Promise<string>;
export function diffSpecsJson(
  before: string,
  after: string,
  optionsJson?: string,
): Promise<string>;
export function exportLawXml(source: string, format: "egov" | "akoma-ntoso" | string): Promise<string>;
export function diffLawsToAmendmentYaml(before: string, after: string): Promise<string>;
export function exportAiMarkdownJson(
  source: string,
  optionsJson?: string,
  aiOptionsJson?: string,
): Promise<string>;
export function generateLlmsTxt(
  entries: string | Array<Record<string, unknown>>,
  llmsOptionsJson?: string,
): Promise<string>;
export function detectLintProfile(source: string, filePath?: string): Promise<string | undefined>;
export function extractCriticMarkupJson(source: string, optionsJson?: string): Promise<string>;
export function sourceMapJson(source: string, optionsJson?: string): Promise<string>;
export function exportTypst(
  source: string,
  optionsJson?: string,
  typstOptionsJson?: string,
): Promise<string>;
export function generateWebpubManifestJson(
  config: string | Record<string, unknown>,
  entries: string | Array<Record<string, unknown>>,
  resources: string | Array<string>,
): Promise<string>;
export function exportXml2rfcV3(source: string, optionsJson?: string): Promise<string>;
export function fenceCatalogMarkdown(): Promise<string>;
export function lintRulesMarkdown(): Promise<string>;
export function jsonSchemaJson(target: "config" | "options" | "lint" | "spec-suite" | string): Promise<string>;
export function splitSlidesJson(
  body: string,
  headingDivider?: string | Array<number>,
): Promise<string>;
export function parseSlideDeckJson(source: string, optionsJson?: string): Promise<string>;
export function fenceCapabilitiesJson(info: string): Promise<string | undefined>;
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
