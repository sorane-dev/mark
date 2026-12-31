// SPDX-License-Identifier: MIT OR Apache-2.0
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { chromium, expect } from "@playwright/test";

const binary = process.argv[2] ?? "target/debug/sorane-preview";
const browser = await chromium.launch();
const dir = await mkdtemp(join(tmpdir(), "sorane-visual-transparency-"));

const fixture = `# Visual transparency check

\`\`\`mermaid alt="Flow"
flowchart LR
  A["Start"] --> B["End"]
\`\`\`

\`\`\`plantuml alt="Sequence"
@startuml
Alice -> Bob: ping
@enduml
\`\`\`

\`\`\`chart alt="Sales"
type: bar
categories: ["Q1", "Q2"]
series:
  - Revenue: [10, 20]
\`\`\`

\`\`\`chart alt="Roadmap"
type: timeline
title: Delivery roadmap
periods:
  - { label: Q1, section: Foundation, events: ["Parser hardening", "Test suite"] }
  - { label: Q2, section: Expansion, events: ["Charts", "OTel waterfall"] }
\`\`\`

\`\`\`qr alt="Opaque QR"
https://example.org
\`\`\`

\`\`\`qr transparent=light alt="Light Transparent QR"
https://example.org
\`\`\`

\`\`\`qr transparent=dark alt="Dark Transparent QR"
https://example.org
\`\`\`

\`\`\`abnf preview alt="ABNF"
greeting = "hi" 1*DIGIT
\`\`\`

\`\`\`regex preview alt="Regex"
/^(?P<id>[a-z]+)-(?:\\d{2})$/i
\`\`\`

\`\`\`browser html width=240 height=120 alt="Mockup"
<p>Hello</p>
\`\`\`
`;

async function inspectImage(page, locator) {
  await expect(locator).toBeVisible();
  return locator.evaluate(async img => {
    await img.decode();
    const rect = img.getBoundingClientRect();
    const w = img.naturalWidth || Math.round(rect.width);
    const h = img.naturalHeight || Math.round(rect.height);
    if (w <= 0 || h <= 0) {
      throw new Error(`Expected non-zero image dimensions, got ${w}x${h}`);
    }
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) {
      throw new Error("2D canvas context unavailable");
    }
    ctx.drawImage(img, 0, 0, w, h);
    const { data } = ctx.getImageData(0, 0, w, h);
    const alphaAt = (x, y) => data[(y * w + x) * 4 + 3];
    let opaqueCount = 0;
    let transparentCount = 0;
    for (let i = 3; i < data.length; i += 4) {
      if (data[i] > 0) opaqueCount++;
      if (data[i] === 0) transparentCount++;
    }
    return {
      width: w,
      height: h,
      corners: {
        topLeft: alphaAt(0, 0),
        topRight: alphaAt(w - 1, 0),
        bottomLeft: alphaAt(0, h - 1),
        bottomRight: alphaAt(w - 1, h - 1),
      },
      topLeftRgb: [data[0], data[1], data[2]],
      opaqueCount,
      transparentCount,
      total: w * h,
    };
  });
}

function assertTransparentCanvas(stats, label) {
  assert.equal(stats.corners.topLeft, 0, `${label}: expected transparent top-left corner`);
  assert.equal(stats.corners.topRight, 0, `${label}: expected transparent top-right corner`);
  assert.equal(stats.corners.bottomLeft, 0, `${label}: expected transparent bottom-left corner`);
  assert.equal(stats.corners.bottomRight, 0, `${label}: expected transparent bottom-right corner`);
  assert.ok(stats.opaqueCount > 0, `${label}: expected rendered non-empty pixels`);
}

async function withPreview(themePath, fileName, fn) {
  const file = join(dir, fileName);
  await writeFile(file, fixture);
  const server = spawn(binary, ["--no-open", "--theme", themePath, "--", file], {
    stdio: ["ignore", "pipe", "inherit"],
  });
  const exited = once(server, "exit");
  try {
    const lines = createInterface({ input: server.stdout });
    const url = await Promise.race([
      once(lines, "line").then(([line]) => line),
      exited.then(() => { throw Error("Preview exited before startup"); }),
    ]);
    assert.match(url, /^http:\/\/127\.0\.0\.1:\d+\/[a-f0-9]{32}\/$/);
    const page = await browser.newPage();
    await page.goto(url);
    await expect(page.locator("header span")).toHaveText(fileName);
    await expect(page.locator("#notice")).toBeEmpty();
    await fn(page, page.frameLocator("#preview-frame"));
    await page.close();
  } finally {
    server.kill();
    await exited;
  }
}

