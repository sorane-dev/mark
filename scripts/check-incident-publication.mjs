// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

import { chromium } from "playwright";

const [renderArg, typesetArg, outArg] = process.argv.slice(2);
assert.ok(renderArg && typesetArg && outArg,
  "Usage: node scripts/check-incident-publication.mjs SORANE_RENDER SORANE_TYPESET OUTPUT_DIRECTORY");
const render = resolve(renderArg);
const typeset = resolve(typesetArg);
const output = resolve(outArg);
const example = fileURLToPath(new URL("../examples/security-incident.md", import.meta.url));
const publish = fileURLToPath(new URL("./publish-document.py", import.meta.url));
const scanner = fileURLToPath(new URL("./check-publication.py", import.meta.url));
const stage = await mkdtemp(join(tmpdir(), "sorane-incident-qa-"));
const report = "security-incident-public";
const html = join(output, report + ".html");
const browserPdf = join(output, report + "-chromium.pdf");
const nativePdf = join(output, report + "-typeset.pdf");

function run(command, args) {
  return execFileSync(command, args, { encoding: "utf8", maxBuffer: 8 * 1024 * 1024 });
}

function plainPages(file) {
  return run("pdftotext", ["-layout", file, "-"]).split("\f").filter(page => page.trim());
}

function checkCopyTokens(pages, tokens) {
  const compact = pages.map(page => page.replace(/\s/g, ""));
  for (const token of tokens) {
    assert.ok(compact.some(page => page.includes(token.replace(/\s/g, ""))), `missing PDF text: ${token}`);
  }
}

