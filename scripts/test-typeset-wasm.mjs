// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { brotliCompressSync, gzipSync } from "node:zlib";

const [buildDir, ...rest] = process.argv.slice(2);
const flags = new Set();
let nativeBinary = null;
for (const arg of rest) {
  if (arg === "--browser" || arg === "--compact") {
    flags.add(arg);
  } else if (!arg.startsWith("-") && nativeBinary === null) {
    nativeBinary = arg;
  } else {
    throw new Error(
      "Usage: node scripts/test-typeset-wasm.mjs TYPESET_WASM_DIR [NATIVE_BINARY] [--browser] [--compact]",
    );
  }
}
assert.ok(
  buildDir,
  "Usage: node scripts/test-typeset-wasm.mjs TYPESET_WASM_DIR [NATIVE_BINARY] [--browser] [--compact]",
);

const compact = flags.has("--compact");
const runBrowser = flags.has("--browser");
const variant = compact ? "compact" : "full";
const loaderPath = resolve(buildDir, "loader.mjs");
const jsPath = resolve(buildDir, variant, "sorane_typeset.js");
const wasmPath = resolve(buildDir, variant, "sorane_typeset_bg.wasm");
const wasmBytes = readFileSync(wasmPath);

const fmtKb = (n) => `${(n / 1024).toFixed(1)} KiB`;
console.log(
  `[${variant}] sorane_typeset_bg.wasm: raw=${fmtKb(wasmBytes.length)} (${wasmBytes.length} B), ` +
    `gzip=${fmtKb(gzipSync(wasmBytes).length)}, brotli=${fmtKb(brotliCompressSync(wasmBytes).length)}`,
);

const {
  createFontBundle,
  renderHtmlToPdf,
  renderHtmlToFragmentJson,
  renderWebPubToPdf,
} = await import(pathToFileURL(loaderPath).href);

const FONT_SPECS = [
  { role: "regular", flag: "--font-regular", path: "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf" },
  { role: "bold", flag: "--font-bold", path: "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf" },
  { role: "italic", flag: "--font-italic", path: "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Oblique.ttf" },
  { role: "bold-italic", flag: "--font-bold-italic", path: "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-BoldOblique.ttf" },
  { role: "mono", flag: "--font-mono", path: "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf" },
  { role: "cjk-fallback", flag: "--font-cjk", path: "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf" },
];
const fontEntries = FONT_SPECS.map((spec) => ({
  ...spec,
  bytes: new Uint8Array(readFileSync(spec.path)),
}));

const svgSection = compact
  ? ""
  : `<h2>Vector SVG</h2><svg xmlns="http://www.w3.org/2000/svg" width="160" height="40" viewBox="0 0 160 40"><rect x="2" y="2" width="156" height="36" rx="6" fill="#e8f0fe" stroke="#3b6ea5" stroke-width="2"/><text x="80" y="25" font-size="12" text-anchor="middle" fill="#1a3d6d">WASM SVG OK</text></svg>`;

const sampleHtml = `<!DOCTYPE html>
<html lang="ja">
<head>
<meta charset="utf-8">
<style>
  @page { size: A5; margin: 14mm; }
  body { font-size: 9.5pt; }
  .j { text-align: justify; }
  table { border-collapse: collapse; width: 100%; }
  .accent { background-color: #ffe8cc; text-align: right; }
</style>
</head>
<body>
  <h1>WASM Typeset E2E 検証</h1>
  <p class="j">Pure Rust <em>italic</em>, <strong><em>bolditalic</em></strong>, <mark>mark</mark>, <u>underline</u>, <del>deleted</del>, <code>code()</code>, H<sub>2</sub>O, E=mc<sup>2</sup> across deterministic WebAssembly and native builds.</p>
  <p class="j">純粋なRust組版エンジンをWebAssemblyとネイティブバイナリで実行し、1バイトの差異もない完全一致のPDF出力を検証します。</p>
  <table>
    <thead><tr><th>No.</th><th>Description</th><th>備考</th></tr></thead>
    <tbody><tr><td>1</td><td>Content-driven column width allocation verified in WASM.</td><td class="accent">OK</td></tr></tbody>
  </table>
  ${svgSection}
</body>
</html>`;

const webpubManifest = {
  name: "WASM WebPub E2E",
  inLanguage: "ja",
  readingOrder: [
    { url: "ch1.html", name: "第1章" },
    { url: "ch2.html", name: "第2章" },
  ],
  resources: [{ url: "style.css", rel: "stylesheet" }],
};
const webpubResources = {
  "style.css": "@page { size: A5; margin: 14mm; } body { font-size: 10pt; }",
  "ch1.html": "<!DOCTYPE html><html lang=\"ja\"><head><meta charset=\"utf-8\"></head><body><h1>第1章</h1><p>WebPub Chapter 1 in WASM.</p></body></html>",
  "ch2.html": "<!DOCTYPE html><html lang=\"ja\"><head><meta charset=\"utf-8\"></head><body><h1>第2章</h1><p>WebPub Chapter 2 継続ページ。</p></body></html>",
};

