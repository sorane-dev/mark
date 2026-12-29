// SPDX-License-Identifier: MIT OR Apache-2.0

import * as crypto from "node:crypto";
import { execFile } from "node:child_process";
import * as fs from "node:fs";
import * as fsp from "node:fs/promises";
import * as path from "node:path";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);

export const GITHUB_REPO = "sorane-dev/mark";
export const RELEASES_URL = `https://github.com/${GITHUB_REPO}/releases`;

export interface PlatformTarget {
  target: string;
  ext: "tar.gz" | "zip";
  exeSuffix: "" | ".exe";
}

export function resolvePlatformTarget(
  platform: NodeJS.Platform = process.platform,
  arch: string = process.arch,
): PlatformTarget | null {
  if (platform === "linux" && arch === "x64") {
    return { target: "x86_64-unknown-linux-gnu", ext: "tar.gz", exeSuffix: "" };
  }
  if (platform === "linux" && arch === "arm64") {
    return { target: "aarch64-unknown-linux-gnu", ext: "tar.gz", exeSuffix: "" };
  }
  if (platform === "darwin" && arch === "arm64") {
    return { target: "aarch64-apple-darwin", ext: "tar.gz", exeSuffix: "" };
  }
  if (platform === "darwin" && arch === "x64") {
    return { target: "x86_64-apple-darwin", ext: "tar.gz", exeSuffix: "" };
  }
  if (platform === "win32" && arch === "x64") {
    return { target: "x86_64-pc-windows-msvc", ext: "zip", exeSuffix: ".exe" };
  }
  return null;
}

export function releaseAssetName(version: string, target: PlatformTarget): string {
  const clean = version.replace(/^v/, "");
  return `sorane-mark-${clean}-${target.target}.${target.ext}`;
}

export function cachedBinaryPath(
  storageDir: string,
  version: string,
  target: PlatformTarget,
): string {
  const clean = version.replace(/^v/, "");
  return path.join(
    storageDir,
    "server",
    `sorane-mark-${clean}-${target.target}`,
    `sorane-lsp${target.exeSuffix}`,
  );
}

export function findExecutableOnPath(
  command: string,
  env: NodeJS.ProcessEnv = process.env,
  platform: NodeJS.Platform = process.platform,
): string | null {
  if (!command) {
    return null;
  }
  if (command.includes(path.sep) || command.includes("/")) {
    return isExecutableFile(command, platform) ? command : null;
  }
  const pathEnv = env.PATH ?? env.Path ?? "";
  const dirs = pathEnv.split(path.delimiter).filter(Boolean);
  const exts = platform === "win32"
    ? (env.PATHEXT ?? ".EXE;.CMD;.BAT").split(";").filter(Boolean)
    : [""];
  const hasExt = platform === "win32" && path.extname(command) !== "";

  for (const dir of dirs) {
    const candidates = hasExt ? [command] : exts.map((ext) => `${command}${ext}`);
    for (const name of candidates) {
      const candidate = path.join(dir, name);
      if (isExecutableFile(candidate, platform)) {
        return candidate;
      }
    }
  }
  return null;
}

function isExecutableFile(filePath: string, platform: NodeJS.Platform): boolean {
  try {
    const stat = fs.statSync(filePath);
    if (!stat.isFile()) {
      return false;
    }
    if (platform !== "win32") {
      fs.accessSync(filePath, fs.constants.X_OK);
    }
    return true;
  } catch {
    return false;
  }
}

export function parseSha256Sums(text: string): Map<string, string> {
  const sums = new Map<string, string>();
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line || line.startsWith("#")) {
      continue;
    }
    const match = /^([0-9a-fA-F]{64})\s+\*?(.+)$/.exec(line);
    if (match) {
      sums.set(match[2].trim(), match[1].toLowerCase());
    }
  }
  return sums;
}

export function findExistingServerBinary(
  configuredPath: string,
  storageDir: string,
  extensionVersion: string,
  platform: NodeJS.Platform = process.platform,
  arch: string = process.arch,
): string | null {
  const trimmed = configuredPath.trim() || "sorane-lsp";
  const onPath = findExecutableOnPath(trimmed, process.env, platform);
  if (onPath) {
    return onPath;
  }
  if (trimmed !== "sorane-lsp" && trimmed !== "sorane-lsp.exe") {
    return null;
  }
  const target = resolvePlatformTarget(platform, arch);
  if (!target) {
    return null;
  }
  const cached = cachedBinaryPath(storageDir, extensionVersion, target);
  if (isExecutableFile(cached, platform)) {
    return cached;
  }
  const serverRoot = path.join(storageDir, "server");
  try {
    const entries = fs.readdirSync(serverRoot, { withFileTypes: true });
    for (const entry of entries) {
      if (entry.isDirectory() && entry.name.endsWith(`-${target.target}`)) {
        const candidate = path.join(serverRoot, entry.name, `sorane-lsp${target.exeSuffix}`);
        if (isExecutableFile(candidate, platform)) {
          return candidate;
        }
      }
    }
  } catch {
    // Cache directory does not exist yet.
  }
  return null;
}

interface ResolvedRelease {
  version: string;
  assetName: string;
  assetUrl: string;
  checksumsUrl: string;
}