try {
  await mkdir(output, { recursive: true });
  const options = join(stage, "public.json");
  const deny = join(stage, "private-values.txt");
  await writeFile(options, JSON.stringify({ audience: "external" }));
  await writeFile(deny, "TRAINING-IR-PRIVATE-001\n社内チケット保管先\n");
  const policy = join(stage, "policy.json");
  await writeFile(policy, JSON.stringify({ deny_file: "private-values.txt", expected_tlp: "TLP:CLEAR" }));
  const bundle = join(stage, "publication");
  const exportArgs = [publish, "export", example, "--render", render, "--typeset", typeset,
    "--policy", policy, "--output", bundle];
  console.log(run("python3", exportArgs).trim());
  const layout = JSON.parse(await readFile(join(bundle, "layout.json"), "utf8"));
  assert.ok(layout.convergence.converged && layout.pages.length > 2);
  assert.ok(layout.pages.every(page => page.content_items > 0 && page.unresolved_fragments.length === 0));
  assert.ok(layout.anchors["sec:evidence"].page_index < layout.anchors["sec:stix-appendix"].page_index);
  const review = run("python3", [publish, "review", example, "--render", render]);
  assert.ok(JSON.parse(review).removed_items.some(item => item.kind === "figure"));
  assert.doesNotMatch(review, /TRAINING-IR-PRIVATE-001|社内チケット保管先/);

  const unavailable = join(stage, "withheld");
  const broken = join(stage, "broken.md");
  await writeFile(broken, [
    "# Review", "", "[Reference](#private-sec)", "", ":::internal-only", "",
    "## Hidden {#private-sec}", "", ":::", "",
  ].join("\n"));
  const brokenReview = JSON.parse(run("python3", [publish, "review", broken, "--render", render]));
  assert.ok(brokenReview.new_reference_issues.some(issue => issue.rule === "broken-fragment-link"));
  const rejected = spawnSync("python3", [
    publish, "export", broken, "--render", render, "--typeset", typeset, "--policy", policy, "--output", unavailable,
  ], { encoding: "utf8" });
  assert.equal(rejected.status, 1, rejected.stderr);
  assert.match(rejected.stderr, /broken-fragment-link/);
  assert.doesNotMatch(rejected.stderr, /private-sec|Hidden/);
  await assert.rejects(readFile(join(unavailable, "document.pdf")), { code: "ENOENT" });

  const semanticHtml = join(stage, "structure.html");
  const semanticPdf = join(stage, "structure.pdf");
  const semanticSource = `<!doctype html><html lang="en"><head><title>Structure proof</title></head>
  <body><h1>Table proof</h1><table>
  <thead><tr><th scope="col" rowspan="2">Case header</th><th scope="colgroup" colspan="2">Grouped header</th></tr>
  <tr><th scope="col">First header</th><th scope="col">Second header</th></tr></thead>
  <tbody><tr><th scope="row">Case row</th><td>First value</td><td>Second value</td></tr></tbody>
  </table><h2>Following section</h2></body></html>`;
  await writeFile(semanticHtml, semanticSource);
  await renderNative(semanticHtml, semanticPdf, "Structure proof", "en");
  run("python3", [scanner, "--deny-file", deny, "--check-tag-order", semanticPdf]);
  const structure = run("pdfinfo", ["-struct-text", semanticPdf]);
  assert.match(structure, /\/RowSpan 2/);
  assert.match(structure, /\/ColSpan 2/);
  assert.match(structure, /Case header[\s\S]+Grouped header[\s\S]+First header[\s\S]+Second header[\s\S]+\/Scope \/Row[\s\S]+Case row[\s\S]+First value[\s\S]+Second value[\s\S]+Following section/);
  await writeFile(semanticHtml, semanticSource.replace("<h2>Following section</h2>", "<h3>Following section</h3>"));
  await renderNative(semanticHtml, semanticPdf, "Structure proof", "en");
  const invalidTags = spawnSync("python3", [scanner, "--deny-file", deny, "--check-tag-order", semanticPdf], { encoding: "utf8" });
  assert.equal(invalidTags.status, 1);
  assert.match(invalidTags.stderr, /heading level skipped/);

  const verticalHtml = join(stage, "vertical-structure.html");
  const verticalPdf = join(stage, "vertical-structure.pdf");
  const changes = Array.from({ length: 35 }, (_, i) =>
    `<tr><th scope="row">Item ${i + 1}</th><td>Change ${i + 1}</td></tr>`).join("");
  await writeFile(verticalHtml, `<!doctype html><html lang="en"><head><title>Vertical proof</title>
  <style>html { writing-mode: vertical-rl } @page { size: A5; margin: 18mm }</style></head>
  <body><h1>Change proof</h1><table class="sorane-vertical-comparison">
  <thead><tr><th scope="col">Before</th><th scope="col">After</th></tr></thead>
  <tbody><tr><th scope="rowgroup" rowspan="2">Merged case</th><td>First change</td></tr>
  <tr><td>Second change</td></tr>${changes}</tbody></table><h2>Conclusion</h2></body></html>`);
  await renderNative(verticalHtml, verticalPdf, "Vertical proof", "en");
  run("python3", [scanner, "--deny-file", deny, "--check-tag-order", verticalPdf]);
  const vertical = run("pdfinfo", ["-struct-text", verticalPdf]);
  assert.ok(plainPages(verticalPdf).length > 1, "expected a multi-page vertical table");
  assert.equal((vertical.match(/^\s+Table \(block\)/gm) || []).length, 1);
  assert.match(vertical, /\/RowSpan 2/);
  const verticalReadingOrder = vertical.split("\n").map(line => line.trim())
    .filter(line => line.startsWith('"')).map(line => line.slice(1, -1)).join("");
  assert.equal((verticalReadingOrder.match(/Before/g) || []).length, 1);
  assert.match(verticalReadingOrder, /BeforeAfterMerged caseFirst changeSecond change.*Item 35Change 35Conclusion/);

  const args = ["--no-config", "--options", options];
  const renderOptions = [...args, "--standalone", "--page-size", "A4", "--no-print-link-urls", "--target-counter-pages"];
  await writeFile(html, await readFile(join(bundle, "document.html")));
  await writeFile(nativePdf, await readFile(join(bundle, "document.pdf")));
  await writeFile(join(output, report + "-layout.json"), await readFile(join(bundle, "layout.json")));

  const chrome = await chromium.launch({
    channel: process.env.SORANE_REPORT_BROWSER_CHANNEL || undefined,
  });
  try {
    const page = await chrome.newPage({ locale: "ja-JP" });
    await page.route(/^https?:/, route => route.abort());
    async function printDocument(source, pdf, check) {
      await page.goto(pathToFileURL(source).href);
      await page.locator("figure.diagram img").evaluateAll(nodes =>
        Promise.all(nodes.map(image => image.decode())));
      await check(page);
      await page.pdf({ path: pdf, preferCSSPageSize: true, printBackground: true, tagged: true });
    }

    await printDocument(html, browserPdf, async page => {
      assert.equal(await page.locator("figure.diagram img").count(), 4);
      assert.equal(await page.locator('[id="sec:evidence"]').count(), 1);
      assert.equal(await page.locator('[id="sec:stix-appendix"]').count(), 1);
      const indicator = page.locator(".sorane-stix-tree .spec-section").filter({ hasText: "Indicators" });
      assert.equal(await indicator.getAttribute("open"), null);
      await indicator.locator(":scope > summary").click();
      assert.match(await indicator.innerText(), /login-check\.example/);
      await indicator.locator(":scope > summary").click();
      assert.equal(await page.locator(".sorane-stix-print").isVisible(), false);
      await page.emulateMedia({ media: "print" });
      assert.equal(await page.locator(".sorane-stix-print").isVisible(), true);
      await page.emulateMedia({ media: null });
    });

    // Exercise a long technical appendix without turning the sample into a stress fixture.
    const wideMarkdown = join(stage, "wide.md");
    const wideConfig = join(stage, "wide.toml");
    const wideHtml = join(stage, "wide.html");
    const wideChrome = join(stage, "wide-chromium.pdf");
    const wideNative = join(stage, "wide-typeset.pdf");
    const ipv6 = "2001:0db8:0000:0000:0000:ff00:0042:8329";
    const uuid = "observed-data--da4284ce-eecf-4d3b-843e-a873e8a0f4cd";
    const rows = Array.from({ length: 78 }, (_, i) => `| E${i + 1} | \`${ipv6}\` | \`${uuid}\` |`);
    const wideSource = [
      "---", "title: Technical inventory", "tlp: AMBER+STRICT",
      "tlp_restrictions: Incident responders only", "cover: {badge: TECHNICAL COVER}", "---", "", "# Appendix overview", "",
      "The technical inventory begins on the next page.", "", ":::page landscape", "",
      "## Technical inventory", "", "| Evidence ID | Observed address | STIX object ID |",
      "| --- | --- | --- |", ...rows, "", ":::", "", "End of technical inventory.", "",
    ].join("\n");
    await writeFile(wideMarkdown, wideSource);
    await writeFile(wideConfig, "[standalone]\ncover_page = true\n");
    await writeFile(wideHtml, run(render, ["--config", wideConfig, ...renderOptions.slice(1), wideMarkdown]));
    await printDocument(wideHtml, wideChrome, async page => {
      assert.equal(await page.locator("tbody tr").count(), rows.length);
    });
    await renderNative(wideHtml, wideNative, "Technical inventory", "en");
    for (const pdf of [wideChrome, wideNative]) {
      console.log(run("python3", [scanner, "--deny-file", deny, "--strict-pdf",
        "--expected-tlp", "TLP:AMBER+STRICT", "--expected-tlp-restrictions", "Incident responders only", pdf]).trim());
      const pages = plainPages(pdf);
      const firstTable = pages.findIndex(page => page.includes("Observed address"));
      const tablePages = pages.filter(page => /\bE[1-9][0-9]*\b/.test(page));
      assert.ok(firstTable >= 0 && tablePages.length > 1, "expected a multipage technical table");
      assert.ok(tablePages.every(page => page.includes("Observed address")), "table header did not repeat");
      assert.ok(pages[0].includes("TECHNICAL COVER") && !pages[0].includes("Appendix overview"),
        "expected a separate cover (" + pdf + "): " + pages[0].trim());
      checkCopyTokens(tablePages, [ipv6, uuid, "E78"]);
      console.log(`${pdf}: ${tablePages.length} table pages across ${pages.length} pages`);
      const pageNum = String(firstTable + 1);
      const size = run("pdfinfo", ["-f", pageNum, "-l", pageNum, pdf])
        .match(/Page\s+\d+ size:\s+([\d.]+) x ([\d.]+) pts/);
      assert.ok(size && Math.abs(Number(size[1]) - 841.9) < 2 && Math.abs(Number(size[2]) - 595.3) < 2,
        "expected an A4 landscape appendix");
    }
  } finally {
    await chrome.close();
  }

  const common = ["--deny-file", deny, "--strict-pdf", "--expected-tlp", "TLP:CLEAR"];
  console.log(run("python3", [scanner, ...common, "--require-tagged", html, browserPdf]).trim());
  console.log(run("python3", [scanner, ...common, "--require-tagged", nativePdf]).trim());
  const source = await readFile(example, "utf8");
  const tokens = [...new Set(source.match(/(?:indicator|observed-data|sighting|domain-name)--[0-9a-f-]{36}/g))];
  for (const pdf of [browserPdf, nativePdf]) {
    const pages = plainPages(pdf);
    assert.ok(pages.some(page => /\[domain-name:value\s*=\s*'login-check\.example'\]/.test(page)));
    checkCopyTokens(pages, tokens);
    console.log(`${pdf}: ${pages.length} pages`);
  }
  const nativePages = plainPages(nativePdf);
  const evidence = nativePages.findIndex(page => page.includes("根拠台帳")) + 1;
  const appendix = nativePages.findIndex(page => page.includes("正式な STIX ID")) + 1;
  const timeline = nativePages.findIndex(page => page.includes("発見から復旧までの時系列")) + 1;
  assert.ok(evidence && appendix && timeline);
  const nativeText = nativePages.join(" ").replace(/\s/g, "");
  for (const citation of [`E-05（p.${evidence}）`, `O-01（p.${appendix}）`, `監査ログのアラート（p.${timeline}）`]) {
    assert.ok(nativeText.includes(citation), `incorrect native page reference: ${citation}`);
  }
  assert.doesNotMatch(nativeText, /（p\.0）/);
} finally {
  await rm(stage, { recursive: true, force: true });
}

async function renderNative(source, pdf, title, lang) {
  run(typeset, ["--auto-fonts", "--pdf-standard", "pdf-ua1", "--title", title, "--lang", lang, "-o", pdf, source]);
}