function assertValidPdf(bytes, label) {
  assert.ok(bytes instanceof Uint8Array && bytes.length > 256, `${label}: PDF too small`);
  const head = Buffer.from(bytes.subarray(0, 5)).toString("ascii");
  const tail = Buffer.from(bytes.subarray(bytes.length - 64)).toString("ascii");
  assert.equal(head, "%PDF-", `${label}: missing %PDF- header`);
  assert.ok(tail.includes("%%EOF"), `${label}: missing %%EOF trailer`);
}

function nativeFontArgs() {
  return FONT_SPECS.flatMap((spec) => [spec.flag, spec.path]);
}

const pdfOpts = { variant, title: "WASM E2E Sample", lang: "ja" };
const wpOpts = { variant, lang: "ja" };

const bundle = await createFontBundle(
  fontEntries.map(({ role, bytes }) => ({ role, bytes })),
  { variant },
);
let nodeHtmlPdf;
let nodeWebPubPdf;
try {
  assert.equal(bundle.len(), FONT_SPECS.length);
  assert.equal(bundle.isEmpty(), false);

  nodeHtmlPdf = await renderHtmlToPdf(sampleHtml, bundle, pdfOpts);
  const nodeHtmlPdf2 = await renderHtmlToPdf(sampleHtml, bundle, pdfOpts);
  assertValidPdf(nodeHtmlPdf, `${variant} node HTML PDF`);
  assert.equal(
    Buffer.compare(Buffer.from(nodeHtmlPdf), Buffer.from(nodeHtmlPdf2)),
    0,
    `${variant} node HTML PDF must be byte-identical across runs`,
  );

  const irJson = await renderHtmlToFragmentJson(sampleHtml, bundle, { variant });
  const ir = JSON.parse(irJson);
  assert.ok(Array.isArray(ir.pages) && ir.pages.length >= 1, `${variant} FragmentTree has pages`);
  assert.equal(ir.convergence?.converged, true, `${variant} pagination converged`);

  nodeWebPubPdf = await renderWebPubToPdf(webpubManifest, webpubResources, bundle, wpOpts);
  const nodeWebPubPdf2 = await renderWebPubToPdf(webpubManifest, webpubResources, bundle, wpOpts);
  assertValidPdf(nodeWebPubPdf, `${variant} node WebPub PDF`);
  assert.equal(
    Buffer.compare(Buffer.from(nodeWebPubPdf), Buffer.from(nodeWebPubPdf2)),
    0,
    `${variant} node WebPub PDF must be byte-identical across runs`,
  );

  // Error handling assertions
  await assert.rejects(() => renderHtmlToPdf("<p>hi</p>", [], { variant }), /font bundle is empty/i);
  await assert.rejects(
    () => renderHtmlToPdf("<p>hi</p>", [{ role: "invalid-role", bytes: fontEntries[0].bytes }], { variant }),
    /unknown font role/i,
  );
  await assert.rejects(
    () => renderHtmlToPdf("<p>hi</p>", bundle, { variant, standard: "pdf-x99" }),
    /unknown PDF standard/i,
  );
  if (compact) {
    await assert.rejects(
      () =>
        renderHtmlToPdf(
          '<!doctype html><svg xmlns="http://www.w3.org/2000/svg" width="20" height="20"></svg>',
          bundle,
          { variant },
        ),
      /svg/i,
    );
  }
} finally {
  bundle.free();
}

