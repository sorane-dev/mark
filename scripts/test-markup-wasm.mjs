// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const [buildDirectory, nativeBinary, ...flags] = process.argv.slice(2);
assert.ok(buildDirectory && nativeBinary && flags.every((flag) => flag === "--browser" || flag === "--compact"),
  "Usage: node scripts/test-markup-wasm.mjs WASM_BINDGEN_DIRECTORY NATIVE_BINARY [--browser] [--compact]");
const compact = flags.includes("--compact");
const loaderPath = resolve(buildDirectory, "sorane_mark.js");
const wasmBytes = readFileSync(join(buildDirectory, "sorane_mark_bg.wasm"));
const { default: init, render_json: renderJson, select_body_json: selectBodyJson, preview_json: previewJson, fence_html: fenceHtml } = await import(pathToFileURL(loaderPath));
await init({ module_or_path: new WebAssembly.Module(wasmBytes) });

const fixtures = new URL("../tests/fixtures/", import.meta.url);
const readFixture = (name) => readFileSync(new URL(name, fixtures), "utf8");
const optionsPath = fileURLToPath(new URL("options.json", fixtures));
const optionText = readFileSync(optionsPath, "utf8");
const reference = readFixture("reference-ja.md");
const portable = readFixture("portable.toml.md");
const sitesProfile = readFixture("sites-core.yaml");
const multiline = readFixture("toml-multiline.md");
const nativeFences = readFixture("native-fences.md");
const previewFence = '## データ\n\n```json preview\n{"id":9007199254740993,"value":"<img src=x>"}\n```';
const withYaml = (source) => `---\n${source}${source.endsWith("\n") ? "" : "\n"}---\n\n## 本文\n`;
const academic = readFixture("compatibility/academic.md");
const revisions = readFixture("compatibility/revisions.md");
const manuals = new Map([
  ["Front matter variables", readFixture("compatibility/variables.md")],
  ["Docusaurus and Zenn manual", readFixture("compatibility/dialects.md")],
  ["Link card and standards lists", readFixture("compatibility/manual-cards.md")],
  ["Mermaid labels", readFixture("compatibility/mermaid-labels.md")],
]);
const cases = new Map([
  ...manuals,
  ["Accepted revisions", revisions],
  ["Academic citations", academic],
  ["Author-year citations", academic.replace("ieee", "apa")],
  ["Public handout", readFixture("compatibility/editions.md")],
  ["Japanese reference", reference],
  ["TOML front matter", portable],
  ["BOM and CRLF", `\uFEFF${reference.replaceAll("\n", "\r\n")}`],
  ["YAML Core scalars", withYaml(sitesProfile)],
  ["TOML delimiter inside strings", multiline],
  ["TOML delimiter inside strings with CRLF", multiline.replaceAll("\n", "\r\n")],
  ["Markdown structured preview", previewFence],
  ["Native Markdown fences", nativeFences],
  ["Japanese document compatibility", readFixture("compatibility/japanese.md")],
  ["ASCII packet compatibility", readFixture("compatibility/packet.md")],
  ["Publication links and table merges", readFixture("compatibility/publication.md")],
  ["Static patch and timed transcripts", readFixture("compatibility/static-publication-blocks.md")],
  ["Charts, GPX, calendar, and JSON Canvas", readFixture("compatibility/data-publication.md")],
  ["RDF, BibTeX, and terminal screens", readFixture("compatibility/linked-data-and-references.md")],
  ["CSL-JSON bibliography", readFixture("compatibility/csl-publication.md")],
  ["Grammars, AsyncAPI, Table Schema, CycloneDX, and SHACL", readFixture("compatibility/semantic-publication.md")],
  ["Wave 1-3 charts, diagrams, and technical previews", readFixture("compatibility/wave-extensions.md")],
  ["Mermaid SVG with HTML labels", readFixture("compatibility/mermaid-svg-labels.md")],
  ["Unicode ASCII box compatibility", readFixture("compatibility/unicode-boxes.md")],
  ["ASCII box compatibility", readFixture("compatibility/boxes.md")],
  ["ASCII branches and intersections", readFixture("compatibility/ascii-junctions.md")],
  ["Japanese composition", "## [25]{.tcy}日\n\n受付《《重要》》、[必須]{.em}。｜受付《うけつけ》。"],
  ["Static map", readFixture("compatibility/static-map.md")],
  ["Invalid ASCII packet", readFixture("compatibility/invalid-packet.md")],
  ["Bibliography", [
    "```word-bibliography",
    '<Sources xmlns="http://schemas.openxmlformats.org/officeDocument/2006/bibliography"><Source><Tag>Study</Tag><Title>調査</Title></Source></Sources>',
    "```", "", "引用 {{cite:Study#3–5}}", "", "::: bibliography",
  ].join("\n")],
  ["Sequence references", "図 {{ref:fig}}\n\n図 {{seq:figure}} {#fig}\n\n{{ref:missing}}"],
  ["Table of contents", "[TOC]\n\n# 受付\n\n## 審査 {#review}\n\n::: toc\n"],
  ["inert HTML, unsafe URLs and invalid math", "[X](javascript:alert(1)) <img src=x> $\\unknown{x}$ [[term:unknown]]"],
  ["empty document", ""],
]);
const invalidMarkup = new Map([
  ["Unclosed revision", "原稿 {>>PRIVATE"],
  ["Incomplete restricted block", ":::internal-only\nPRIVATE"],
  ["bad YAML", "---\na: [\n---\n## Hidden"],
  ["bad TOML", "+++\na = inf\n+++\n"],
  ["unclosed TOML metadata string", "+++\ntitle = \"\"\"never closed\n+++\n## Hidden"],
  ["YAML deficient indentation", withYaml("flow: [a,\nb, c]\n")],
  ["YAML metadata alias", withYaml("a: &shared [one]\nb: *shared\n")],
]);
const invalidOptions = new Map([
  ["Unknown revision mode", '{"critic_markup":"publish-all"}'],
  ["trailing JSON data", "{} {}"],
  ["invalid JSON escape", String.raw`{"glossary": "\q"}`],
  ["JSON options are null", "null"],
  ["unknown options field", '{"unexpected":true}'],
  ["duplicate options field", '{"glossary":{},"glossary":{}}'],
  ["glossary entry without href", '{"glossary":{"desk":{"title":"窓口"}}}'],
]);
const structuredSources = new Map([
  ["json", '{"id":9007199254740993,"value":"<img src=x>"}'],
  ["ndjson", '{"id":9007199254740993}\r\n\r\n{"id":2}\r\n'],
  ["yaml", "- off\n- true\n- {key: yes}\n"],
  ["toml", "[[events]]\nday = 2026-12-12\n"],
  ["csv", '備考,ID\r\n"a,b",001\r\n'],
  ["tsv", "備考\tID\n案内\t001\n"],
  ["xml", '<r xmlns:x="urn:example"><x:n a="1">&lt;img src=x&gt;</x:n></r>'],
]);
const invalidStructured = new Map([
  ["json", '[1,]'],
  ["ndjson", "1\r\n\r\n[] []\r\n"],
  ["yaml", "a: &shared [one]\nb: *shared\n"],
  ["toml", "a = inf"],
  ["csv", "one,two\n1,2,3\n"],
  ["xml", "<!DOCTYPE root [<!ENTITY item 'rejected'>]><root>&item;</root>"],
  ["unknown", ""],
]);

