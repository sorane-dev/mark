// SPDX-License-Identifier: MIT OR Apache-2.0

import * as crypto from "crypto";
import * as vscode from "vscode";
import { LanguageClient } from "vscode-languageclient/node";

interface RenderPreviewResult {
  html: string;
  baseCss: string;
  themeCss: string;
  title: string;
  availableTargets: string[];
  diagnostics: Array<{ kind: string; offset: number; message?: string }>;
  activeProfile: string | null;
  activeAudience: string | null;
  activeTargets: string[];
  error?: string;
}

export class SoranePreviewPanel {
  private static current: SoranePreviewPanel | undefined;

  private readonly panel: vscode.WebviewPanel;
  private readonly disposables: vscode.Disposable[] = [];
  private documentUri: vscode.Uri;
  private renderTimer: NodeJS.Timeout | undefined;
  private lastScrollLine = -1;

  static createOrShow(
    client: LanguageClient,
    doc: vscode.TextDocument,
    column: vscode.ViewColumn
  ): SoranePreviewPanel {
    if (SoranePreviewPanel.current) {
      SoranePreviewPanel.current.documentUri = doc.uri;
      SoranePreviewPanel.current.panel.reveal(column);
      SoranePreviewPanel.current.scheduleRender(client);
      return SoranePreviewPanel.current;
    }

    const panel = vscode.window.createWebviewPanel(
      "soraneMarkPreview",
      `Preview: ${doc.fileName.split(/[\\/]/).pop() ?? "Document"}`,
      column,
      {
        enableScripts: true,
        retainContextWhenHidden: true,
      }
    );
    SoranePreviewPanel.current = new SoranePreviewPanel(panel, client, doc.uri);
    return SoranePreviewPanel.current;
  }

  static refreshIfOpen(client: LanguageClient, uri?: vscode.Uri): void {
    const inst = SoranePreviewPanel.current;
    if (!inst) {
      return;
    }
    if (uri && uri.toString() !== inst.documentUri.toString()) {
      return;
    }
    inst.scheduleRender(client);
  }

  static setActiveDocument(client: LanguageClient, doc: vscode.TextDocument): void {
    const inst = SoranePreviewPanel.current;
    if (!inst) {
      return;
    }
    if (doc.uri.toString() !== inst.documentUri.toString()) {
      inst.documentUri = doc.uri;
      inst.scheduleRender(client);
    }
  }

  static syncEditorScroll(editor: vscode.TextEditor): void {
    const inst = SoranePreviewPanel.current;
    if (!inst) {
      return;
    }
    if (editor.document.uri.toString() !== inst.documentUri.toString()) {
      return;
    }
    const config = vscode.workspace.getConfiguration("soraneMark");
    if (!config.get<boolean>("preview.scrollSync", true)) {
      return;
    }
    const visible = editor.visibleRanges[0];
    const line = (visible ? visible.start.line : editor.selection.active.line) + 1;
    if (line === inst.lastScrollLine) {
      return;
    }
    inst.lastScrollLine = line;
    void inst.panel.webview.postMessage({ type: "scroll", line });
  }

  private constructor(
    panel: vscode.WebviewPanel,
    private readonly client: LanguageClient,
    documentUri: vscode.Uri
  ) {
    this.panel = panel;
    this.documentUri = documentUri;

    this.panel.onDidDispose(() => this.dispose(), null, this.disposables);
    this.panel.webview.onDidReceiveMessage(
      async (msg: { type?: string; line?: number }) => {
        if (msg?.type === "revealLine" && typeof msg.line === "number" && msg.line >= 1) {
          const lineIdx = msg.line - 1;
          const doc = await vscode.workspace.openTextDocument(this.documentUri);
          const editor = await vscode.window.showTextDocument(
            doc,
            vscode.ViewColumn.One,
            false
          );
          const pos = new vscode.Position(Math.min(lineIdx, doc.lineCount - 1), 0);
          editor.selection = new vscode.Selection(pos, pos);
          editor.revealRange(new vscode.Range(pos, pos), vscode.TextEditorRevealType.InCenter);
        }
      },
      null,
      this.disposables
    );

    this.scheduleRender(client);
  }

  private scheduleRender(client: LanguageClient): void {
    if (this.renderTimer) {
      clearTimeout(this.renderTimer);
    }
    this.renderTimer = setTimeout(() => {
      void this.renderNow(client);
    }, 150);
  }

