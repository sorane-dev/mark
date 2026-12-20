// SPDX-License-Identifier: MIT OR Apache-2.0

export type FontRole =
  | "regular"
  | "bold"
  | "italic"
  | "bold-italic"
  | "mono"
  | "cjk"
  | "cjk-fallback";

export type PdfStandard = "default" | "pdf-a2b" | "pdf-ua1" | "pdf-a2b-ua1";

export type TypesetVariant = "full" | "compact";

export interface RoleFontInput {
  role: FontRole | string;
  bytes: Uint8Array | ArrayBuffer;
  faceIndex?: number;
}

export interface NamedFontInput {
  family: string;
  bytes: Uint8Array | ArrayBuffer;
  weight?: number;
  italic?: boolean;
  faceIndex?: number;
}

export type FontInput = RoleFontInput | NamedFontInput;

export interface NamedFontOptions {
  weight?: number;
  italic?: boolean;
  faceIndex?: number;
}

export interface InitOptions {
  variant?: TypesetVariant;
  moduleUrl?: string | URL;
  wasmUrl?: string | URL;
  wasmBytes?: Uint8Array | ArrayBuffer | WebAssembly.Module;
}

export interface RenderPdfOptions extends InitOptions {
  extraCss?: string;
  title?: string;
  lang?: string;
  tagged?: boolean;
  standard?: PdfStandard | string;
  enableLinks?: boolean;
}

export interface RenderFragmentOptions extends InitOptions {
  extraCss?: string;
}

export interface FontBundleHandle {
  readonly raw: unknown;
  addFont(role: FontRole | string, bytes: Uint8Array | ArrayBuffer, faceIndex?: number): number;
  addNamedFont(family: string, bytes: Uint8Array | ArrayBuffer, options?: NamedFontOptions): number;
  len(): number;
  isEmpty(): boolean;
  free(): void;
}

export type FontsArg = FontBundleHandle | FontInput[];

export interface WebPubLink {
  url: string;
  name?: string;
  rel?: string | string[];
}

export interface WebPubManifest {
  name?: string;
  inLanguage?: string;
  readingProgression?: "ltr" | "rtl";
  readingOrder: WebPubLink[];
  resources?: WebPubLink[];
}

export function initTypeset(options?: InitOptions): Promise<unknown>;

export function createFontBundle(
  fonts?: FontInput[],
  initOptions?: InitOptions,
): Promise<FontBundleHandle>;

export function renderHtmlToPdf(
  html: string,
  fonts: FontsArg,
  options?: RenderPdfOptions,
): Promise<Uint8Array>;

export function renderHtmlToFragmentJson(
  html: string,
  fonts: FontsArg,
  options?: RenderFragmentOptions,
): Promise<string>;

export function renderWebPubToPdf(
  manifest: string | WebPubManifest,
  resources: string | Record<string, string>,
  fonts: FontsArg,
  options?: RenderPdfOptions,
): Promise<Uint8Array>;