function nativeRender(source, options = optionsPath) {
  return spawnSync(nativeBinary, ["--json", ...(options ? ["--options", options] : []), "-"], { input: source, encoding: "utf8" });
}

function nativePreview(source, format) {
  return spawnSync(nativeBinary, ["--format", format, "--json", "-"], { input: source, encoding: "utf8" });
}

function expectError(label, result, wasm) {
  assert.ifError(result.error);
  assert.notEqual(result.status, 0, label);
  assert.equal(result.stdout, "", label);
  assert.throws(wasm, (error) => result.stderr.trimEnd() === `sorane-render: ${error.message}`, label);
}

const nativeJson = new Map();
// Raster mockups can select different font rasterizers on different targets.
// The browser checks the resulting PNG dimensions and image decoding below.
const normalizePng = (json) => json?.replaceAll(/data:image\/png;base64,[A-Za-z0-9+/=]+/g, "data:image/png;base64,MOCKUP");
for (const [label, source] of cases) {
  const result = nativeRender(source);
  assert.equal(result.status, 0, result.error?.message ?? result.stderr);
  const serialized = result.stdout.trimEnd();
  assert.equal(normalizePng(renderJson(source, optionText)), normalizePng(serialized), label);
  nativeJson.set(label, serialized);
}

const editionSource = readFixture("compatibility/editions.md");
const selected = spawnSync(nativeBinary, ["--select-json", "-"], { input: editionSource, encoding: "utf8" });
assert.equal(selected.status, 0, selected.stderr);
assert.equal(selectBodyJson(editionSource), selected.stdout.trimEnd());
assert.doesNotMatch(selected.stdout, /PRIVATE/);
for (const mode of ["review", "reject"]) {
  const name = mode + "-options.json";
  const path = fileURLToPath(new URL(name, fixtures));
  const result = nativeRender(revisions, path);
  assert.equal(result.status, 0, result.stderr);
  assert.equal(renderJson(revisions, readFixture(name)), result.stdout.trimEnd());
  const selection = spawnSync(nativeBinary, ["--select-json", "--options", path, "-"], { input: revisions, encoding: "utf8" });
  assert.equal(selection.status, 0, selection.stderr);
  assert.equal(selectBodyJson(revisions, readFixture(name)), selection.stdout.trimEnd());
}
const docsHeadingSource = readFixture("compatibility/docs-headings.md");
const docsHeadingOptions = fileURLToPath(new URL("docs-options.json", fixtures));
assert.equal(renderJson(docsHeadingSource, readFixture("docs-options.json")),
  nativeRender(docsHeadingSource, docsHeadingOptions).stdout.trimEnd());
