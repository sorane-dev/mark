// SPDX-License-Identifier: MIT OR Apache-2.0
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rename, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { chromium, expect } from "@playwright/test";

const binary = process.argv[2] ?? "target/debug/sorane-preview";
const browser = await chromium.launch();
const dir = await mkdtemp(join(tmpdir(), "sorane-preview-"));

async function check(name, content, watch, test, options) {
  const file = join(dir, name);
  await writeFile(file, content);
  const args = watch ? ["--watch", "--zed-file"] : ["--", file];
  if (options) {
    const path = join(dir, "options.json");
    await writeFile(path, JSON.stringify(options));
    args.unshift("--options", path);
  }
  const server = spawn(binary, ["--no-open", ...args], {
    env: { ...process.env, ZED_FILE: file },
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
    assert.equal((await fetch(new URL("/", url))).status, 404);
    assert.equal((await fetch(url + "other.md")).status, 404);
    const page = await browser.newPage();
    await page.goto(url);
    await expect(page.locator("header span")).toHaveText(name);
    await test(page, file);
    await page.close();
  } finally {
    server.kill();
    await exited;
  }
}

try {
  await check("手続 案内.md", "# 手続\n\n{申請|しんせい}", true, async (page, file) => {
    await expect(page.locator("ruby rt")).toHaveText("しんせい");
    const unchanged = page.waitForResponse(r => r.status() === 304, { timeout: 5000 });
    await unchanged;
    await writeFile(file + ".tmp", "---\na: 1\na: 2\n---\n");
    await rename(file + ".tmp", file);
    await expect(page.locator("#notice")).toContainText("Preview not updated");
    await expect(page.locator("h1")).toHaveText("手続");
    await writeFile(file, "# 修正済み\n\n```json preview\n{bad}\n```");
    await expect(page.locator("h1")).toHaveText("修正済み");
    await expect(page.locator("#notice")).toContainText("InvalidStructuredPreview");
    await writeFile(file, "# 完了");
    await expect(page.locator("h1")).toHaveText("完了");
    await expect(page.locator("#notice")).toBeEmpty();
  });
  const handout = await readFile("tests/fixtures/compatibility/editions.md", "utf8");
  await check("handout.md", handout.replace("external", "internal").replace("student", "instructor"), true, async (page, file) => {
    await expect(page.locator("main")).toContainText("配布資料");
    await expect(page.locator("main")).not.toContainText("PRIVATE");
    await writeFile(file, ":::internal-only\nPRIVATE");
    await expect(page.locator("#notice")).toContainText("unclosed publication container");
    await expect(page.locator("main")).not.toContainText("PRIVATE");
    await expect(page.locator("main")).toContainText("配布資料");
  }, { audience: "external", manual_profile: "student" });
  const headings = await readFile("tests/fixtures/compatibility/docs-headings.md", "utf8");
  await check("headings.md", headings, false, async page => {
    for (const number of [2, 3]) {
      await page.getByRole("link", { name: number + "番目" }).click();
      await expect(page.locator("h2:target + p")).toHaveText("本文" + number);
    }
    await expect(page.locator("nav a")).toHaveCount(10);
  }, { heading_ids: "docs" });
  const sample = await readFile("examples/preview.md", "utf8");
  await check("sample.md", sample, false, async page => {
    await page.setViewportSize({ width: 480, height: 800 });
    await expect(page.locator("ruby rt")).toHaveText("りようしゃとうろく");
    await expect(page.locator("main")).toContainText("視聴覚資料");
    const heading = page.locator(".patch-file thead th").first();
    await expect(heading).toHaveText("Old");
    await expect(heading).toHaveCSS("white-space", "nowrap");
  });
  await check("test.CSV", "id,name\n1,東京", false, async (page, file) => {
    await expect(page.locator("table")).toContainText("東京");
    await writeFile(file, "id,name\n2,大阪");
    await page.reload();
    await expect(page.locator("table")).toContainText("東京");
  });
  console.log("Preview watch, error recovery and snapshot passed");
} finally {
  await browser.close();
  await rm(dir, { recursive: true, force: true });
}
