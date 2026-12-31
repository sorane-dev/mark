// SPDX-License-Identifier: MIT OR Apache-2.0

import { appendFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { brotliCompressSync, gzipSync } from "node:zlib";

function measureFile(name, filePath) {
  const buf = readFileSync(filePath);
  const gzip = gzipSync(buf, { level: 9 });
  const brotli = brotliCompressSync(buf);
  return {
    name,
    path: filePath,
    rawBytes: buf.byteLength,
    gzipBytes: gzip.byteLength,
    brotliBytes: brotli.byteLength,
  };
}

function sumSizes(entries, name) {
  return entries.reduce(
    (acc, entry) => ({
      name,
      rawBytes: acc.rawBytes + entry.rawBytes,
      gzipBytes: acc.gzipBytes + entry.gzipBytes,
      brotliBytes: acc.brotliBytes + entry.brotliBytes,
    }),
    { name, rawBytes: 0, gzipBytes: 0, brotliBytes: 0 },
  );
}

/**
 * Collect raw, gzip (-9), and brotli byte counts for split Wasm modules and
 * optional monolithic full/compact Wasm directories.
 */
export function collectWasmSizes({
  splitDir,
  fullDir = null,
  compactDir = null,
  typesetFullDir = null,
  typesetCompactDir = null,
}) {
  if (!splitDir) {
    throw new Error("splitDir is required");
  }
  const absSplit = resolve(splitDir);
  if (!existsSync(absSplit)) {
    throw new Error(`Split Wasm directory does not exist: ${absSplit}`);
  }

  const moduleDirs = readdirSync(absSplit, { withFileTypes: true })
    .filter((entry) => entry.isDirectory())
    .map((entry) => entry.name)
    .filter((name) => existsSync(join(absSplit, name, "sorane_mark_bg.wasm")))
    .sort((a, b) => {
      if (a === "core" && b !== "core") return -1;
      if (b === "core" && a !== "core") return 1;
      return a.localeCompare(b);
    });

  if (moduleDirs.length === 0) {
    throw new Error(`No */sorane_mark_bg.wasm modules found under ${absSplit}`);
  }

  const modules = moduleDirs.map((name) =>
    measureFile(name, join(absSplit, name, "sorane_mark_bg.wasm")),
  );
  const splitTotal = sumSizes(modules, "split-total");

  let full = null;
  if (fullDir) {
    const fullWasm = join(resolve(fullDir), "sorane_mark_bg.wasm");
    if (!existsSync(fullWasm)) {
      throw new Error(`Full Wasm binary not found: ${fullWasm}`);
    }
    full = measureFile("full", fullWasm);
  }

  let compact = null;
  if (compactDir) {
    const compactWasm = join(resolve(compactDir), "sorane_mark_bg.wasm");
    if (!existsSync(compactWasm)) {
      throw new Error(`Compact Wasm binary not found: ${compactWasm}`);
    }
    compact = measureFile("compact", compactWasm);
  }

  let typesetFull = null;
  if (typesetFullDir) {
    const typesetFullWasm = join(resolve(typesetFullDir), "sorane_typeset_bg.wasm");
    if (!existsSync(typesetFullWasm)) {
      throw new Error(`Typeset full Wasm binary not found: ${typesetFullWasm}`);
    }
    typesetFull = measureFile("typeset-full", typesetFullWasm);
  }

  let typesetCompact = null;
  if (typesetCompactDir) {
    const typesetCompactWasm = join(resolve(typesetCompactDir), "sorane_typeset_bg.wasm");
    if (!existsSync(typesetCompactWasm)) {
      throw new Error(`Typeset compact Wasm binary not found: ${typesetCompactWasm}`);
    }
    typesetCompact = measureFile("typeset-compact", typesetCompactWasm);
  }

  return { modules, splitTotal, full, compact, typesetFull, typesetCompact };
}

function formatKiB(bytes) {
  return `${(bytes / 1024).toFixed(1)} KiB`;
}

/**
 * Format collected Wasm bundle sizes as a Markdown table.
 */
export function formatMarkdownTable(report) {
  const rows = [
    ...report.modules,
    report.splitTotal,
    ...(report.full ? [report.full] : []),
    ...(report.compact ? [report.compact] : []),
    ...(report.typesetFull ? [report.typesetFull] : []),
    ...(report.typesetCompact ? [report.typesetCompact] : []),
  ];
  const lines = [
    "| Bundle / Module | Raw | Gzip (-9) | Brotli | Raw (bytes) | Gzip (bytes) | Brotli (bytes) |",
    "| --- | ---: | ---: | ---: | ---: | ---: | ---: |",
  ];
  for (const row of rows) {
    lines.push(
      `| \`${row.name}\` | ${formatKiB(row.rawBytes)} | ${formatKiB(row.gzipBytes)} | ${formatKiB(row.brotliBytes)} | ${row.rawBytes} | ${row.gzipBytes} | ${row.brotliBytes} |`,
    );
  }
  return lines.join("\n");
}

/**
 * Validate Wasm bundle size budgets and return an array of failure messages.
 */
export function checkBudgets(
  report,
  {
    maxCoreGzip = null,
    maxModuleGzip = null,
    maxTypesetFullGzip = null,
    maxTypesetCompactGzip = null,
  } = {},
) {
  const failures = [];
  const core = report.modules.find((m) => m.name === "core") ?? null;
  const lite = report.modules.find((m) => m.name === "lite") ?? null;

  if (lite && core && lite.gzipBytes > core.gzipBytes) {
    failures.push(
      `lite gzip (${lite.gzipBytes} B) must not exceed core gzip (${core.gzipBytes} B)`,
    );
  }

  if (report.full && core) {
    const threshold = Math.floor(report.full.gzipBytes / 4);
    if (!(core.gzipBytes < threshold)) {
      failures.push(
        `core gzip (${core.gzipBytes} B) must be < 25% of full gzip (${report.full.gzipBytes} B, threshold ${threshold} B)`,
      );
    }
  }

  if (report.full && report.compact) {
    const threshold = Math.floor((report.full.gzipBytes * 7) / 10);
    if (!(report.compact.gzipBytes < threshold)) {
      failures.push(
        `compact gzip (${report.compact.gzipBytes} B) must be < 70% of full gzip (${report.full.gzipBytes} B, threshold ${threshold} B)`,
      );
    }
  }

  if (report.typesetFull && report.typesetCompact) {
    const threshold = Math.floor((report.typesetFull.gzipBytes * 85) / 100);
    if (!(report.typesetCompact.gzipBytes < threshold)) {
      failures.push(
        `typeset-compact gzip (${report.typesetCompact.gzipBytes} B) must be < 85% of typeset-full gzip (${report.typesetFull.gzipBytes} B, threshold ${threshold} B)`,
      );
    }
  }

  if (maxCoreGzip !== null) {
    if (!core) {
      failures.push("core module missing for --max-core-gzip check");
    } else if (core.gzipBytes > maxCoreGzip) {
      failures.push(
        `core gzip (${core.gzipBytes} B) exceeds --max-core-gzip (${maxCoreGzip} B)`,
      );
    }
  }

  if (maxModuleGzip !== null) {
    for (const mod of report.modules) {
      if (mod.gzipBytes > maxModuleGzip) {
        failures.push(
          `module ${mod.name} gzip (${mod.gzipBytes} B) exceeds --max-module-gzip (${maxModuleGzip} B)`,
        );
      }
    }
  }

  if (maxTypesetFullGzip !== null) {
    if (!report.typesetFull) {
      failures.push("typeset-full bundle missing for --max-typeset-full-gzip check");
    } else if (report.typesetFull.gzipBytes > maxTypesetFullGzip) {
      failures.push(
        `typeset-full gzip (${report.typesetFull.gzipBytes} B) exceeds --max-typeset-full-gzip (${maxTypesetFullGzip} B)`,
      );
    }
  }

  if (maxTypesetCompactGzip !== null) {
    if (!report.typesetCompact) {
      failures.push("typeset-compact bundle missing for --max-typeset-compact-gzip check");
    } else if (report.typesetCompact.gzipBytes > maxTypesetCompactGzip) {
      failures.push(
        `typeset-compact gzip (${report.typesetCompact.gzipBytes} B) exceeds --max-typeset-compact-gzip (${maxTypesetCompactGzip} B)`,
      );
    }
  }

  return failures;
}

function parsePositiveInt(flag, raw) {
  if (!raw || !/^\d+$/.test(raw)) {
    throw new Error(`${flag} requires a non-negative integer`);
  }
  return Number.parseInt(raw, 10);
}

function parseCliArgs(argv) {
  let splitDir = null;
  let fullDir = null;
  let compactDir = null;
  let typesetFullDir = null;
  let typesetCompactDir = null;
  let jsonFile = null;
  let githubSummary = false;
  let verifyBudgets = false;
  let maxCoreGzip = null;
  let maxModuleGzip = null;
  let maxTypesetFullGzip = null;
  let maxTypesetCompactGzip = null;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    switch (arg) {
      case "--full":
        fullDir = argv[++i] ?? null;
        if (!fullDir) throw new Error("--full requires a directory");
        break;
      case "--compact":
        compactDir = argv[++i] ?? null;
        if (!compactDir) throw new Error("--compact requires a directory");
        break;
      case "--typeset-full":
        typesetFullDir = argv[++i] ?? null;
        if (!typesetFullDir) throw new Error("--typeset-full requires a directory");
        break;
      case "--typeset-compact":
        typesetCompactDir = argv[++i] ?? null;
        if (!typesetCompactDir) throw new Error("--typeset-compact requires a directory");
        break;
      case "--json":
        jsonFile = argv[++i] ?? null;
        if (!jsonFile) throw new Error("--json requires a file path");
        break;
      case "--github-summary":
        githubSummary = true;
        break;
      case "--check-budgets":
        verifyBudgets = true;
        break;
      case "--max-core-gzip":
        maxCoreGzip = parsePositiveInt("--max-core-gzip", argv[++i]);
        break;
      case "--max-module-gzip":
        maxModuleGzip = parsePositiveInt("--max-module-gzip", argv[++i]);
        break;
      case "--max-typeset-full-gzip":
        maxTypesetFullGzip = parsePositiveInt("--max-typeset-full-gzip", argv[++i]);
        break;
      case "--max-typeset-compact-gzip":
        maxTypesetCompactGzip = parsePositiveInt("--max-typeset-compact-gzip", argv[++i]);
        break;
      case "-h":
      case "--help":
        console.log(
          "Usage: node scripts/report-wasm-sizes.mjs SPLIT_DIR [--full FULL_DIR] [--compact COMPACT_DIR] [--typeset-full DIR] [--typeset-compact DIR] [--json FILE] [--github-summary] [--check-budgets] [--max-core-gzip BYTES] [--max-module-gzip BYTES] [--max-typeset-full-gzip BYTES] [--max-typeset-compact-gzip BYTES]",
        );
        return null;
      default:
        if (arg.startsWith("-")) {
          throw new Error(`Unknown option: ${arg}`);
        }
        if (splitDir !== null) {
          throw new Error(`Unexpected extra argument: ${arg}`);
        }
        splitDir = arg;
        break;
    }
  }

  if (!splitDir) {
    throw new Error("SPLIT_DIR is required");
  }

  return {
    splitDir,
    fullDir,
    compactDir,
    typesetFullDir,
    typesetCompactDir,
    jsonFile,
    githubSummary,
    verifyBudgets,
    maxCoreGzip,
    maxModuleGzip,
    maxTypesetFullGzip,
    maxTypesetCompactGzip,
  };
}