for (const [label, source] of invalidMarkup) {
  expectError(label, nativeRender(source, ""), () => renderJson(source));
}
const nativePreviews = new Map();
for (const [format, source] of structuredSources) {
  const result = nativePreview(source, format);
  assert.equal(result.status, 0, result.error?.message ?? result.stderr);
  const serialized = result.stdout.trimEnd();
  assert.equal(previewJson(source, format), serialized, format);
  nativePreviews.set(format, serialized);
}
for (const [format, source] of invalidStructured) {
  expectError(format, nativePreview(source, format), () => previewJson(source, format));
}

const batch = [
  { info: "geojson", source: '{"type":"Point","coordinates":[139.7,35.6]}' },
  { info: "topojson", source: '{"type":"Topology","arcs":[[[139,35],[140,36]]],"objects":{"line":{"type":"LineString","arcs":[0]}}}' },
  { info: "mermaid alt=受付", source: "flowchart LR\n  A[申請] --> B[受付]" },
  { info: "plantuml", source: "@startuml\nAlice -> Bob : Hello\n@enduml" },
  { info: "browser html", source: "<button>受付</button>" },
  { info: "rust", source: "fn main() {}" },
  { info: "mermaid", source: "unknown diagram" },
];
const batchResult = spawnSync(nativeBinary, ["--fences-json", "-"], { input: JSON.stringify(batch), encoding: "utf8" });
assert.equal(batchResult.status, 0, batchResult.error?.message ?? batchResult.stderr);
for (const [index, result] of JSON.parse(batchResult.stdout).entries()) {
  const { info, source } = batch[index];
  if (result.error) {
    assert.throws(() => fenceHtml(source, info), (error) => error.message === result.error);
  } else {
    assert.equal(normalizePng(fenceHtml(source, info)), normalizePng(result.html));
  }
}

