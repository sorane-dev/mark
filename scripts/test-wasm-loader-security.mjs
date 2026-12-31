// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash, createPublicKey, generateKeyPairSync, verify as cryptoVerify } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const repoRoot = resolve(import.meta.dirname, "..");
const srcLoader = join(repoRoot, "wasm/loader.mjs");
const emitScript = join(repoRoot, "wasm/emit-manifest.mjs");
const MIN_WASM = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
const STUB_CORE_JS = [
  "export default async function init({ module_or_path }) { globalThis.__lastMarkWasmArg = module_or_path; }",
  "export function builtin_theme_yaml(name) { return 'name: ' + name; }",
  "export function select_body_json(src) { return JSON.stringify({ src }); }",
  "",
].join("\n");

const work = mkdtempSync(join(tmpdir(), "sorane-mark-loader-sec-"));
try {
  // 1. Unstamped loader without manifest.json must fail closed
  const bareDir = join(work, "bare");
  mkdirSync(join(bareDir, "core"), { recursive: true });
  copyFileSync(srcLoader, join(bareDir, "loader.mjs"));
  writeFileSync(join(bareDir, "core/sorane_mark.js"), STUB_CORE_JS);
  writeFileSync(join(bareDir, "core/sorane_mark_bg.wasm"), MIN_WASM);

  const bareLoader = await import(pathToFileURL(join(bareDir, "loader.mjs")).href);
  await assert.rejects(() => bareLoader.selectBodyJson("# Hi"), /manifest/i);

  // Invalid digest in configureWasmIntegrity fails immediately
  assert.throws(
    () => bareLoader.configureWasmIntegrity({ integrityMap: { "core/sorane_mark_bg.wasm": "sha256-bad" } }),
    /Invalid SHA-384/,
  );

  // Wrong digest fails closed
  bareLoader.configureWasmIntegrity({ integrityMap: { "core/sorane_mark_bg.wasm": `sha384-${"A".repeat(64)}` } });
  await assert.rejects(() => bareLoader.selectBodyJson("# Hi"), /SHA-384 integrity mismatch/);

  // Explicit opt-out works
  bareLoader.configureWasmIntegrity({ allowUnverified: true });
  assert.equal(JSON.parse(await bareLoader.selectBodyJson("# Hi")).src, "# Hi");

  // 2. Emit manifest + signatures (Ed25519 + ML-DSA-87) and verify stamped auto-pin
  const bundleDir = join(work, "bundle");
  mkdirSync(join(bundleDir, "core"), { recursive: true });
  copyFileSync(srcLoader, join(bundleDir, "loader.mjs"));
  writeFileSync(join(bundleDir, "core/sorane_mark.js"), STUB_CORE_JS);
  writeFileSync(join(bundleDir, "core/sorane_mark_bg.wasm"), MIN_WASM);

  const ed = generateKeyPairSync("ed25519");
  const ml = generateKeyPairSync("ml-dsa-87");
  const edPrivPath = join(work, "ed25519.pem");
  const mlPrivPath = join(work, "mldsa87.pem");
  writeFileSync(edPrivPath, ed.privateKey.export({ type: "pkcs8", format: "pem" }));
  writeFileSync(mlPrivPath, ml.privateKey.export({ type: "pkcs8", format: "pem" }));

  execFileSync(process.execPath, [
    emitScript,
    bundleDir,
    "--sign-key", edPrivPath, "--sign-key-id", "ed-mark-1",
    "--sign-key", mlPrivPath, "--sign-key-id", "ml-mark-1",
  ]);

  const manifestBytes = readFileSync(join(bundleDir, "manifest.json"));
  const manifest = JSON.parse(manifestBytes.toString("utf8"));
  assert.equal(manifest.schema, "sorane-viewer-manifest/1");
  assert.equal(manifest.viewer_id, "@sorane/mark");
  const expectedSri = `sha384-${createHash("sha384").update(MIN_WASM).digest("base64")}`;
  assert.equal(manifest.files["core/sorane_mark_bg.wasm"].integrity, expectedSri);

  const sums = readFileSync(join(bundleDir, "SHA256SUMS.txt"), "utf8").trim().split("\n");
  assert.equal(sums.length, 3);
  for (const line of sums) {
    const [hash, file] = line.split("  ");
    assert.equal(createHash("sha256").update(readFileSync(join(bundleDir, file))).digest("hex"), hash);
  }

  const sigEnv = JSON.parse(readFileSync(join(bundleDir, "manifest.json.sig.json"), "utf8"));
  assert.equal(sigEnv.schema, "sorane-viewer-signature/1");
  assert.equal(sigEnv.signatures.length, 2);
  const manifestSri = `sha384-${createHash("sha384").update(manifestBytes).digest("base64")}`;
  const payload = Buffer.concat([
    Buffer.from(`sorane-viewer-signature/1\n${manifestSri}\n`, "utf8"),
    manifestBytes,
  ]);
  for (const entry of sigEnv.signatures) {
    const pub = createPublicKey({
      key: Buffer.from(entry.public_key_spki_b64, "base64"),
      format: "der",
      type: "spki",
    });
    assert.equal(cryptoVerify(null, payload, pub, Buffer.from(entry.signature_b64, "base64")), true);
  }

  // Stamped loader auto-verifies even without manifest.json
  const stampedOnly = join(work, "stamped-only");
  mkdirSync(join(stampedOnly, "core"), { recursive: true });
  copyFileSync(join(bundleDir, "loader.mjs"), join(stampedOnly, "loader.mjs"));
  writeFileSync(join(stampedOnly, "core/sorane_mark.js"), STUB_CORE_JS);
  writeFileSync(join(stampedOnly, "core/sorane_mark_bg.wasm"), MIN_WASM);
  const stampedLoader = await import(pathToFileURL(join(stampedOnly, "loader.mjs")).href);
  globalThis.__lastMarkWasmArg = null;
  await stampedLoader.builtinThemeYaml("light");
  assert.ok(globalThis.__lastMarkWasmArg instanceof WebAssembly.Module);

  // Tampered Wasm fails closed
  const tamperedDir = join(work, "tampered");
  mkdirSync(join(tamperedDir, "core"), { recursive: true });
  copyFileSync(join(bundleDir, "loader.mjs"), join(tamperedDir, "loader.mjs"));
  writeFileSync(join(tamperedDir, "core/sorane_mark.js"), STUB_CORE_JS);
  const badWasm = Buffer.from(MIN_WASM);
  badWasm[7] = 0x02;
  writeFileSync(join(tamperedDir, "core/sorane_mark_bg.wasm"), badWasm);
  const tamperedLoader = await import(pathToFileURL(join(tamperedDir, "loader.mjs")).href);
  await assert.rejects(() => tamperedLoader.builtinThemeYaml("light"), /SHA-384 integrity mismatch/);

  console.log("[@sorane/mark] Wasm loader security & signed manifest tests passed.");
} finally {
  rmSync(work, { recursive: true, force: true });
}