function main() {
  const parsed = parseCliArgs(process.argv.slice(2));
  if (!parsed) return;

  const report = collectWasmSizes({
    splitDir: parsed.splitDir,
    fullDir: parsed.fullDir,
    compactDir: parsed.compactDir,
    typesetFullDir: parsed.typesetFullDir,
    typesetCompactDir: parsed.typesetCompactDir,
  });

  const table = formatMarkdownTable(report);
  console.log(table);

  if (parsed.jsonFile) {
    const outPath = resolve(parsed.jsonFile);
    mkdirSync(dirname(outPath), { recursive: true });
    writeFileSync(outPath, `${JSON.stringify(report, null, 2)}\n`, "utf8");
  }

  if (parsed.githubSummary && process.env.GITHUB_STEP_SUMMARY) {
    appendFileSync(
      process.env.GITHUB_STEP_SUMMARY,
      `### WebAssembly Bundle Sizes\n\n${table}\n\n`,
      "utf8",
    );
  }

  if (parsed.verifyBudgets) {
    const failures = checkBudgets(report, {
      maxCoreGzip: parsed.maxCoreGzip,
      maxModuleGzip: parsed.maxModuleGzip,
      maxTypesetFullGzip: parsed.maxTypesetFullGzip,
      maxTypesetCompactGzip: parsed.maxTypesetCompactGzip,
    });
    if (failures.length > 0) {
      for (const failure of failures) {
        console.error(`Wasm size budget violation: ${failure}`);
      }
      process.exitCode = 1;
    }
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    main();
  } catch (error) {
    console.error(error instanceof Error ? error.message : String(error));
    process.exitCode = 1;
  }
}
