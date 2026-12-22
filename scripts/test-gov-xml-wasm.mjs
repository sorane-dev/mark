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
  if (arg === "--compact") {
    flags.add(arg);
  } else if (!arg.startsWith("-") && nativeBinary === null) {
    nativeBinary = arg;
  } else {
    throw new Error(
      "Usage: node scripts/test-gov-xml-wasm.mjs GOV_XML_WASM_DIR [NATIVE_BINARY] [--compact]",
    );
  }
}
assert.ok(
  buildDir,
  "Usage: node scripts/test-gov-xml-wasm.mjs GOV_XML_WASM_DIR [NATIVE_BINARY] [--compact]",
);

const compact = flags.has("--compact");
const variant = compact ? "compact" : "full";
const loaderPath = resolve(buildDir, "loader.mjs");
const wasmPath = resolve(buildDir, variant, "sorane_gov_xml_bg.wasm");
const wasmBytes = readFileSync(wasmPath);

const fmtKb = (n) => `${(n / 1024).toFixed(1)} KiB`;
console.log(
  `[${variant}] sorane_gov_xml_bg.wasm: raw=${fmtKb(wasmBytes.length)} (${wasmBytes.length} B), ` +
    `gzip=${fmtKb(gzipSync(wasmBytes).length)}, brotli=${fmtKb(brotliCompressSync(wasmBytes).length)}`,
);

const {
  inspectXmlJson,
  inspectXmlMarkdown,
  inspectXmlHtml,
  inspectXmlSvg,
  inspectXmlWithViewsJson,
  inspectXmlWithViewsMarkdown,
  inspectXmlWithViewsHtml,
  renderXmlWithXslJson,
  renderPackageJson,
} = await import(pathToFileURL(loaderPath).href);

const sampleXml = `<?xml version="1.0" encoding="UTF-8"?>
<?xml-stylesheet type="text/xsl" href="notice.xsl"?>
<DataRoot>
  <通知書名称>決定通知書</通知書名称>
  <IssueDate>2026-12-21</IssueDate>
  <ApplicantName>sorane</ApplicantName>
  <Amount>125000</Amount>
</DataRoot>
`;

const sampleXsl = `<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="html"/>
  <xsl:template match="/">
    <html>
      <head><title><xsl:value-of select="/DataRoot/通知書名称"/></title></head>
      <body>
        <h1><xsl:value-of select="/DataRoot/通知書名称"/></h1>
        <p><xsl:value-of select="/DataRoot/ApplicantName"/>: <xsl:value-of select="format-number(/DataRoot/Amount, '#,##0')"/>円</p>
        <script>alert("strip")</script>
      </body>
    </html>
  </xsl:template>
</xsl:stylesheet>
`;

