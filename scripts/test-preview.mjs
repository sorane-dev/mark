// SPDX-License-Identifier: MIT OR Apache-2.0
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, readFile, rename, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { chromium, expect } from "@playwright/test";

const binary = process.argv[2] ?? "target/debug/sorane-preview";
const browser = await chromium.launch();
const dir = await mkdtemp(join(tmpdir(), "sorane-preview-"));

async function check(name, content, watch, test, options, extraArgs = []) {
  const file = join(dir, name);
  await writeFile(file, content);
  const args = watch ? ["--watch", "--zed-file"] : ["--", file];
  if (options) {
    const path = join(dir, "options.json");
    await writeFile(path, JSON.stringify(options));
    args.unshift("--options", path);
  }
  const server = spawn(binary, ["--no-open", ...extraArgs, ...args], {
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
    const rootRes = await fetch(url);
    assert.equal(rootRes.status, 200);
    const csp = rootRes.headers.get("content-security-policy") ?? "";
    assert.ok(!csp.includes("unsafe-inline"), `preview CSP must not allow unsafe-inline: ${csp}`);
    assert.ok(csp.includes("style-src 'self'"), `preview CSP must set style-src 'self': ${csp}`);
    assert.ok(csp.includes("frame-src 'self'"), `preview CSP must set frame-src 'self': ${csp}`);
    const cssRes = await fetch(url + "preview.css");
    assert.equal(cssRes.status, 200);
    assert.match(cssRes.headers.get("content-type") ?? "", /^text\/css\b/);
    assert.equal((await fetch(url + "document", { headers: { Origin: "https://evil.example" } })).status, 403);
    const page = await browser.newPage();
    await page.goto(url);
    await expect(page.locator("header span")).toHaveText(name);
    await expect(page.locator("#preview-frame")).toHaveAttribute("sandbox", "allow-same-origin");
    await test(page, file, url, page.frameLocator("#preview-frame"));
    await page.close();
  } finally {
    server.kill();
    await exited;
  }
}

try {
  await check("手続 案内.md", "# 手続\n\n{申請|しんせい}", true, async (page, file, _url, doc) => {
    await expect(doc.locator("ruby rt")).toHaveText("しんせい");
    const unchanged = page.waitForResponse(r => r.status() === 304, { timeout: 5000 });
    await unchanged;
    await writeFile(file + ".tmp", "---\na: 1\na: 2\n---\n");
    await rename(file + ".tmp", file);
    await expect(page.locator("#notice")).toContainText("Preview not updated");
    await expect(doc.locator("h1")).toHaveText("手続");
    await writeFile(file, "# 修正済み\n\n```json preview\n{bad}\n```");
    await expect(doc.locator("h1")).toHaveText("修正済み");
    await expect(page.locator("#notice")).toContainText("InvalidStructuredPreview");
    await writeFile(file, "# 完了");
    await expect(doc.locator("h1")).toHaveText("完了");
    await expect(page.locator("#notice")).toBeEmpty();
  });
  const typesetBinary = process.argv[3];
  if (typesetBinary) {
    const deny = join(dir, "publication-deny.txt");
    const policy = join(dir, "publication-policy.json");
    await writeFile(deny, "SECRET-PUBLICATION-FIXTURE\n");
    await writeFile(policy, JSON.stringify({ deny_file: "publication-deny.txt", expected_tlp: "TLP:CLEAR" }));
    const source = [
      "---", "title: Checked report", "tlp: CLEAR", "---", "", "# Checked report", "",
      "Public material.", "", ":::internal-only", "", "SECRET-PUBLICATION-FIXTURE", "", ":::", "",
    ].join("\n");
    await check("public-report.md", source, true, async (page, file, url) => {
      assert.equal(await page.locator("a[href='export-public.pdf']").count(), 1);
      await page.locator("#layout-check").click();
      await expect(page.locator("#layout-report")).toContainText("0 findings");
      const checked = new URL("export-public.pdf?audience=internal", url);
      const accepted = await fetch(checked);
      assert.equal(accepted.status, 200, accepted.ok ? "" : await accepted.text());
      assert.match(accepted.headers.get("content-type"), /application\/pdf/);
      assert.equal(Buffer.from(await accepted.arrayBuffer()).subarray(0, 5).toString(), "%PDF-");

      await writeFile(file, source + "\nSECRET-PUBLICATION-FIXTURE\n");
      const rejected = await fetch(checked);
      assert.equal(rejected.status, 500);
      assert.doesNotMatch(await rejected.text(), /SECRET-PUBLICATION-FIXTURE/);
    }, { audience: "internal" }, [
      "--typeset-bin", typesetBinary, "--publication-checker", resolve("scripts/check-publication.py"),
      "--publication-policy", policy,
    ]);
  }
  const handout = await readFile("tests/fixtures/compatibility/editions.md", "utf8");
  await check("handout.md", handout.replace("external", "internal").replace("student", "instructor"), true, async (page, file, _url, doc) => {
    await expect(doc.locator("main")).toContainText("配布資料");
    await expect(doc.locator("main")).not.toContainText("PRIVATE");
    await writeFile(file, ":::internal-only\nPRIVATE");
    await expect(page.locator("#notice")).toContainText("unclosed publication container");
    await expect(doc.locator("main")).not.toContainText("PRIVATE");
    await expect(doc.locator("main")).toContainText("配布資料");
  }, { audience: "external", manual_profile: "student" });
  const dialects = await readFile("tests/fixtures/compatibility/dialects.md", "utf8");
  await check("dialects.md", dialects, false, async (_page, _file, _url, doc) => {
    await expect(doc.locator("h1 kbd")).toHaveText(["[Ctrl]", "[S]"]);
    await expect(doc.locator(".table-of-contents a")).toHaveText("操作 [Ctrl]+[S]");
    const details = doc.locator('details[data-callout="details"]');
    const alert = details.locator('[data-callout="caution"]');
    await expect(alert).toBeHidden();
    await details.locator("summary").click();
    await expect(alert).toBeVisible();
    await expect(alert).toContainText("本番データ");
    await expect(details.locator(".diagram--mermaid img")).toBeVisible();
    await expect(doc.locator("body")).not.toContainText("PRIVATE");
  });
  const cards = await readFile("tests/fixtures/compatibility/manual-cards.md", "utf8");
  await check("cards.md", cards, false, async (_page, _file, _url, doc) => {
    const card = doc.locator(".sorane-link-card");
    await expect(card.locator("a")).toHaveText("利用の手引");
    await expect(card.locator("a")).toHaveAttribute("href", "https://example.org/guide?lang=ja&v=2");
    await expect(card).toContainText("申請と照会の手順");
    const image = card.locator("img");
    await expect(image).toHaveAttribute("src", /^data:image\/svg\+xml;base64,/);
    await image.evaluate(img => img.decode());
    await expect(doc.locator("table.sorane-spec tbody tr")).toHaveCount(2);
    await expect(doc.locator(".spec-entry summary")).toHaveText(["DOC-01", "DOC-02"]);
  });
  const mermaidLabels = await readFile("tests/fixtures/compatibility/mermaid-labels.md", "utf8");
  await check("labels.md", mermaidLabels, false, async (page, _file, _url, doc) => {
    const images = doc.locator(".diagram--mermaid img");
    await expect(images).toHaveCount(6);
    await images.evaluateAll(nodes => Promise.all(nodes.map(img => img.decode())));
    await expect(page.locator("#notice")).toBeEmpty();
  });
  const revisions = await readFile("tests/fixtures/compatibility/revisions.md", "utf8");
  await check("revisions.md", revisions, true, async (page, file, _url, doc) => {
    await expect(doc.locator("h1")).toHaveText("決定稿の手順");
    await expect(doc.locator("main")).not.toContainText(/旧稿|コメントを確認|削除部分|社内限定/);
    await writeFile(file, "# 公開資料\n\n{>>未公開コメント");
    await expect(page.locator("#notice")).toContainText("unclosed CriticMarkup");
    await expect(doc.locator("body")).not.toContainText("未公開コメント");
    await expect(doc.locator("h1")).toHaveText("決定稿の手順");
  });
  await check("review.md", revisions + '\n{>>担当: <img src=x> [hidden](https://example.org/)<<}', false, async (_page, _file, _url, doc) => {
    await expect(doc.locator("h1 ins")).toHaveText("決定稿");
    await expect(doc.locator("h1 del")).toHaveText("旧稿");
    await expect(doc.locator('ins[title="担当"]')).toHaveText("追記");
    await expect(doc.getByRole("note").first()).toContainText("編集者: コメントを確認");
    await expect(doc.getByRole("note").last()).toContainText("<img src=x>");
    await expect(doc.locator("main img, .critic-comment a")).toHaveCount(0);
    await expect(doc.locator("main")).not.toContainText("社内限定");
  }, { critic_markup: "review" });
  const headings = await readFile("tests/fixtures/compatibility/docs-headings.md", "utf8");
  await check("headings.md", headings, false, async (_page, _file, _url, doc) => {
    for (const number of [2, 3]) {
      await doc.getByRole("link", { name: number + "番目" }).click();
      await expect(doc.locator("h2:target + p")).toHaveText("本文" + number);
    }
    await expect(doc.locator("nav a")).toHaveCount(10);
  }, { heading_ids: "docs" });
  const sample = await readFile("examples/preview.md", "utf8");
  await check("sample.md", sample, false, async (page, _file, _url, doc) => {
    await page.setViewportSize({ width: 480, height: 800 });
    await expect(doc.locator("ruby rt")).toHaveText("りようしゃとうろく");
    await expect(doc.locator("main")).toContainText("視聴覚資料");
    const heading = doc.locator(".patch-file thead th").first();
    await expect(heading).toHaveText("Old");
    await expect(heading).toHaveCSS("white-space", "nowrap");
  });
  await check("test.CSV", "id,name\n1,東京", false, async (page, file, _url, doc) => {
    await expect(doc.locator("table")).toContainText("東京");
    await writeFile(file, "id,name\n2,大阪");
    await page.reload();
    await expect(doc.locator("table")).toContainText("東京");
  });
  await check("dark-puml.md", "# Dark\n\n```plantuml\nAlice -> Bob: ping\n```\n", false, async (page, _file, _url, doc) => {
    await expect(page.locator("html")).toHaveAttribute("data-theme-dark", "true");
    const img = doc.locator(".diagram--plantuml img");
    await expect(img).toBeVisible();
    await img.evaluate(el => el.decode());
    for (const [label, expectedBg] of [["Light", "light"], ["Dark", "dark"], ["Grid", "grid"], ["Auto", "auto"]]) {
      const btn = page.getByRole("button", { name: label });
      await btn.click();
      await expect(page.locator("html")).toHaveAttribute("data-bg", expectedBg);
      await expect(doc.locator("html")).toHaveAttribute("data-bg", expectedBg);
      await expect(btn).toHaveAttribute("aria-pressed", "true");
    }
  }, undefined, ["--theme", "assets/themes/dark.yaml"]);
  await check("negotiation.md", "# Public Title\n\n:::internal-only\nInternal Only Note\n:::\n\nVisible Body.\n", false, async (_page, _file, url) => {
    const htmlRes = await fetch(url, { headers: { Accept: "text/html" } });
    assert.equal(htmlRes.status, 200);
    assert.match(htmlRes.headers.get("content-type") ?? "", /^text\/html/);
    assert.match(htmlRes.headers.get("vary") ?? "", /\bAccept\b/i);

    const mdRes = await fetch(url, { headers: { Accept: "text/markdown" } });
    assert.equal(mdRes.status, 200);
    assert.equal(mdRes.headers.get("content-type"), "text/markdown; charset=utf-8");
    assert.match(mdRes.headers.get("vary") ?? "", /\bAccept\b/i);
    assert.ok(Number(mdRes.headers.get("x-markdown-tokens")) > 0);
    const etag = mdRes.headers.get("etag");
    assert.ok(etag);
    const mdBody = await mdRes.text();
    assert.match(mdBody, /Visible Body\./);
    assert.doesNotMatch(mdBody, /Internal Only Note/);

    const cachedRes = await fetch(url, {
      headers: { Accept: "text/markdown", "If-None-Match": etag },
    });
    assert.equal(cachedRes.status, 304);
    assert.match(cachedRes.headers.get("vary") ?? "", /\bAccept\b/i);

    const internalRes = await fetch(url + "?audience=internal", {
      headers: { Accept: "text/markdown" },
    });
    assert.equal(internalRes.status, 200);
    const internalBody = await internalRes.text();
    assert.match(internalBody, /Internal Only Note/);
  });
  console.log("Preview watch, error recovery and snapshot passed");
} finally {
  await browser.close();
  await rm(dir, { recursive: true, force: true });
}
