// SPDX-License-Identifier: MIT OR Apache-2.0

import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
} from "vscode-languageclient/node";
import { SoranePreviewPanel } from "./preview";
import {
  RELEASES_URL,
  downloadServerBinary,
  findExistingServerBinary,
  resolvePlatformTarget,
} from "./server";

let client: LanguageClient | undefined;
let statusItem: vscode.StatusBarItem | undefined;
let outputChannel: vscode.OutputChannel | undefined;

interface ProfileState {
  activeProfile: string | null;
  availableProfiles: string[];
  audience: string | null;
  manualProfile: string | null;
  targets: string[];
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  outputChannel = vscode.window.createOutputChannel("soraneMark");
  statusItem = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Right, 100);
  statusItem.command = "soraneMark.switchProfile";
  context.subscriptions.push(outputChannel, statusItem);

  await startClient(context);

  context.subscriptions.push(
    vscode.commands.registerCommand("soraneMark.openPreviewToSide", () => {
      const editor = vscode.window.activeTextEditor;
      if (client && editor && editor.document.languageId === "markdown") {
        SoranePreviewPanel.createOrShow(client, editor.document, vscode.ViewColumn.Beside);
      }
    }),
    vscode.commands.registerCommand("soraneMark.openPreview", () => {
      const editor = vscode.window.activeTextEditor;
      if (client && editor && editor.document.languageId === "markdown") {
        SoranePreviewPanel.createOrShow(client, editor.document, vscode.ViewColumn.Active);
      }
    }),
    vscode.commands.registerCommand("soraneMark.switchProfile", async () => {
      if (!client) {
        return;
      }
      const state = await client.sendRequest<ProfileState>("sorane/listProfiles", {});
      const items: Array<vscode.QuickPickItem & { patch: Record<string, unknown> }> = [
        {
          label: "Default (workspace config)",
          description: state.activeProfile ?? "active",
          patch: { profile: null, audience: null, targets: [] },
        },
        ...state.availableProfiles.map((name) => ({
          label: `Profile: ${name}`,
          description: state.activeProfile === name ? "active" : undefined,
          patch: { profile: name },
        })),
        {
          label: "Audience: external",
          patch: { audience: "external" },
        },
        {
          label: "Audience: internal",
          patch: { audience: "internal" },
        },
      ];
      const picked = await vscode.window.showQuickPick(items, {
        placeHolder: "Select soraneMark edition or profile",
      });
      if (!picked) {
        return;
      }
      const next = await client.sendRequest<ProfileState>("sorane/setProfile", picked.patch);
      updateStatusBar(next);
      SoranePreviewPanel.refreshIfOpen(client);
    }),
    vscode.commands.registerCommand("soraneMark.fixAll", async () => {
      const editor = vscode.window.activeTextEditor;
      if (!client || !editor) {
        return;
      }
      const res = await client.sendRequest<{
        applied: number;
        edit?: { changes?: Record<string, Array<{ range: vscode.Range; newText: string }>> };
      }>("workspace/executeCommand", {
        command: "sorane.fixAll",
        arguments: [editor.document.uri.toString()],
      });
      if (res.applied > 0 && res.edit?.changes) {
        const wsEdit = new vscode.WorkspaceEdit();
        for (const [uriStr, edits] of Object.entries(res.edit.changes)) {
          const uri = vscode.Uri.parse(uriStr);
          for (const e of edits) {
            wsEdit.replace(uri, e.range, e.newText);
          }
        }
        await vscode.workspace.applyEdit(wsEdit);
        void vscode.window.showInformationMessage(`soraneMark: applied ${res.applied} fix(es).`);
      } else {
        void vscode.window.showInformationMessage("soraneMark: no auto-fixable issues found.");
      }
    }),
    vscode.commands.registerCommand("soraneMark.verifyDecisions", async (uriArg?: string) => {
      if (!client || !outputChannel) {
        return;
      }
      const uri = uriArg ?? vscode.window.activeTextEditor?.document.uri.toString();
      if (!uri) {
        return;
      }
      const report = await client.sendRequest<unknown>("workspace/executeCommand", {
        command: "sorane.verifyDecisions",
        arguments: [uri],
      });
      outputChannel.clear();
      outputChannel.appendLine(JSON.stringify(report, null, 2));
      outputChannel.show(true);
    }),
    vscode.commands.registerCommand("soraneMark.showSpecGraph", async () => {
      if (!client) {
        return;
      }
      const res = await client.sendRequest<{ format: string; content?: string; error?: string }>(
        "sorane/specGraph",
        { format: "svg" }
      );
      if (res.error || !res.content) {
        void vscode.window.showErrorMessage(`soraneMark spec graph error: ${res.error ?? "empty"}`);
        return;
      }
      const panel = vscode.window.createWebviewPanel(
        "soraneSpecGraph",
        "soraneMark Spec Graph",
        vscode.ViewColumn.Beside,
        { enableScripts: false }
      );
      panel.webview.html = `<!DOCTYPE html><html><body style="margin:0;padding:1rem;background:#fff;">${res.content}</body></html>`;
    }),
    vscode.commands.registerCommand("soraneMark.installServer", async () => {
      const installed = await installServerWithProgress(context);
      if (installed) {
        await stopClient();
        await startClient(context, installed);
      }
    }),
    vscode.commands.registerCommand("soraneMark.restartServer", async () => {
      await stopClient();
      await startClient(context);
    }),
    vscode.commands.registerCommand(
      "sorane.showReferences",
      async (uriStr: string, position: { line: number; character: number }) => {
        if (!client) {
          return;
        }
        const uri = vscode.Uri.parse(uriStr);
        const pos = new vscode.Position(position.line, position.character);
        const locs = await client.sendRequest<Array<{ uri: string; range: vscode.Range }>>(
          "textDocument/references",
          {
            textDocument: { uri: uriStr },
            position,
            context: { includeDeclaration: false },
          }
        );
        const vsLocs = (locs ?? []).map(
          (l) => new vscode.Location(vscode.Uri.parse(l.uri), l.range)
        );
        await vscode.commands.executeCommand("editor.action.showReferences", uri, pos, vsLocs);
      }
    ),
    vscode.workspace.onDidChangeTextDocument((event) => {
      if (client && event.document.languageId === "markdown") {
        SoranePreviewPanel.refreshIfOpen(client, event.document.uri);
      }
    }),
    vscode.window.onDidChangeActiveTextEditor((editor) => {
      if (client && editor && editor.document.languageId === "markdown") {
        SoranePreviewPanel.setActiveDocument(client, editor.document);
      }
    }),
    vscode.window.onDidChangeTextEditorVisibleRanges((event) => {
      if (event.textEditor.document.languageId === "markdown") {
        SoranePreviewPanel.syncEditorScroll(event.textEditor);
      }
    }),
    vscode.window.onDidChangeTextEditorSelection((event) => {
      if (event.textEditor.document.languageId === "markdown") {
        SoranePreviewPanel.syncEditorScroll(event.textEditor);
      }
    })
  );
}