  private async renderNow(client: LanguageClient): Promise<void> {
    const config = vscode.workspace.getConfiguration("soraneMark");
    const theme = config.get<string>("preview.theme", "auto");
    const highlight = config.get<boolean>("preview.highlight", true);
    const audience = config.get<string | null>("audience", null);
    const manualProfile = config.get<string | null>("manualProfile", null);
    const targets = config.get<string[]>("targets", []);

    try {
      const result = await client.sendRequest<RenderPreviewResult>("sorane/renderPreview", {
        textDocument: { uri: this.documentUri.toString() },
        theme,
        highlight,
        emitSourceLines: true,
        audience,
        manualProfile,
        targets,
      });
      if (result.error) {
        this.panel.webview.html = this.errorHtml(result.error);
        return;
      }
      this.panel.title = `Preview: ${result.title}`;
      this.panel.webview.html = this.buildWebviewHtml(result);
    } catch (err) {
      this.panel.webview.html = this.errorHtml(String(err));
    }
  }

  private buildWebviewHtml(res: RenderPreviewResult): string {
    const nonce = crypto.randomBytes(16).toString("hex");
    const csp = [
      "default-src 'none'",
      `script-src 'nonce-${nonce}'`,
      "style-src 'unsafe-inline'",
      "img-src data:",
    ].join("; ");
    const diagBanner =
      res.diagnostics.length > 0
        ? `<div class="sorane-diag-bar">${res.diagnostics.length} diagnostic(s)</div>`
        : "";

    return `<!DOCTYPE html>
<html lang="ja">
<head>
  <meta charset="utf-8">
  <meta http-equiv="Content-Security-Policy" content="${csp}">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>${escapeHtml(res.title)}</title>
  <style>
    body { margin: 0; padding: 1.5rem 2rem; font: 16px/1.75 system-ui, sans-serif; }
    .sorane-diag-bar { font-size: 12px; padding: .35rem .65rem; margin-bottom: 1rem; border-radius: .35rem; background: rgba(245, 158, 11, .16); }
    [data-source-line] { cursor: pointer; }
    .sorane-sync-highlight { outline: 2px solid #00675d; outline-offset: 4px; border-radius: .2rem; }
    ${res.baseCss}
    ${res.themeCss}
  </style>
</head>
<body>
  ${diagBanner}
  <main id="sorane-preview-root">${res.html}</main>
  <script nonce="${nonce}">
    const vscode = acquireVsCodeApi();
    const root = document.getElementById("sorane-preview-root");
    let timer = 0;

    function scrollToLine(line) {
      const nodes = root.querySelectorAll("[data-source-line]");
      let best = null;
      let bestLine = -1;
      for (const el of nodes) {
        const n = Number.parseInt(el.dataset.sourceLine, 10);
        if (Number.isFinite(n) && n <= line && n >= bestLine) {
          best = el;
          bestLine = n;
        }
      }
      if (!best) return;
      for (const prev of root.querySelectorAll(".sorane-sync-highlight")) {
        prev.classList.remove("sorane-sync-highlight");
      }
      best.scrollIntoView({ behavior: "smooth", block: "center" });
      best.classList.add("sorane-sync-highlight");
      clearTimeout(timer);
      timer = setTimeout(() => best.classList.remove("sorane-sync-highlight"), 900);
    }

    window.addEventListener("message", (event) => {
      const msg = event.data;
      if (msg && msg.type === "scroll" && typeof msg.line === "number") {
        scrollToLine(msg.line);
      }
    });

    root.addEventListener("click", (event) => {
      const target = event.target instanceof Element ? event.target.closest("[data-source-line]") : null;
      if (!target) return;
      const line = Number.parseInt(target.getAttribute("data-source-line") || "", 10);
      if (Number.isFinite(line) && line >= 1) {
        vscode.postMessage({ type: "revealLine", line });
      }
    });
  </script>
</body>
</html>`;
  }

  private errorHtml(message: string): string {
    return `<!DOCTYPE html><html><body><pre>${escapeHtml(message)}</pre></body></html>`;
  }

  private dispose(): void {
    if (this.renderTimer) {
      clearTimeout(this.renderTimer);
    }
    SoranePreviewPanel.current = undefined;
    while (this.disposables.length > 0) {
      this.disposables.pop()?.dispose();
    }
  }
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}