function crc32(buf) {
  let crc = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    crc ^= buf[i];
    for (let j = 0; j < 8; j++) {
      const mask = -(crc & 1);
      crc = (crc >>> 1) ^ (0xedb88320 & mask);
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function buildStoredZip(entries) {
  const localParts = [];
  const cdParts = [];
  let offset = 0;
  for (const { name, body } of entries) {
    const nameBuf = Buffer.from(name, "utf8");
    const bodyBuf = Buffer.isBuffer(body) ? body : Buffer.from(body, "utf8");
    const crc = crc32(bodyBuf);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6);
    local.writeUInt16LE(0, 8);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(bodyBuf.length, 18);
    local.writeUInt32LE(bodyBuf.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    localParts.push(local, nameBuf, bodyBuf);

    const cd = Buffer.alloc(46);
    cd.writeUInt32LE(0x02014b50, 0);
    cd.writeUInt16LE(20, 4);
    cd.writeUInt16LE(20, 6);
    cd.writeUInt16LE(0x0800, 8);
    cd.writeUInt16LE(0, 10);
    cd.writeUInt32LE(crc, 16);
    cd.writeUInt32LE(bodyBuf.length, 20);
    cd.writeUInt32LE(bodyBuf.length, 24);
    cd.writeUInt16LE(nameBuf.length, 28);
    cd.writeUInt32LE(offset, 42);
    cdParts.push(cd, nameBuf);

    offset += local.length + nameBuf.length + bodyBuf.length;
  }
  const cdBuf = Buffer.concat(cdParts);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(entries.length, 8);
  eocd.writeUInt16LE(entries.length, 10);
  eocd.writeUInt32LE(cdBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  return new Uint8Array(Buffer.concat([...localParts, cdBuf, eocd]));
}

function runNative(args) {
  const res = spawnSync(nativeBinary, args, { encoding: "utf8" });
  assert.equal(res.status, 0, `native CLI failed (${args.join(" ")}): ${res.stderr}`);
  return res.stdout;
}

const xmlJson = await inspectXmlJson(sampleXml, { variant });
const parsedDoc = JSON.parse(xmlJson);
assert.equal(parsedDoc.title, "決定通知書");
const xmlMd = await inspectXmlMarkdown(sampleXml, { variant });
const xmlHtml = await inspectXmlHtml(sampleXml, { variant });
const xmlSvg = await inspectXmlSvg(sampleXml, { variant });
assert.ok(xmlMd.includes("決定通知書"), `${variant} markdown missing title`);
assert.ok(xmlHtml.includes("決定通知書"), `${variant} html missing title`);
assert.ok(xmlSvg.includes("<svg"), `${variant} svg missing <svg`);

const viewXml = `<?xml version="1.0" encoding="UTF-8"?>
<BenefitNotice xmlns="urn:example:benefit">
  <Recipient>テスト 花子</Recipient>
  <Row><Kind>1</Kind><Amount>50000</Amount></Row>
</BenefitNotice>`;
const viewDef = {
  version: 2,
  id: "example-benefit",
  title: "給付金通知書",
  root: { namespace_prefix: "urn:example:benefit", names: ["BenefitNotice"] },
  entries: [
    { kind: "field", path: ["Recipient"], label: "受給者" },
    {
      kind: "table",
      path: ["Row"],
      title: "内訳",
      columns: [
        { path: ["Kind"], label: "区分", code_map: { "1": "基本給付" } },
        { path: ["Amount"], label: "金額", format: "jpy" },
      ],
    },
  ],
};
const viewed = JSON.parse(await inspectXmlWithViewsJson(viewXml, viewDef, { variant }));
assert.equal(viewed.kind, "custom-xml-view", `${variant} custom view kind mismatch`);
assert.equal(viewed.format_id, "example-benefit", `${variant} custom view format_id mismatch`);
assert.equal(viewed.sections[0]?.rows[0]?.[0], "基本給付", `${variant} code_map mismatch`);
assert.equal(viewed.sections[0]?.rows[0]?.[1], "50,000円", `${variant} jpy format mismatch`);
const viewedMd = await inspectXmlWithViewsMarkdown(viewXml, viewDef, { variant });
const viewedHtml = await inspectXmlWithViewsHtml(viewXml, viewDef, { variant });
assert.ok(viewedMd.includes("基本給付"), `${variant} custom view markdown missing code_map`);
assert.ok(viewedHtml.includes("50,000円"), `${variant} custom view html missing jpy`);

// Verify loader.mjs and loader.d.mts export identical function names
const loaderMjsSrc = readFileSync(loaderPath, "utf8");
const loaderDtsSrc = readFileSync(resolve(buildDir, "loader.d.mts"), "utf8");
const mjsExports = [...loaderMjsSrc.matchAll(/^export\s+(?:async\s+)?function\s+(\w+)/gm)]
  .map((m) => m[1])
  .sort();
const dtsExports = [...loaderDtsSrc.matchAll(/^export\s+function\s+(\w+)/gm)]
  .map((m) => m[1])
  .sort();
assert.deepEqual(mjsExports, dtsExports, "loader.mjs and loader.d.mts function exports drifted");

const tmpDir = await mkdtemp(join(tmpdir(), "sorane-gov-xml-wasm-"));
try {
  const xmlFile = join(tmpDir, "notice.xml");
  const xslFile = join(tmpDir, "notice.xsl");
  const outDir = join(tmpDir, "rendered");
  await writeFile(xmlFile, sampleXml, "utf8");
  await writeFile(xslFile, sampleXsl, "utf8");

  if (nativeBinary) {
    assert.deepEqual(
      JSON.parse(xmlJson),
      JSON.parse(runNative(["inspect", xmlFile, "--json"])),
      `${variant} inspect JSON parity mismatch`,
    );
    assert.equal(
      xmlMd.trimEnd(),
      runNative(["inspect", xmlFile, "--markdown"]).trimEnd(),
      `${variant} inspect Markdown parity mismatch`,
    );
    assert.equal(
      xmlHtml.trimEnd(),
      runNative(["inspect", xmlFile, "--html"]).trimEnd(),
      `${variant} inspect HTML parity mismatch`,
    );
    assert.equal(
      xmlSvg.trimEnd(),
      runNative(["inspect", xmlFile, "--svg"]).trimEnd(),
      `${variant} inspect SVG parity mismatch`,
    );
  }

  if (compact) {
    await assert.rejects(
      () => renderXmlWithXslJson(sampleXml, sampleXsl, { variant }),
      /"full" variant/,
    );
    await assert.rejects(
      () => renderPackageJson(new Uint8Array([1, 2, 3]), { variant }),
      /"full" variant/,
    );
    console.log("[compact] inspection parity and full-variant guards OK");
  } else {
    const rendered = JSON.parse(await renderXmlWithXslJson(sampleXml, sampleXsl, { variant }));
    assert.equal(rendered.rendered_via_xslt, true);
    assert.equal(rendered.quirks_mode, true);
    assert.ok(rendered.stripped_elements >= 1, "expected <script> to be stripped");
    assert.ok(rendered.html.includes("125,000円"), "expected formatted amount");
    assert.ok(!rendered.html.includes("<script"), "script tag leaked into sanitized HTML");

    if (nativeBinary) {
      runNative(["render", xmlFile, "--xsl", xslFile, "--out-dir", outDir]);
      const nativeHtml = readFileSync(join(outDir, "index.html"), "utf8");
      assert.equal(rendered.html, nativeHtml, "full XSLT rendered HTML parity mismatch");
    }

    const zipBytes = buildStoredZip([
      { name: "notice.xml", body: sampleXml },
      { name: "notice.xsl", body: sampleXsl },
    ]);
    const pkg = JSON.parse(await renderPackageJson(zipBytes, { variant }));
    assert.equal(pkg.documents.length, 1);
    assert.equal(pkg.documents[0].rendered_via_xslt, true);
    assert.ok(pkg.documents[0].html.includes("125,000円"));
    console.log("[full] inspection, XSLT, and ZIP package parity OK");
  }
} finally {
  await rm(tmpDir, { recursive: true, force: true });
}
