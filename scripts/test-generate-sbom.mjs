#!/usr/bin/env node
// SPDX-License-Identifier: MIT OR Apache-2.0
// Verifies package-scoped CycloneDX 1.6 SBOM generation and dependency graph integrity.

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const repoRoot = resolve(new URL("..", import.meta.url).pathname);
const sbomScript = join(repoRoot, "scripts/generate-sbom.mjs");

function assertGraphConsistent(sbom) {
  assert.equal(sbom.bomFormat, "CycloneDX");
  assert.equal(sbom.specVersion, "1.6");
  const knownRefs = new Set([
    sbom.metadata.component["bom-ref"],
    ...sbom.components.map((c) => c["bom-ref"]),
  ]);
  for (const dep of sbom.dependencies) {
    assert.ok(knownRefs.has(dep.ref), `dependency ref missing from components: ${dep.ref}`);
    for (const target of dep.dependsOn) {
      assert.ok(knownRefs.has(target), `dependsOn target missing from components: ${target}`);
    }
  }
}

const workDir = await mkdtemp(join(tmpdir(), "sorane-sbom-test-"));
try {
  // 1. Default invocation targets sorane-mark and excludes sorane-typeset.
  const markOut = join(workDir, "sorane-mark.cdx.json");
  execFileSync(process.execPath, [sbomScript, markOut], { stdio: "pipe" });
  const markSbom = JSON.parse(await readFile(markOut, "utf8"));
  assertGraphConsistent(markSbom);
  assert.equal(markSbom.metadata.component.name, "sorane-mark");
  const markNames = new Set(markSbom.components.map((c) => c.name));
  assert.ok(markNames.has("pulldown-cmark"), "sorane-mark SBOM must include pulldown-cmark");
  assert.ok(!markNames.has("sorane-typeset"), "sorane-mark SBOM must not include sorane-typeset");
  assert.ok(!markNames.has("sorane-gov-xml"), "sorane-mark SBOM must not include sorane-gov-xml");

  // 2. sorane-typeset default SBOM must be rooted at sorane-typeset and exclude sorane-mark.
  const typesetOut = join(workDir, "sorane-typeset.cdx.json");
  execFileSync(
    process.execPath,
    [sbomScript, "--package", "sorane-typeset", typesetOut],
    { stdio: "pipe" },
  );
  const typesetSbom = JSON.parse(await readFile(typesetOut, "utf8"));
  assertGraphConsistent(typesetSbom);
  assert.equal(typesetSbom.metadata.component.name, "sorane-typeset");
  const typesetNames = new Set(typesetSbom.components.map((c) => c.name));
  assert.ok(typesetNames.has("krilla"), "sorane-typeset SBOM must include krilla");
  assert.ok(!typesetNames.has("sorane-mark"), "sorane-typeset default SBOM must not include sorane-mark");
  assert.ok(!typesetNames.has("sorane-gov-xml"), "sorane-typeset default SBOM must not include dev-dep sorane-gov-xml");

  // 3. Reject unknown package names cleanly.
  assert.throws(() => {
    execFileSync(process.execPath, [sbomScript, "--package", "nonexistent-crate", join(workDir, "err.json")], {
      stdio: "pipe",
    });
  });

  console.log(
    `SBOM self-test passed (mark=${markSbom.components.length + 1}, typeset=${typesetSbom.components.length + 1} components).`,
  );
} finally {
  await rm(workDir, { recursive: true, force: true });
}