async function bodyStyles(page) {
  return page.evaluate(() => {
    const style = getComputedStyle(document.body);
    return {
      backgroundColor: style.backgroundColor,
      backgroundImage: style.backgroundImage,
    };
  });
}

try {
  await withPreview("assets/themes/dark.yaml", "dark-transparency.md", async (page, doc) => {
    await expect(page.locator("html")).toHaveAttribute("data-theme-dark", "true");
    await expect(page.locator("html")).toHaveAttribute("data-bg", "auto");
    assert.equal((await bodyStyles(page)).backgroundColor, "rgb(15, 23, 42)");

    for (const alt of ["Flow", "Sequence", "Sales", "Roadmap", "ABNF", "Regex", "Light Transparent QR"]) {
      const stats = await inspectImage(page, doc.locator(`img[alt="${alt}"]`));
      assertTransparentCanvas(stats, `dark/${alt}`);
    }

    const opaqueQr = await inspectImage(page, doc.locator('img[alt="Opaque QR"]'));
    assert.equal(opaqueQr.corners.topLeft, 255, "dark/Opaque QR: top-left should be opaque");
    assert.equal(opaqueQr.corners.topRight, 255, "dark/Opaque QR: top-right should be opaque");
    assert.equal(opaqueQr.corners.bottomLeft, 255, "dark/Opaque QR: bottom-left should be opaque");
    assert.equal(opaqueQr.corners.bottomRight, 255, "dark/Opaque QR: bottom-right should be opaque");
    assert.ok(
      opaqueQr.topLeftRgb[0] > 240 && opaqueQr.topLeftRgb[1] > 240 && opaqueQr.topLeftRgb[2] > 240,
      `dark/Opaque QR: expected near-white corner, got ${opaqueQr.topLeftRgb}`,
    );
    assert.equal(opaqueQr.opaqueCount, opaqueQr.total, "dark/Opaque QR: all pixels should be opaque");

    const darkQr = await inspectImage(page, doc.locator('img[alt="Dark Transparent QR"]'));
    assert.equal(darkQr.corners.topLeft, 255, "dark/Dark Transparent QR: top-left should be opaque");
    assert.equal(darkQr.corners.topRight, 255, "dark/Dark Transparent QR: top-right should be opaque");
    assert.equal(darkQr.corners.bottomLeft, 255, "dark/Dark Transparent QR: bottom-left should be opaque");
    assert.equal(darkQr.corners.bottomRight, 255, "dark/Dark Transparent QR: bottom-right should be opaque");
    assert.ok(
      darkQr.transparentCount > 0,
      "dark/Dark Transparent QR: expected transparent dark module cutouts",
    );

    const mockup = await inspectImage(page, doc.locator('img[alt="Mockup"]'));
    assert.equal(mockup.corners.bottomRight, 0, "dark/Mockup: bottom-right corner should be transparent");
    assert.ok(mockup.opaqueCount > 0, "dark/Mockup: expected rendered text pixels");

    await page.getByRole("button", { name: "Light" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-bg", "light");
    assert.equal((await bodyStyles(page)).backgroundColor, "rgb(255, 255, 255)");

    await page.getByRole("button", { name: "Dark" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-bg", "dark");
    assert.equal((await bodyStyles(page)).backgroundColor, "rgb(15, 23, 42)");

    await page.getByRole("button", { name: "Grid" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-bg", "grid");
    assert.ok((await bodyStyles(page)).backgroundImage.includes("linear-gradient"));

    await page.getByRole("button", { name: "Auto" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-bg", "auto");
    assert.equal((await bodyStyles(page)).backgroundColor, "rgb(15, 23, 42)");
  });

  await withPreview("assets/themes/light.yaml", "light-transparency.md", async (page, doc) => {
    await expect(page.locator("html")).toHaveAttribute("data-theme-dark", "false");
    assert.equal((await bodyStyles(page)).backgroundColor, "rgb(255, 255, 255)");

    for (const alt of ["Flow", "Sequence", "Roadmap", "ABNF", "Regex", "Light Transparent QR"]) {
      const stats = await inspectImage(page, doc.locator(`img[alt="${alt}"]`));
      assertTransparentCanvas(stats, `light/${alt}`);
    }

    await page.getByRole("button", { name: "Dark" }).click();
    await expect(page.locator("html")).toHaveAttribute("data-bg", "dark");
    assert.equal((await bodyStyles(page)).backgroundColor, "rgb(15, 23, 42)");
  });

  console.log("Visual transparency and theme switcher checks passed");
} finally {
  await browser.close();
  await rm(dir, { recursive: true, force: true });
}
