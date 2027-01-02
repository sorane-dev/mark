// SPDX-License-Identifier: MIT OR Apache-2.0

export type ByteInput = Uint8Array | ArrayBuffer | ArrayBufferView | string;

export interface WasmIntegrityConfig {
  integrityMap?: Record<string, string>;
  manifestUrl?: string | URL;
  allowUnverified?: boolean;
}

export function computeBytesSha384Sri(input: ByteInput): Promise<string>;
export function verifyBytesSha384(
  input: ByteInput,
  expectedSri: string,
  label?: string,
): Promise<string>;
export function configureWasmIntegrity(options?: WasmIntegrityConfig): void;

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

export type Audience = "external" | "internal";
export type ManualProfile = "student" | "instructor";
export type HeadingIds = "sites" | "docs";
export type CriticMarkup = "accept" | "reject" | "review" | "preserve";
export type LintProfile = "gov-accessible" | "agent-skill" | "madr" | "standards";
export type InputDialect =
  | "canonical"
  | "auto"
  | "legacy-v1"
  | "vfm"
  | "zenn"
  | "myst"
  | "obsidian"
  | "aozora"
  | "gfm-alerts";

export interface RenderOptions {
  heading_ids?: HeadingIds;
  audience?: Audience | null;
  manual_profile?: ManualProfile | null;
  critic_markup?: CriticMarkup;
  bibliographies?: Record<string, string>;
  csl_styles?: Record<string, string>;
  highlight_code?: boolean;
  targets?: string[];
  preserve_speaker_notes?: boolean;
  vars?: Record<string, unknown>;
  includes?: Record<string, string>;
  emit_source_lines?: boolean;
  footnotes?: "end" | "inline-paged" | string;
  sectionize?: boolean;
  allow_safe_html?: boolean;
  hard_line_breaks?: boolean;
  dialect?: InputDialect;
  [key: string]: unknown;
}

export interface LintOptions {
  profile?: LintProfile | null;
  rules?: Record<string, "error" | "warn" | "info" | "off">;
  include_render_diagnostics?: boolean;
  check_fences?: boolean;
  custom_secret_patterns?: string[];
}

export interface ChunkOptions {
  max_chars?: number | null;
  max_heading_level?: number;
  include_code_in_text?: boolean;
  overlap_chars?: number;
  attach_referenced_footnotes?: boolean;
  repeat_table_headers?: boolean;
  expand_structured_fences?: boolean;
  doc_id?: string | null;
}

export interface AiMarkdownOptions {
  include_front_matter?: boolean;
  expand_structured_fences?: boolean;
  strip_layout_containers?: boolean;
  normalize_blank_lines?: boolean;
}

export interface Heading {
  level: number;
  text: string;
  id: string;
}

export interface Diagnostic {
  kind: string;
  message: string;
  line?: number;
  column?: number;
  [key: string]: unknown;
}

export interface RenderedDocument {
  html: string;
  metadata: Record<string, unknown> | null;
  headings: Heading[];
  fences: Array<Record<string, unknown>>;
  diagnostics: Diagnostic[];
  [key: string]: unknown;
}

export interface ThemedDocument extends RenderedDocument {
  stylesheet: { class_name: string; css: string };
}

export interface LintIssue {
  rule: string;
  severity: "error" | "warning" | "info" | string;
  message: string;
  line?: number;
  column?: number;
  [key: string]: unknown;
}

export interface LintReport {
  issues: LintIssue[];
  summary: { errors: number; warnings: number; infos: number };
}

export interface DocumentChunk {
  id: string;
  index: number;
  heading_path: string[];
  heading_id: string | null;
  level: number;
  markdown: string;
  text: string;
  char_count: number;
  [key: string]: unknown;
}

export interface ChunkedDocument {
  metadata: Record<string, unknown> | null;
  audience: Audience;
  manual_profile: ManualProfile;
  chunks: DocumentChunk[];
}

export interface AiMarkdownDocument {
  title?: string | null;
  description?: string | null;
  markdown: string;
  estimated_tokens?: number;
  [key: string]: unknown;
}

export interface DecisionVerificationReport {
  schema_version: string;
  tables: Array<Record<string, unknown>>;
  total_tables: number;
  total_tests: number;
  tests_passed: number;
  tests_failed: number;
  error_count: number;
  warning_count: number;
  ok: boolean;
}

export interface SpecDiffReport {
  schema_version: string;
  has_breaking_changes: boolean;
  changes: Array<Record<string, unknown>>;
  [key: string]: unknown;
}

export function render(
  source: string,
  options?: RenderOptions | string,
  extensions?: RenderExtensions,
): Promise<RenderedDocument>;
export function renderThemed(
  source: string,
  themeYaml: string,
  themeTokens?: { format: "css" | "dtcg"; source: string },
  options?: RenderOptions | string,
  extensions?: RenderExtensions,
): Promise<ThemedDocument>;
export function selectBody(
  source: string,
  options?: RenderOptions | string,
): Promise<Record<string, unknown>>;
export function analyze(
  source: string,
  options?: RenderOptions | string,
): Promise<Record<string, unknown>>;
export function lint(
  source: string,
  options?: RenderOptions | string,
  lintOptions?: LintOptions | string,
): Promise<LintReport>;
export function chunks(
  source: string,
  options?: RenderOptions | string,
  chunkOptions?: ChunkOptions | string,
): Promise<ChunkedDocument>;
export function exportAiMarkdown(
  source: string,
  options?: RenderOptions | string,
  aiOptions?: AiMarkdownOptions | string,
): Promise<AiMarkdownDocument>;
export function extractSpecs(
  source: string,
  options?: RenderOptions | string,
): Promise<Record<string, unknown>>;
export function buildSpecGraph(
  files: string | Array<{ path: string; source: string }>,
  options?: RenderOptions | string,
): Promise<Record<string, unknown>>;
export function verifyDecisionTables(
  source: string,
  options?: RenderOptions | string,
): Promise<DecisionVerificationReport>;
export function diffSpecs(
  before: string,
  after: string,
  options?: RenderOptions | string,
): Promise<SpecDiffReport>;
export function parseSlideDeck(
  source: string,
  options?: RenderOptions | string,
): Promise<Record<string, unknown>>;
export function jsonSchema(
  target: "config" | "options" | "lint" | "spec-suite" | string,
): Promise<Record<string, unknown>>;
export function preview(source: string, format: string): Promise<RenderedDocument>;