async function installServerWithProgress(
  context: vscode.ExtensionContext,
): Promise<string | null> {
  const version = String(context.extension.packageJSON?.version ?? "1.4.0");
  try {
    const binary = await vscode.window.withProgress(
      {
        location: vscode.ProgressLocation.Notification,
        title: "soraneMark: Downloading sorane-lsp from GitHub Releases...",
        cancellable: false,
      },
      async () =>
        downloadServerBinary(
          context.globalStorageUri.fsPath,
          version,
          (line) => outputChannel?.appendLine(line),
        ),
    );
    void vscode.window.showInformationMessage(`soraneMark: installed sorane-lsp at ${binary}`);
    return binary;
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    outputChannel?.appendLine(`Download failed: ${message}`);
    const choice = await vscode.window.showErrorMessage(
      `soraneMark: failed to download sorane-lsp (${message}).`,
      "Open Releases Page",
      "Configure Path",
    );
    if (choice === "Open Releases Page") {
      await vscode.env.openExternal(vscode.Uri.parse(`${RELEASES_URL}/latest`));
    } else if (choice === "Configure Path") {
      await vscode.commands.executeCommand("workbench.action.openSettings", "soraneMark.serverPath");
    }
    return null;
  }
}

async function startClient(
  context: vscode.ExtensionContext,
  overrideServerPath?: string,
): Promise<void> {
  const config = vscode.workspace.getConfiguration("soraneMark");
  const configuredPath = config.get<string>("serverPath", "sorane-lsp");
  const extensionVersion = String(context.extension.packageJSON?.version ?? "1.4.0");

  let serverPath = overrideServerPath
    ?? findExistingServerBinary(configuredPath, context.globalStorageUri.fsPath, extensionVersion);
  if (!serverPath) {
    const canDownload = resolvePlatformTarget() !== null;
    const actions = canDownload
      ? ["Download from GitHub Releases", "Open Releases Page", "Configure Path"]
      : ["Open Releases Page", "Configure Path"];
    const picked = await vscode.window.showWarningMessage(
      `soraneMark: could not find "${configuredPath}" on PATH.`,
      ...actions,
    );
    if (picked === "Download from GitHub Releases") {
      serverPath = await installServerWithProgress(context);
    } else if (picked === "Open Releases Page") {
      await vscode.env.openExternal(vscode.Uri.parse(`${RELEASES_URL}/latest`));
    } else if (picked === "Configure Path") {
      await vscode.commands.executeCommand("workbench.action.openSettings", "soraneMark.serverPath");
    }
    if (!serverPath) {
      return;
    }
  }

  const args: string[] = [];
  const configPath = config.get<string>("configPath", "").trim();
  const profile = config.get<string>("profile", "").trim();
  const lintProfile = config.get<string | null>("lint.profile", null);

  if (configPath) {
    args.push("--config", configPath);
  }
  if (profile) {
    args.push("--profile", profile);
  }
  if (lintProfile) {
    args.push("--lint-profile", lintProfile);
  }

  const serverOptions: ServerOptions = {
    command: serverPath,
    args,
  };

  const mdWatcher = vscode.workspace.createFileSystemWatcher("**/*.{md,markdown}");
  const cfgWatcher = vscode.workspace.createFileSystemWatcher("**/{,.}sorane-mark.toml");
  context.subscriptions.push(mdWatcher, cfgWatcher);

  const clientOptions: LanguageClientOptions = {
    documentSelector: [{ scheme: "file", language: "markdown" }],
    synchronize: {
      configurationSection: "soraneMark",
      fileEvents: [mdWatcher, cfgWatcher],
    },
    initializationOptions: {
      options: {
        audience: config.get<string | null>("audience", null),
        manual_profile: config.get<string | null>("manualProfile", null),
        targets: config.get<string[]>("targets", []),
      },
      lint: {
        profile: lintProfile,
      },
    },
  };

  client = new LanguageClient("sorane-lsp", "soraneMark Language Server", serverOptions, clientOptions);
  await client.start();

  try {
    const state = await client.sendRequest<ProfileState>("sorane/listProfiles", {});
    updateStatusBar(state);
  } catch {
    updateStatusBar({
      activeProfile: null,
      availableProfiles: [],
      audience: null,
      manualProfile: null,
      targets: [],
    });
  }
}

function updateStatusBar(state: ProfileState): void {
  if (!statusItem) {
    return;
  }
  const parts: string[] = [];
  if (state.activeProfile) {
    parts.push(state.activeProfile);
  }
  if (state.audience) {
    parts.push(state.audience);
  }
  if (state.targets.length > 0) {
    parts.push(state.targets.join(","));
  }
  statusItem.text = `$(book) soraneMark${parts.length > 0 ? `: ${parts.join(" · ")}` : ""}`;
  statusItem.tooltip = "Click to switch soraneMark profile / audience";
  statusItem.show();
}

async function stopClient(): Promise<void> {
  if (client) {
    await client.stop();
    client = undefined;
  }
}

export async function deactivate(): Promise<void> {
  await stopClient();
}
