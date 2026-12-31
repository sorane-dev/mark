// SPDX-License-Identifier: MIT OR Apache-2.0

import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");

function readUtf8(relPath) {
  return readFileSync(resolve(root, relPath), "utf8");
}

function readTomlPackageVersion(relPath) {
  const content = readUtf8(relPath);
  const match = /^\s*version\s*=\s*"([^"]+)"/m.exec(content);
  assert.ok(match, `${relPath} must declare a version`);
  return match[1];
}

// 1. Version parity across crate, action, Python bindings, and editor extensions
const crateVersion = readTomlPackageVersion("Cargo.toml");
const vscodePkg = JSON.parse(readUtf8("editors/vscode/package.json"));
const zedCargoVersion = readTomlPackageVersion("editors/zed/Cargo.toml");
const zedExtVersion = readTomlPackageVersion("editors/zed/extension.toml");
const pyProjectVersion = readTomlPackageVersion("bindings/python/pyproject.toml");
const pyCargoVersion = readTomlPackageVersion("bindings/python/Cargo.toml");
const actionYml = readUtf8("action.yml");
const actionVersionMatch = /version:\s*\n(?:\s+[^\n]+\n)*?\s+default:\s*"([^"]+)"/m.exec(actionYml);
assert.ok(actionVersionMatch, "action.yml must declare inputs.version.default");
const actionVersion = actionVersionMatch[1];

assert.equal(
  vscodePkg.version,
  crateVersion,
  `editors/vscode/package.json version (${vscodePkg.version}) must match Cargo.toml (${crateVersion})`,
);
assert.equal(
  zedCargoVersion,
  crateVersion,
  `editors/zed/Cargo.toml version (${zedCargoVersion}) must match Cargo.toml (${crateVersion})`,
);
assert.equal(
  zedExtVersion,
  crateVersion,
  `editors/zed/extension.toml version (${zedExtVersion}) must match Cargo.toml (${crateVersion})`,
);
assert.equal(
  pyProjectVersion,
  crateVersion,
  `bindings/python/pyproject.toml version (${pyProjectVersion}) must match Cargo.toml (${crateVersion})`,
);
assert.equal(
  pyCargoVersion,
  crateVersion,
  `bindings/python/Cargo.toml version (${pyCargoVersion}) must match Cargo.toml (${crateVersion})`,
);
assert.equal(
  actionVersion,
  crateVersion,
  `action.yml inputs.version.default (${actionVersion}) must match Cargo.toml (${crateVersion})`,
);

// 2. VS Code bundled JSON schemas match canonical schemas/
for (const file of [
  "options.schema.json",
  "lint.schema.json",
  "sorane-mark.toml.schema.json",
  "spec-suite.toml.schema.json",
]) {
  const canonical = readUtf8(`schemas/${file}`);
  const bundled = readUtf8(`editors/vscode/schemas/${file}`);
  assert.equal(
    bundled,
    canonical,
    `editors/vscode/schemas/${file} drifted from schemas/${file}`,
  );
}

// 3. VS Code manifest, grammar, and packaging hygiene
const grammar = JSON.parse(readUtf8("editors/vscode/syntaxes/sorane-mark.tmLanguage.json"));
assert.equal(grammar.scopeName, "markdown.sorane-mark.injection");
assert.ok(existsSync(resolve(root, "editors/vscode/.vscodeignore")), "editors/vscode/.vscodeignore must exist");

const lintEnum = vscodePkg.contributes.configuration.properties["soraneMark.lint.profile"].enum;
assert.ok(lintEnum.includes("standards"), "VS Code lint.profile enum must include standards");

const commands = new Set(vscodePkg.contributes.commands.map((c) => c.command));
assert.ok(
  commands.has("soraneMark.installServer"),
  "VS Code package.json must contribute soraneMark.installServer command",
);

const serverTs = readUtf8("editors/vscode/src/server.ts");
for (const target of [
  "x86_64-unknown-linux-gnu",
  "aarch64-unknown-linux-gnu",
  "aarch64-apple-darwin",
  "x86_64-apple-darwin",
  "x86_64-pc-windows-msvc",
]) {
  assert.ok(serverTs.includes(target), `editors/vscode/src/server.ts must support ${target}`);
}
assert.ok(
  serverTs.includes("SHA256SUMS.txt"),
  "editors/vscode/src/server.ts must verify SHA256SUMS.txt when downloading sorane-lsp",
);

// 4. Release workflow packages VS Code extension and runs editor sync checks
const releaseYml = readUtf8(".github/workflows/release.yml");
assert.ok(releaseYml.includes("build-vscode:"), "release.yml must include build-vscode job");
assert.ok(releaseYml.includes(".vsix"), "release.yml must package .vsix archive");
assert.ok(
  releaseYml.includes("scripts/check-editor-extensions.mjs"),
  "release.yml must verify editor extension sync",
);

console.log(`editor-extensions check passed (v${crateVersion})`);