// Byte-for-byte parity check against native CLI binary (when provided)
if (nativeBinary) {
  const work = await mkdtemp(join(tmpdir(), "sorane-typeset-e2e-"));
  try {
    const htmlPath = join(work, "sample.html");
    const nativeHtmlOut = join(work, "sample.pdf");
    await writeFile(htmlPath, sampleHtml, "utf8");
    const htmlRes = spawnSync(
      nativeBinary,
      [
        "--from",
        "html",
        ...nativeFontArgs(),
        "--title",
        "WASM E2E Sample",
        "--lang",
        "ja",
        "-o",
        nativeHtmlOut,
        htmlPath,
      ],
      { encoding: "utf8" },
    );
    assert.equal(htmlRes.status, 0, `native HTML CLI failed: ${htmlRes.stderr}`);
    const nativeHtmlPdf = readFileSync(nativeHtmlOut);
    assert.equal(
      Buffer.compare(Buffer.from(nodeHtmlPdf), nativeHtmlPdf),
      0,
      `${variant} WASM HTML PDF must be 100% byte-identical to native CLI PDF`,
    );

    const wpDir = join(work, "webpub");
    const { mkdir } = await import("node:fs/promises");
    await mkdir(wpDir, { recursive: true });
    await writeFile(join(wpDir, "publication.json"), JSON.stringify(webpubManifest), "utf8");
    for (const [name, content] of Object.entries(webpubResources)) {
      await writeFile(join(wpDir, name), content, "utf8");
    }
    const nativeWpOut = join(work, "webpub.pdf");
    const wpRes = spawnSync(
      nativeBinary,
      ["--webpub", ...nativeFontArgs(), "--lang", "ja", "-o", nativeWpOut, wpDir],
      { encoding: "utf8" },
    );
    assert.equal(wpRes.status, 0, `native WebPub CLI failed: ${wpRes.stderr}`);
    const nativeWpPdf = readFileSync(nativeWpOut);
    assert.equal(
      Buffer.compare(Buffer.from(nodeWebPubPdf), nativeWpPdf),
      0,
      `${variant} WASM WebPub PDF must be 100% byte-identical to native CLI PDF`,
    );
    console.log(`[${variant}] Node WASM matches native CLI byte-for-byte (HTML & WebPub).`);
  } finally {
    await rm(work, { recursive: true, force: true });
  }
} else {
  console.log(`[${variant}] Node WASM E2E passed (HTML, FragmentTree JSON, WebPub, error cases).`);
}

if (runBrowser) {
  const { chromium } = await import("@playwright/test");
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext();
    const page = await context.newPage();
    page.on("pageerror", (err) => {
      throw err;
    });
    const fontMap = new Map(fontEntries.map((f, i) => [`/fonts/${i}.ttf`, f.bytes]));
    await page.route("**/*", (route) => {
      const url = new URL(route.request().url());
      if (url.origin !== "https://typeset.test") return route.abort();
      if (url.pathname === "/") {
        return route.fulfill({
          contentType: "text/html",
          headers: {
            "content-security-policy":
              "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; connect-src 'self'",
          },
          body: "<!doctype html><meta charset=utf-8><title>typeset-wasm</title>",
        });
      }
      if (url.pathname === "/loader.mjs") {
        return route.fulfill({ contentType: "text/javascript", path: loaderPath });
      }
      if (url.pathname === `/${variant}/sorane_typeset.js`) {
        return route.fulfill({ contentType: "text/javascript", path: jsPath });
      }
      if (url.pathname === `/${variant}/sorane_typeset_bg.wasm`) {
        return route.fulfill({ contentType: "application/wasm", body: wasmBytes });
      }
      if (fontMap.has(url.pathname)) {
        return route.fulfill({
          contentType: "application/octet-stream",
          body: Buffer.from(fontMap.get(url.pathname)),
        });
      }
      return route.abort();
    });

    await page.goto("https://typeset.test/");
    const result = await page.evaluate(
      async ({ variantName, roles, html, manifest, resources }) => {
        const api = await import("/loader.mjs");
        const loadedFonts = await Promise.all(
          roles.map(async (role, i) => {
            const resp = await fetch(`/fonts/${i}.ttf`);
            return { role, bytes: new Uint8Array(await resp.arrayBuffer()) };
          }),
        );
        const bundleHandle = await api.createFontBundle(loadedFonts, { variant: variantName });
        try {
          const htmlPdf = await api.renderHtmlToPdf(html, bundleHandle, {
            variant: variantName,
            title: "WASM E2E Sample",
            lang: "ja",
          });
          const irJson = await api.renderHtmlToFragmentJson(html, bundleHandle, {
            variant: variantName,
          });
          const wpPdf = await api.renderWebPubToPdf(manifest, resources, bundleHandle, {
            variant: variantName,
            lang: "ja",
          });
          return {
            htmlPdf: Array.from(htmlPdf),
            wpPdf: Array.from(wpPdf),
            pages: JSON.parse(irJson).pages.length,
          };
        } finally {
          bundleHandle.free();
        }
      },
      {
        variantName: variant,
        roles: fontEntries.map((f) => f.role),
        html: sampleHtml,
        manifest: webpubManifest,
        resources: webpubResources,
      },
    );

    assert.equal(
      Buffer.compare(Buffer.from(result.htmlPdf), Buffer.from(nodeHtmlPdf)),
      0,
      `${variant} Chromium HTML PDF must match Node WASM byte-for-byte`,
    );
    assert.equal(
      Buffer.compare(Buffer.from(result.wpPdf), Buffer.from(nodeWebPubPdf)),
      0,
      `${variant} Chromium WebPub PDF must match Node WASM byte-for-byte`,
    );
    assert.ok(result.pages >= 1);
    console.log(`[${variant}] Chromium WASM matches Node WASM byte-for-byte under strict CSP.`);
  } finally {
    await browser.close();
  }
}
