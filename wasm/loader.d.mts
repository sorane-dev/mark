// SPDX-License-Identifier: MIT OR Apache-2.0

export function selectBodyJson(source: string, optionsJson?: string): Promise<string>;
export function analyzeJson(source: string, optionsJson?: string): Promise<string>;
export function lintJson(
  source: string, optionsJson?: string, lintOptionsJson?: string,
): Promise<string>;
export function checkTraceabilityJson(
  source: string, targetsJson: string, optionsJson?: string,
): Promise<string>;
export function renderJson(source: string, optionsJson?: string): Promise<string>;
export function renderThemedJson(
  source: string,
  themeYaml: string,
  themeTokens?: { format: "css" | "dtcg"; source: string },
  optionsJson?: string,
): Promise<string>;
export function fenceHtml(
  source: string,
  info: string,
  themeYaml?: string,
  themeTokens?: { format: "css" | "dtcg"; source: string },
): Promise<string | undefined>;
export function previewJson(source: string, format: string): Promise<string>;
