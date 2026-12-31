// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    ffi::OsString,
    fs,
    path::{Component, Path, PathBuf},
};

use super::io::write_file_atomic_no_symlink;
use crate::cli_support::CliResult;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InitTemplate {
    Spec,
    Book,
    GovDoc,
    Slides,
}

impl InitTemplate {
    pub(super) fn from_name(name: &str) -> Option<Self> {
        match name {
            "spec" | "specification" => Some(Self::Spec),
            "book" | "manual" => Some(Self::Book),
            "gov-doc" | "gov" | "accessible" => Some(Self::GovDoc),
            "slides" | "deck" => Some(Self::Slides),
            _ => None,
        }
    }

    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::Spec => "spec",
            Self::Book => "book",
            Self::GovDoc => "gov-doc",
            Self::Slides => "slides",
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct InitArgs {
    pub(super) template: InitTemplate,
    pub(super) target_dir: PathBuf,
    pub(super) force: bool,
}

struct ScaffoldFile {
    rel_path: &'static str,
    content: &'static str,
}

const VSCODE_EXTENSIONS_JSON: &str = r#"{
  "recommendations": [
    "sorane-dev.sorane-mark"
  ]
}
"#;

const SPEC_FILES: &[ScaffoldFile] = &[
    ScaffoldFile {
        rel_path: "sorane-mark.toml",
        content: r#"# soraneMark project configuration (specification template)
# Schema: https://sorane.dev/schemas/sorane-mark.toml.schema.json

[options]
heading_ids = "docs"
highlight_code = true

[lint]
profile = "standards"
check_fences = true

[llms]
title = "System Specification"
summary = "Normative technical specification authored with soraneMark."

[profiles.public.options]
audience = "external"

[profiles.internal.options]
audience = "internal"
"#,
    },
    ScaffoldFile {
        rel_path: "spec/overview.md",
        content: r#"---
title: Example System Specification
description: Normative requirements, decision logic, and architecture diagrams.
lang: en
spec-id: SPEC-EXAMPLE-001
status: draft
maturity: working-draft
version: "0.1.0"
---

# Example System Specification

## Conformance {#conformance}

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD",
"SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this
document are to be interpreted as described in BCP 14 (RFC 2119, RFC 8174) when,
and only when, they appear in all capitals, as shown here.

## Architecture {#architecture}

```mermaid alt="Request processing flow from client through verifier to storage"
flowchart LR
    Client --> Verifier --> Storage
```

## Requirements {#requirements}

:::normative
:::requirement{id=REQ-AUTH-001 level=MUST since=0.1.0}
All API requests MUST present a valid bearer token verified offline against the
configured trust anchor.
:::

:::requirement{id=REQ-AUDIT-002 level=MUST since=0.1.0}
The verifier MUST emit deterministic audit logs without exposing credential
material.
:::
:::

## Access Policy Decision Table {#access-policy}

```decision-table id=DT-ACCESS-001
id: DT-ACCESS-001
title: API Access Policy
hit_policy: FIRST
inputs: [role, mfa_verified]
outputs: [action]
rules:
  - id: R-ADMIN-MFA
    when: ["\"admin\"", "true"]
    then: [allow]
  - id: R-ADMIN-NO-MFA
    when: ["\"admin\"", "false"]
    then: [deny]
  - id: R-READER
    when: ["\"reader\"", "-"]
    then: [allow]
  - id: R-DEFAULT
    when: ["-", "-"]
    then: [deny]
test_cases:
  - id: TC-ADMIN-OK
    inputs: { role: "admin", mfa_verified: true }
    expected: allow
  - id: TC-ADMIN-DENY
    inputs: { role: "admin", mfa_verified: false }
    expected: deny
```
"#,
    },
    ScaffoldFile {
        rel_path: ".github/workflows/sorane-spec-check.yml",
        content: r#"name: Specification Check

on:
  pull_request:
  push:
    branches: [main]

permissions:
  contents: read
  security-events: write

jobs:
  lint-and-verify:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: sorane-dev/mark@v1
        with:
          mode: lint
          paths: spec/
          lint-profile: standards
          sarif-file: results.sarif
          deny-warnings: "true"
      - uses: github/codeql-action/upload-sarif@v3
        if: always()
        with:
          sarif_file: results.sarif
"#,
    },
    ScaffoldFile {
        rel_path: ".vscode/extensions.json",
        content: VSCODE_EXTENSIONS_JSON,
    },
];