const scratch = await mkdtemp(join(tmpdir(), "sorane-mark-json-"));
try {
  const config = join(scratch, "options.json");
  const document = join(scratch, "reference.md");
  await writeFile(document, reference);
  for (const [label, invalid] of invalidOptions) {
    await writeFile(config, invalid);
    const result = spawnSync(nativeBinary, ["--json", "--options", config, document], { encoding: "utf8" });
    expectError(label, result, () => renderJson(reference, invalid));
  }
  // Output includes literal Unicode and exact integers before JavaScript converts it to Number.
  const source = withYaml("title: 案内\nid: 9007199254740993\n");
  const json = renderJson(source);
  assert.equal(json, nativeRender(source, "").stdout.trimEnd());
  assert.match(json, /"id":9007199254740993/);
  assert.deepEqual(Object.keys(JSON.parse(json)), ["html", "metadata", "headings", "fences", "diagnostics"]);
} finally {
  await rm(scratch, { recursive: true, force: true });
}
console.log(`Native and Node Wasm match for ${cases.size} documents, ${invalidMarkup.size} markup errors, and ${invalidOptions.size} JSON errors.`);
console.log(`Native and Node Wasm match for ${structuredSources.size} structured previews and ${invalidStructured.size} preview errors.`);

const nativeMockup = JSON.parse(nativeJson.get("Native Markdown fences"));
assert.equal(nativeMockup.diagnostics.length, compact ? 1 : 0);
assert.equal(nativeMockup.html.includes("data:image/png;base64,"), !compact);
if (compact) assert.match(nativeMockup.html, /<code class="language-browser">/);

