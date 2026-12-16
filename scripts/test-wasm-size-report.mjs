// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = resolve(import.meta.dirname, "..");
const scriptPath = resolve(root, "scripts/report-wasm-sizes.mjs");
const { collectWasmSizes, formatMarkdownTable, checkBudgets } = await import(
  pathToFileURL(scriptPath).href
);

function pseudoRandomBytes(seed, length) {
  const out = Buffer.allocUnsafe(length);
  let state = seed >>> 0;
  for (let i = 0; i < length; i++) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    out[i] = (state >>> 24) & 0xff;
  }
  return out;
}

function writeWasm(dir, size, seed) {
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "sorane_mark_bg.wasm"), pseudoRandomBytes(seed, size));
}

const tempRoot = mkdtempSync(join(tmpdir(), "sorane-wasm-report-"));

try {
  const splitDir = join(tempRoot, "split");
  const fullDir = join(tempRoot, "full");
  const compactDir = join(tempRoot, "compact");

  writeWasm(join(splitDir, "diagrams"), 3200, 11);
  writeWasm(join(splitDir, "core"), 1400, 22);
  writeWasm(join(splitDir, "maps"), 2100, 33);
  writeWasm(fullDir, 12000, 44);
  writeWasm(compactDir, 6000, 55);

  const report = collectWasmSizes({ splitDir, fullDir, compactDir });
  assert.deepEqual(
    report.modules.map((m) => m.name),
    ["core", "diagrams", "maps"],
    "core module appears first, followed alphabetically by other modules",
  );
  assert.equal(report.modules[0].rawBytes, 1400);
  assert.equal(report.splitTotal.rawBytes, 1400 + 3200 + 2100);
  assert.equal(report.full.rawBytes, 12000);
  assert.equal(report.compact.rawBytes, 6000);
  assert.ok(report.modules[0].gzipBytes > 0);
  assert.ok(report.modules[0].brotliBytes > 0);

  const table = formatMarkdownTable(report);
  const coreIdx = table.indexOf("| `core` |");
  const diagramsIdx = table.indexOf("| `diagrams` |");
  const mapsIdx = table.indexOf("| `maps` |");
  const totalIdx = table.indexOf("| `split-total` |");
  const fullIdx = table.indexOf("| `full` |");
  const compactIdx = table.indexOf("| `compact` |");
  assert.ok(coreIdx !== -1 && diagramsIdx > coreIdx && mapsIdx > diagramsIdx);
  assert.ok(totalIdx > mapsIdx && fullIdx > totalIdx && compactIdx > fullIdx);

  assert.deepEqual(checkBudgets(report), []);

  const jsonPath = join(tempRoot, "out", "sizes.json");
  const summaryPath = join(tempRoot, "step-summary.md");
  const cliOk = spawnSync(
    process.execPath,
    [
      scriptPath,
      splitDir,
      "--full",
      fullDir,
      "--compact",
      compactDir,
      "--json",
      jsonPath,
      "--github-summary",
      "--check-budgets",
      "--max-core-gzip",
      String(report.modules[0].gzipBytes),
      "--max-module-gzip",
      String(Math.max(...report.modules.map((m) => m.gzipBytes))),
    ],
    {
      encoding: "utf8",
      env: { ...process.env, GITHUB_STEP_SUMMARY: summaryPath },
    },
  );
  assert.equal(cliOk.status, 0, cliOk.stderr);
  assert.ok(cliOk.stdout.includes("| `core` |"));
  assert.ok(cliOk.stdout.includes("| `split-total` |"));

  const parsedJson = JSON.parse(readFileSync(jsonPath, "utf8"));
  assert.equal(parsedJson.splitTotal.gzipBytes, report.splitTotal.gzipBytes);
  assert.equal(parsedJson.full.rawBytes, 12000);

  const summary = readFileSync(summaryPath, "utf8");
  assert.ok(summary.includes("### WebAssembly Bundle Sizes"));
  assert.ok(summary.includes("| `compact` |"));

  // Violation: core >= full / 4
  const badCoreFull = join(tempRoot, "small-full");
  writeWasm(badCoreFull, 3000, 66);
  const failRatioCore = spawnSync(
    process.execPath,
    [scriptPath, splitDir, "--full", badCoreFull, "--check-budgets"],
    { encoding: "utf8" },
  );
  assert.notEqual(failRatioCore.status, 0);
  assert.ok(failRatioCore.stderr.includes("25%"));

  // Violation: compact >= full * 7 / 10
  const badCompact = join(tempRoot, "huge-compact");
  writeWasm(badCompact, 11000, 77);
  const failRatioCompact = spawnSync(
    process.execPath,
    [scriptPath, splitDir, "--full", fullDir, "--compact", badCompact, "--check-budgets"],
    { encoding: "utf8" },
  );
  assert.notEqual(failRatioCompact.status, 0);
  assert.ok(failRatioCompact.stderr.includes("70%"));

  // Violation: --max-core-gzip
  const failMaxCore = spawnSync(
    process.execPath,
    [
      scriptPath,
      splitDir,
      "--check-budgets",
      "--max-core-gzip",
      String(report.modules[0].gzipBytes - 1),
    ],
    { encoding: "utf8" },
  );
  assert.notEqual(failMaxCore.status, 0);
  assert.ok(failMaxCore.stderr.includes("--max-core-gzip"));

  // Violation: --max-module-gzip
  const failMaxMod = spawnSync(
    process.execPath,
    [
      scriptPath,
      splitDir,
      "--check-budgets",
      "--max-module-gzip",
      String(report.modules[1].gzipBytes - 1),
    ],
    { encoding: "utf8" },
  );
  assert.notEqual(failMaxMod.status, 0);
  assert.ok(failMaxMod.stderr.includes("--max-module-gzip"));
} finally {
  rmSync(tempRoot, { recursive: true, force: true });
}