const BOOK_FILES: &[ScaffoldFile] = &[
    ScaffoldFile {
        rel_path: "sorane-mark.toml",
        content: r#"# soraneMark project configuration (single-source book/manual template)
# Schema: https://sorane.dev/schemas/sorane-mark.toml.schema.json

[options]
heading_ids = "docs"
highlight_code = true

[standalone]
page_size = "A5"
print_styles = true
target_counter_pages = true

[publication]
title = "Sample Technical Handbook"
lang = "ja"
toc_depth = 3
heading_numbers = true
heading_number_depth = 3
"#,
    },
    ScaffoldFile {
        rel_path: "book/01-intro.md",
        content: r#"---
title: はじめに
description: 単一ソースから HTML・PDF・AI 向け文書を生成するサンプル章。
lang: ja
---

# はじめに {#intro}

本書は {単一ソース出版|たんいつソースしゅっぱん} の[単一ソース出版]{.index}スターターテンプレートです。
詳細な手順は [執筆ワークフロー](02-workflow.md#workflow) を参照してください。

[本書は `sorane-render` と `sorane-typeset` の連携を想定しています。]{.sidenote}
"#,
    },
    ScaffoldFile {
        rel_path: "book/02-workflow.md",
        content: r#"---
title: 執筆ワークフロー
description: 図表・相互参照・索引を用いた執筆手順。
lang: ja
---

# 執筆ワークフロー {#workflow}

```mermaid alt="Markdown 原稿から Web・PDF・AI 出力へ変換する流れ"
flowchart LR
    MD[Markdown 原稿] --> MARK[sorane-mark]
    MARK --> HTML[HTML / WebPub]
    MARK --> PDF[sorane-typeset PDF]
    MARK --> AI[AI Markdown / llms.txt]
```

## 索引 {#book-index}

:::index
:::
"#,
    },
    ScaffoldFile {
        rel_path: ".vscode/extensions.json",
        content: VSCODE_EXTENSIONS_JSON,
    },
];

const GOV_DOC_FILES: &[ScaffoldFile] = &[
    ScaffoldFile {
        rel_path: "sorane-mark.toml",
        content: r#"# soraneMark project configuration (accessible public/internal document template)
# Schema: https://sorane.dev/schemas/sorane-mark.toml.schema.json

theme = "auto"

[options]
heading_ids = "sites"
audience = "external"

[standalone]
design_system = "dads"

[lint]
profile = "gov-accessible"
check_fences = true

[chunks]
max_chars = 1200
repeat_table_headers = true
attach_referenced_footnotes = true
expand_structured_fences = true

[profiles.public.options]
audience = "external"

[profiles.internal.options]
audience = "internal"
"#,
    },
    ScaffoldFile {
        rel_path: "docs/guide.md",
        content: r#"---
title: オンライン申請手続のご案内
description: 公開版と庁内運用メモを単一ソースで安全に管理するテンプレート。
lang: ja
---

# オンライン申請手続のご案内 {#top}

本ページでは、{電子申請|でんししんせい}の手順を案内します。

## 手続の流れ {#flow}

```mermaid alt="申請者から受付窓口、審査完了までの手続フロー"
flowchart LR
    Applicant[申請者] --> Portal[受付ポータル] --> Review[審査完了]
```

## 窓口連絡先 {#contact}

お問い合わせは公式窓口までご連絡ください。担当者メモ: [redacted: 内線 4321・バックオフィス直通]

:::internal-only
## 庁内確認手順（非公開） {#internal-check}

受付番号の照合後、内部台帳のステータスを「確認済」へ更新します。
公開ビルド（`--profile public`）ではこの見出しごと目次・HTML・RAG チャンクから除外されます。
:::
"#,
    },
    ScaffoldFile {
        rel_path: ".github/workflows/sorane-gov-check.yml",
        content: r#"name: Accessible Document Check

on:
  pull_request:
  push:
    branches: [main]

permissions:
  contents: read
  security-events: write

jobs:
  gov-lint:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: sorane-dev/mark@v1
        with:
          mode: lint
          paths: docs/
          lint-profile: gov-accessible
          sarif-file: results.sarif
          deny-warnings: "true"
      - uses: github/codeql-action/upload-sarif@v3
        if: always()
        with:
          sarif_file: results.sarif
"#,
    },
    ScaffoldFile {
        rel_path: ".vscode/extensions.json",
        content: VSCODE_EXTENSIONS_JSON,
    },
];

const SLIDES_FILES: &[ScaffoldFile] = &[
    ScaffoldFile {
        rel_path: "sorane-mark.toml",
        content: r#"# soraneMark project configuration (Strict-CSP slide deck template)
# Schema: https://sorane.dev/schemas/sorane-mark.toml.schema.json

[options]
highlight_code = true
"#,
    },
    ScaffoldFile {
        rel_path: "slides/deck.md",
        content: r#"---
title: Architecture Review Deck
description: Strict-CSP 16:9 HTML slide deck generated from single-source Markdown.
lang: en
---

# Architecture Review

Pure-Rust, offline-deterministic Markdown publishing and specification engine.

<!--
Speaker notes are preserved for presenter view when enabled.
-->

---

## Processing Pipeline

```mermaid alt="Single-source Markdown feeding HTML, Slides, PDF, and AI outputs"
flowchart LR
    Source[Markdown] --> Engine[sorane-mark]
    Engine --> Web[Standalone HTML]
    Engine --> Deck[16:9 Slides]
    Engine --> AI[RAG Chunks / llms.txt]
```

---

## Key Guarantees

- Zero `unsafe` code (`#![forbid(unsafe_code)]`)
- No network access or subprocess spawning during rendering
- Identical parsing across CLI, LSP, Preview, and WebAssembly
"#,
    },
    ScaffoldFile {
        rel_path: ".vscode/extensions.json",
        content: VSCODE_EXTENSIONS_JSON,
    },
];

fn files_for(template: InitTemplate) -> &'static [ScaffoldFile] {
    match template {
        InitTemplate::Spec => SPEC_FILES,
        InitTemplate::Book => BOOK_FILES,
        InitTemplate::GovDoc => GOV_DOC_FILES,
        InitTemplate::Slides => SLIDES_FILES,
    }
}

