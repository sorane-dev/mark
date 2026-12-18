// SPDX-License-Identifier: MIT OR Apache-2.0

import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
} from "vscode-languageclient/node";
import { SoranePreviewPanel } from "./preview";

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

async function startClient(context: vscode.ExtensionContext): Promise<void> {
  const config = vscode.workspace.getConfiguration("soraneMark");
  const serverPath = config.get<string>("serverPath", "sorane-lsp");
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
