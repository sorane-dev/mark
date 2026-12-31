// SPDX-License-Identifier: MIT OR Apache-2.0

const PRESETS = {
  spec: `---
title: Verifiable API Specification
lang: en
spec-id: SPEC-API-001
status: draft
---

# Verifiable API Specification

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD",
"SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this
document are to be interpreted as described in BCP 14 (RFC 2119, RFC 8174).

\`\`\`mermaid alt="Client to Verifier to Ledger request pipeline"
flowchart LR
    Client --> Verifier --> Ledger
\`\`\`

:::normative
:::requirement{id=REQ-TLS-001 level=MUST since=1.0.0}
All external endpoints MUST require TLS 1.3 and reject plaintext connections.
:::
:::

\`\`\`decision-table id=DT-ACCESS
id: DT-ACCESS
title: Endpoint Access Gate
hit_policy: FIRST
inputs: [role, mfa]
outputs: [decision]
rules:
  - id: R-ADMIN
    when: ["\\"admin\\"", "true"]
    then: [allow]
  - id: R-READER
    when: ["\\"reader\\"", "-"]
    then: [allow]
  - id: R-DEFAULT
    when: ["-", "-"]
    then: [deny]
test_cases:
  - id: TC-1
    inputs: { role: "admin", mfa: true }
    expected: allow
  - id: TC-2
    inputs: { role: "admin", mfa: false }
    expected: deny
\`\`\`
`,
  audience: `---
title: 公開案内・庁内運用 単一ソースサンプル
lang: ja
audience: internal
---

# オンライン申請のご案内 {#top}

市民向け窓口の案内文です。緊急連絡先メモ: [redacted: 庁内直通 03-0000-9999]

:::internal-only
## 庁内オペレーション手順（非公開） {#internal-ops}

このセクションは \`Audience = external\` のとき、HTML・目次・AI Markdown・RAG チャンクから完全に除外されます。
:::
`,
  japanese: `---
title: 日本語組版・表結合サンプル
lang: ja
---

# {電子申請|でんししんせい}ガイド {#guide}

{総務省|そうむしょう}・{デジタル庁|デジタルちょう}標準に配慮した[電子申請]{.index}のサンプルです。[傍注テキストは印刷組版でも保持されます。]{.sidenote}

| 区分 <!-- colspan:2 --> | | 備考 |
| --- | --- | --- |
| 個人 | 法人 | オンライン完結 |
`,
  security: `---
title: Secret Masking & Security Audit Preview
lang: en
---

# Secret Masking by Default

Literal secrets in configuration fences are masked automatically unless \`mask=false\`:

\`\`\`dotenv preview
APP_ENV=production
DATABASE_URL=postgres://admin:super_secret_pw@db.internal:5432/prod
API_TOKEN=sorane_demo_secret_token_1234567890
\`\`\`
`,
};

let api = null;
let activeTab = "preview";
let debounceTimer = null;
let themeSheetEl = null;

const $ = (id) => document.getElementById(id);

function currentOptions() {
  return {
    audience: $("audience-select").value,
    highlight_code: $("highlight-toggle").checked,
  };
}

function setStatus(text) {
  $("status-pill").textContent = text;
}

function applyThemeSheet(css) {
  if (!themeSheetEl) {
    // Using adoptedStyleSheets avoids inline style elements under Strict-CSP.
    themeSheetEl = new CSSStyleSheet();
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, themeSheetEl];
  }
  themeSheetEl.replaceSync(css || "");
}

async function refresh() {
  if (!api) return;
  const source = $("source-input").value;
  const opts = currentOptions();
  const themeName = $("theme-select").value;
  const lintProfile = $("lint-profile-select").value;
  document.documentElement.dataset.theme = themeName;

  const started = performance.now();
  try {
    if (activeTab === "preview") {
      const themeYaml = await api.builtinThemeYaml(themeName);
      const doc = themeYaml
        ? await api.renderThemed(source, themeYaml, undefined, opts)
        : await api.render(source, opts);
      applyThemeSheet(doc.stylesheet?.css ?? "");
      const surface = $("preview-surface");
      surface.className = `tab-panel active ${doc.stylesheet?.class_name ?? ""}`.trim();
      surface.innerHTML = doc.html;
      $("preview-surface").hidden = false;
      $("json-surface").hidden = true;
    } else {
      let output;
      if (activeTab === "lint") {
        const lintOpts = lintProfile ? { profile: lintProfile } : undefined;
        output = JSON.stringify(await api.lint(source, opts, lintOpts), null, 2);
      } else if (activeTab === "specs") {
        output = JSON.stringify(await api.extractSpecs(source, opts), null, 2);
      } else if (activeTab === "decisions") {
        output = JSON.stringify(await api.verifyDecisionTables(source, opts), null, 2);
      } else if (activeTab === "ai") {
        const exported = await api.exportAiMarkdown(source, opts);
        output = exported.markdown;
      } else if (activeTab === "chunks") {
        output = JSON.stringify(
          await api.chunks(source, opts, {
            max_chars: 600,
            repeat_table_headers: true,
            attach_referenced_footnotes: true,
            expand_structured_fences: true,
          }),
          null,
          2,
        );
      }
      $("preview-surface").hidden = true;
      $("json-surface").hidden = false;
      $("json-surface").textContent = output ?? "";
    }
    const elapsed = (performance.now() - started).toFixed(1);
    setStatus(`Rendered in ${elapsed} ms (${opts.audience})`);
  } catch (err) {
    $("preview-surface").hidden = true;
    $("json-surface").hidden = false;
    $("json-surface").textContent = `Error: ${err?.message ?? String(err)}`;
    setStatus("Error");
  }
}

function scheduleRefresh() {
  clearTimeout(debounceTimer);
  debounceTimer = setTimeout(refresh, 120);
}

async function boot() {
  $("source-input").value = PRESETS.spec;

  $("preset-select").addEventListener("change", (ev) => {
    const key = ev.target.value;
    if (PRESETS[key]) {
      $("source-input").value = PRESETS[key];
      refresh();
    }
  });
  for (const id of ["audience-select", "theme-select", "lint-profile-select", "highlight-toggle"]) {
    $(id).addEventListener("change", refresh);
  }
  $("source-input").addEventListener("input", scheduleRefresh);

  for (const button of document.querySelectorAll(".tab")) {
    button.addEventListener("click", () => {
      activeTab = button.dataset.tab;
      for (const tab of document.querySelectorAll(".tab")) {
        const isActive = tab === button;
        tab.classList.toggle("active", isActive);
        tab.setAttribute("aria-selected", String(isActive));
      }
      refresh();
    });
  }

  try {
    api = await import("./dist/loader.mjs");
    setStatus("Wasm ready");
    await refresh();
  } catch (err) {
    setStatus("Wasm bundle missing — run wasm/build.sh playground/dist");
    $("preview-surface").hidden = true;
    $("json-surface").hidden = false;
    $("json-surface").textContent =
      `Could not load ./dist/loader.mjs.\n\nBuild the split Wasm package into playground/dist first:\n  ./wasm/build.sh playground/dist\n\nDetails: ${err?.message ?? String(err)}`;
  }
}

boot();