pub(super) fn parse_init_args(args: Vec<OsString>) -> CliResult<Option<InitArgs>> {
    let mut template = InitTemplate::Spec;
    let mut target_dir: Option<PathBuf> = None;
    let mut force = false;

    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.to_str() {
            Some("-h" | "--help") => return Ok(None),
            Some("--force") => force = true,
            Some("--template" | "-t") => {
                let raw = iter
                    .next()
                    .ok_or("--template requires one of: spec, book, gov-doc, slides")?;
                let name = raw.to_str().ok_or("--template value must be valid UTF-8")?;
                template = InitTemplate::from_name(name).ok_or_else(|| {
                    format!(
                        "unknown template '{name}'; expected one of: spec, book, gov-doc, slides"
                    )
                })?;
            }
            Some(flag) if flag.starts_with('-') => {
                return Err(format!("unknown option '{flag}' for `sorane-render init`").into());
            }
            _ => {
                if target_dir.is_some() {
                    return Err("`sorane-render init` accepts at most one target directory".into());
                }
                target_dir = Some(PathBuf::from(arg));
            }
        }
    }

    Ok(Some(InitArgs {
        template,
        target_dir: target_dir.unwrap_or_else(|| PathBuf::from(".")),
        force,
    }))
}

fn ensure_safe_relative(rel: &str) -> CliResult<()> {
    let path = Path::new(rel);
    if path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!("unsafe scaffold path '{rel}'").into());
    }
    Ok(())
}

fn ensure_dir_no_symlink(root: &Path, rel_parent: &Path) -> CliResult<()> {
    let mut current = root.to_path_buf();
    for component in rel_parent.components() {
        if let Component::Normal(segment) = component {
            current.push(segment);
            match fs::symlink_metadata(&current) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() {
                        return Err(format!(
                            "refusing to write through symlink directory '{}'",
                            current.display()
                        )
                        .into());
                    }
                    if !meta.is_dir() {
                        return Err(format!(
                            "cannot create directory '{}': a file already exists there",
                            current.display()
                        )
                        .into());
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    fs::create_dir(&current)?;
                }
                Err(err) => return Err(err.into()),
            }
        }
    }
    Ok(())
}

pub(super) fn run_init(args: &InitArgs) -> CliResult<()> {
    let files = files_for(args.template);

    if args.target_dir.exists() {
        let meta = fs::symlink_metadata(&args.target_dir)?;
        if meta.file_type().is_symlink() {
            return Err(format!(
                "refusing to initialize inside symlink '{}'",
                args.target_dir.display()
            )
            .into());
        }
        if !meta.is_dir() {
            return Err(format!(
                "target path '{}' exists and is not a directory",
                args.target_dir.display()
            )
            .into());
        }
    }

    // Pre-flight conflict check so we never leave partial files on failure.
    if !args.force {
        let mut conflicts = Vec::new();
        for file in files {
            ensure_safe_relative(file.rel_path)?;
            let dest = args.target_dir.join(file.rel_path);
            if fs::symlink_metadata(&dest).is_ok() {
                conflicts.push(file.rel_path);
            }
        }
        if !conflicts.is_empty() {
            return Err(format!(
                "refusing to overwrite existing files (pass --force to overwrite): {}",
                conflicts.join(", ")
            )
            .into());
        }
    }

    if !args.target_dir.exists() {
        fs::create_dir_all(&args.target_dir)?;
    }

    for file in files {
        ensure_safe_relative(file.rel_path)?;
        let rel = Path::new(file.rel_path);
        if let Some(parent) = rel.parent() {
            ensure_dir_no_symlink(&args.target_dir, parent)?;
        }
        let dest = args.target_dir.join(rel);
        write_file_atomic_no_symlink(&dest, file.content.as_bytes())?;
    }

    println!(
        "Initialized soraneMark '{}' project in {}",
        args.template.as_str(),
        args.target_dir.display()
    );
    for file in files {
        println!("  created {}", file.rel_path);
    }
    println!();
    println!("Next steps:");
    match args.template {
        InitTemplate::Spec => {
            println!("  sorane-render lint spec/");
            println!("  sorane-render spec extract spec/overview.md");
            println!("  sorane-render spec verify spec/overview.md");
        }
        InitTemplate::Book => {
            println!("  sorane-render lint book/");
            println!("  sorane-render render --vivliostyle --out-dir dist/ book/");
        }
        InitTemplate::GovDoc => {
            println!("  sorane-render lint docs/");
            println!("  sorane-render render --profile public --standalone docs/guide.md");
            println!("  sorane-render ai chunks --profile public docs/guide.md");
        }
        InitTemplate::Slides => {
            println!("  sorane-render slides --html slides/deck.md > deck.html");
        }
    }
    Ok(())
}