if (flags.includes("--browser")) {
  const { chromium } = await import("@playwright/test");
  const executablePath = process.env.SORANE_MARKUP_CHROME;
  const browser = await chromium.launch(executablePath ? { executablePath } : {});
  try {
    const page = await browser.newPage();
    const typography = JSON.parse(nativeJson.get("Japanese composition")).html;
    const stylesheet = readFileSync(new URL("../assets/sorane-mark.css", import.meta.url), "utf8");
    await page.route("**/*", (route) => {
      switch (route.request().url()) {
        case "https://markup.test/": return route.fulfill({ contentType: "text/html", body: "<!doctype html><meta charset=utf-8>" });
        case "https://markup.test/sorane_mark.js": return route.fulfill({ contentType: "text/javascript", path: loaderPath });
        case "https://markup.test/sorane_mark_bg.wasm": return route.fulfill({ contentType: "application/wasm", body: wasmBytes });
        case "https://markup.test/typography": return route.fulfill({
          contentType: "text/html",
          headers: { "content-security-policy": "default-src 'none'; style-src 'self'" },
          body: `<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="/vertical.css"><main>${typography}</main>`,
        });
        case "https://markup.test/vertical.css": return route.fulfill({
          contentType: "text/css",
          body: stylesheet + "\nmain { writing-mode: vertical-rl; }",
        });
        default: return route.abort();
      }
    });
    await page.goto("https://markup.test/");
    const {
      browserJson, previewJson, fenceJson, diagramJson, mapJson, publicationJson, academicJson, manualsJson,
    } = await page.evaluate(async ({ source, options, xml, fence, diagrams, mapSource, publication, academic, manuals }) => {
      const { default: initMarkup, render_json: renderMarkup, preview_json: preview } = await import("/sorane_mark.js");
      await initMarkup();
      return {
        browserJson: renderMarkup(source, options),
        previewJson: preview(xml, "xml"),
        fenceJson: renderMarkup(fence, options),
        diagramJson: renderMarkup(diagrams, options),
        mapJson: renderMarkup(mapSource, options),
        publicationJson: renderMarkup(publication, options),
        academicJson: renderMarkup(academic, options),
        manualsJson: manuals.map(([name, text]) => [name, renderMarkup(text, options)]),
      };
    }, {
      source: reference,
      options: optionText,
      xml: structuredSources.get("xml"),
      fence: previewFence,
      diagrams: nativeFences,
      mapSource: cases.get("Static map"),
      publication: cases.get("Publication links and table merges"),
      academic,
      manuals: [...manuals],
    });
    assert.equal(normalizePng(browserJson), normalizePng(nativeJson.get("Japanese reference")));
    assert.equal(previewJson, nativePreviews.get("xml"));
    assert.equal(fenceJson, nativeJson.get("Markdown structured preview"));
    assert.equal(normalizePng(diagramJson), normalizePng(nativeJson.get("Native Markdown fences")));
    assert.equal(mapJson, nativeJson.get("Static map"));
    assert.equal(publicationJson, nativeJson.get("Publication links and table merges"));
    assert.equal(academicJson, nativeJson.get("Academic citations"));
    for (const [name, json] of manualsJson) assert.equal(json, nativeJson.get(name), name);
    const { html } = JSON.parse(browserJson);
    await page.setContent(`<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'none'"><main>${html}</main><aside>${JSON.parse(previewJson).html}${JSON.parse(fenceJson).html}</aside><section id="diagrams">${JSON.parse(diagramJson).html}</section><section id="map">${JSON.parse(mapJson).html}</section><section id="publication">${JSON.parse(publicationJson).html}</section><article>${JSON.parse(academicJson).html}</article>`);
    assert.equal(await page.locator("main h1").textContent(), "公共施設の利用案内");
    assert.ok(await page.locator("math").count() >= 6);
    assert.ok(await page.locator("ruby").count() >= 4);
    const aligned = await page.locator("td[align=right]").first().evaluate((cell) => getComputedStyle(cell).textAlign);
    assert.match(aligned, /^(?:-webkit-)?right$/);
    const dangling = await page.locator("a[href^='#']").evaluateAll((links) => links
      .map((link) => decodeURIComponent(link.hash.slice(1)))
      .filter((id) => !document.getElementById(id)));
    assert.deepEqual(dangling, [], "all local links and footnote backlinks resolve");
    const disclosure = page.locator("details[data-callout=attention]");
    assert.equal(await disclosure.evaluate((node) => node.open), false);
    await disclosure.locator("summary").click();
    assert.equal(await disclosure.evaluate((node) => node.open), true);
    assert.match(await page.locator("main > p").last().textContent(), /この文章で利用案内の全項目を確認できました/);
    assert.equal(await page.locator("aside table[data-format=xml] img, aside table[data-format=json] img").count(), 0);
    assert.equal(await page.locator("aside table[data-format=xml] td").last().textContent(), "<img src=x>");
    assert.equal(await page.locator("aside table[data-format=json] td").first().textContent(), "9007199254740993");
    const diagrams = await page.locator("#diagrams figure.diagram img").evaluateAll(async (images) => {
      await Promise.all(images.map((image) => image.decode()));
      return images.map((image) => [image.alt, image.naturalWidth, image.naturalHeight]);
    });
    assert.ok(diagrams.length >= (compact ? 14 : 15) && diagrams.every(([, width, height]) => width > 0 && height > 0));
    assert.deepEqual(diagrams.find(([alt]) => alt === "受付フォームの例"),
      compact ? undefined : ["受付フォームの例", 320, 180]);
    const map = page.locator("#map img");
    assert.deepEqual(await map.evaluate(async (image) => {
      await image.decode();
      return [image.naturalWidth, image.naturalHeight];
    }), [640, 474]);
    assert.equal(await page.locator("#map figcaption").textContent(), "模式図 <調査班>");
    assert.equal(await page.locator("#publication h2#review").textContent(), "申請の 流れ");
    assert.equal(await page.locator("#publication p a[href='#review']").count(), 2);
    assert.deepEqual(await page.locator("#publication td[rowspan]").evaluate((cell) => [
      cell.colSpan, cell.rowSpan, cell.textContent.trim(),
    ]), [2, 3, "国内"]);
    await page.goto("https://markup.test/typography");
    assert.deepEqual(await page.locator(".sorane-tcy").evaluate((node) => [
      getComputedStyle(node).writingMode, getComputedStyle(node).textCombineUpright,
    ]), ["vertical-rl", "all"]);
    assert.match(await page.locator(".sorane-emphasis").first().evaluate((node) =>
      getComputedStyle(node).textEmphasisStyle), /dot/);
    console.log("Chromium Wasm matches native and renders the Japanese reference and structured previews under a strict CSP.");
  } finally {
    await browser.close();
  }
}
