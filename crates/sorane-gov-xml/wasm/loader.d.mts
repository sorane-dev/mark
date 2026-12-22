// SPDX-License-Identifier: MIT OR Apache-2.0

export type GovXmlVariant = "full" | "compact";

export type GovXmlInput = Uint8Array | ArrayBuffer | ArrayBufferView | string;

export interface InitGovXmlOptions {
  variant?: GovXmlVariant;
  moduleUrl?: string | URL;
  wasmUrl?: string | URL;
  wasmBytes?: Uint8Array | ArrayBuffer | WebAssembly.Module;
}

export function initGovXml(options?: InitGovXmlOptions): Promise<unknown>;

export function inspectXmlJson(
  input: GovXmlInput,
  options?: InitGovXmlOptions,
): Promise<string>;

export function inspectXmlMarkdown(
  input: GovXmlInput,
  options?: InitGovXmlOptions,
): Promise<string>;

export function inspectXmlHtml(
  input: GovXmlInput,
  options?: InitGovXmlOptions,
): Promise<string>;

export function inspectXmlSvg(
  input: GovXmlInput,
  options?: InitGovXmlOptions,
): Promise<string>;

export type GovXmlViewsInput =
  | string
  | Record<string, unknown>
  | Array<Record<string, unknown>>;

export function inspectXmlWithViewsJson(
  input: GovXmlInput,
  views: GovXmlViewsInput,
  options?: InitGovXmlOptions,
): Promise<string>;

export function inspectXmlWithViewsMarkdown(
  input: GovXmlInput,
  views: GovXmlViewsInput,
  options?: InitGovXmlOptions,
): Promise<string>;

export function inspectXmlWithViewsHtml(
  input: GovXmlInput,
  views: GovXmlViewsInput,
  options?: InitGovXmlOptions,
): Promise<string>;

export function renderXmlWithXslJson(
  xmlInput: GovXmlInput,
  xslInput: GovXmlInput,
  options?: InitGovXmlOptions,
): Promise<string>;

export function renderPackageJson(
  zipBytes: GovXmlInput,
  options?: InitGovXmlOptions,
): Promise<string>;