async function resolveReleaseAsset(
  preferredVersion: string,
  target: PlatformTarget,
): Promise<ResolvedRelease> {
  const clean = preferredVersion.replace(/^v/, "");
  const preferredTag = `v${clean}`;
  const preferredAsset = releaseAssetName(clean, target);
  const preferredChecksumsUrl =
    `https://github.com/${GITHUB_REPO}/releases/download/${preferredTag}/SHA256SUMS.txt`;

  const headRes = await fetch(preferredChecksumsUrl, { method: "HEAD", redirect: "follow" });
  if (headRes.ok) {
    return {
      version: clean,
      assetName: preferredAsset,
      assetUrl: `https://github.com/${GITHUB_REPO}/releases/download/${preferredTag}/${preferredAsset}`,
      checksumsUrl: preferredChecksumsUrl,
    };
  }

  const apiRes = await fetch(`https://api.github.com/repos/${GITHUB_REPO}/releases/latest`, {
    headers: { Accept: "application/vnd.github+json", "User-Agent": "sorane-mark-vscode" },
  });
  if (!apiRes.ok) {
    throw new Error(`Failed to query GitHub Releases (HTTP ${apiRes.status})`);
  }
  const release = (await apiRes.json()) as {
    tag_name?: string;
    assets?: Array<{ name: string; browser_download_url: string }>;
  };
  const tag = release.tag_name ?? "";
  const latestVersion = tag.replace(/^v/, "");
  const latestAssetName = releaseAssetName(latestVersion, target);
  const asset = release.assets?.find((a) => a.name === latestAssetName);
  const sums = release.assets?.find((a) => a.name === "SHA256SUMS.txt");
  if (!asset || !sums) {
    throw new Error(`Release ${tag || "latest"} does not contain ${latestAssetName} and SHA256SUMS.txt`);
  }
  return {
    version: latestVersion,
    assetName: latestAssetName,
    assetUrl: asset.browser_download_url,
    checksumsUrl: sums.browser_download_url,
  };
}

export async function downloadServerBinary(
  storageDir: string,
  preferredVersion: string,
  log: (line: string) => void,
  platform: NodeJS.Platform = process.platform,
  arch: string = process.arch,
): Promise<string> {
  const target = resolvePlatformTarget(platform, arch);
  if (!target) {
    throw new Error(`Prebuilt sorane-lsp is not available for ${platform}/${arch}`);
  }
  const resolved = await resolveReleaseAsset(preferredVersion, target);
  const serverRoot = path.join(storageDir, "server");
  await fsp.mkdir(serverRoot, { recursive: true });

  log(`Downloading SHA256SUMS.txt for v${resolved.version}...`);
  const sumsRes = await fetch(resolved.checksumsUrl, { redirect: "follow" });
  if (!sumsRes.ok) {
    throw new Error(`Failed to download SHA256SUMS.txt (HTTP ${sumsRes.status})`);
  }
  const sums = parseSha256Sums(await sumsRes.text());
  const expectedHash = sums.get(resolved.assetName);
  if (!expectedHash) {
    throw new Error(`SHA256SUMS.txt does not include checksum for ${resolved.assetName}`);
  }

  log(`Downloading ${resolved.assetName}...`);
  const assetRes = await fetch(resolved.assetUrl, { redirect: "follow" });
  if (!assetRes.ok) {
    throw new Error(`Failed to download ${resolved.assetName} (HTTP ${assetRes.status})`);
  }
  const bytes = Buffer.from(await assetRes.arrayBuffer());
  const actualHash = crypto.createHash("sha256").update(bytes).digest("hex");
  if (actualHash !== expectedHash) {
    throw new Error(
      `SHA-256 mismatch for ${resolved.assetName}: expected ${expectedHash}, got ${actualHash}`,
    );
  }

  const archivePath = path.join(serverRoot, resolved.assetName);
  await fsp.writeFile(archivePath, bytes);
  try {
    if (target.ext === "tar.gz") {
      await execFileAsync("tar", ["-xzf", archivePath, "-C", serverRoot]);
    } else {
      await execFileAsync("powershell", [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Expand-Archive",
        "-LiteralPath",
        archivePath,
        "-DestinationPath",
        serverRoot,
        "-Force",
      ]);
    }
  } finally {
    await fsp.rm(archivePath, { force: true });
  }

  const binary = cachedBinaryPath(storageDir, resolved.version, target);
  if (platform !== "win32") {
    await fsp.chmod(binary, 0o755);
  }
  if (!isExecutableFile(binary, platform)) {
    throw new Error(`Extracted archive did not produce expected binary at ${binary}`);
  }

  // Prune older cached versions for this platform target.
  const keepDir = `sorane-mark-${resolved.version}-${target.target}`;
  const entries = await fsp.readdir(serverRoot, { withFileTypes: true });
  for (const entry of entries) {
    if (entry.isDirectory() && entry.name.startsWith("sorane-mark-") && entry.name !== keepDir) {
      await fsp.rm(path.join(serverRoot, entry.name), { recursive: true, force: true });
    }
  }

  log(`Installed sorane-lsp v${resolved.version} at ${binary}`);
  return binary;
}
