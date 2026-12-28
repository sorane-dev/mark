// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;
use std::process::Command;

use sorane_mark::{
    AssetResolver, PublicationChapter, RenderOptions, fence_catalog_markdown, lint_rules_markdown,
    render, render_publication_chapters, resolve_document_assets,
};

struct MapResolver(BTreeMap<String, String>);

impl AssetResolver for MapResolver {
    fn read_utf8(&self, rel_path: &str) -> Result<Option<String>, String> {
        Ok(self.0.get(rel_path).cloned())
    }
}

#[test]
fn d1_markdown_catalog_and_lint_rules_cli_and_api() {
    let fences_md = fence_catalog_markdown();
    assert!(fences_md.contains("## Supported Fenced Blocks"));
    assert!(fences_md.contains("| `algorithm` |"));
    assert!(fences_md.contains("| `error-codes` | `diagnostics` |"));
    assert!(fences_md.contains("| `limits` | `security-budgets` |"));
    assert!(fences_md.contains("| `compat-matrix` | `feature-matrix` |"));

    let lint_md = lint_rules_markdown();
    assert!(lint_md.contains("## Lint Rules and Profile Severities"));
    assert!(lint_md.contains("| `informative-normative-keyword` |"));
    assert!(lint_md.contains("| `open-spec-issue` |"));
    assert!(lint_md.contains("| `rfc2119-boilerplate` |"));

    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let out_fences = Command::new(bin)
        .arg("--fences-markdown")
        .output()
        .expect("run --fences-markdown");
    assert!(out_fences.status.success());
    assert_eq!(String::from_utf8_lossy(&out_fences.stdout), fences_md);

    let out_lint = Command::new(bin)
        .arg("--lint-rules-markdown")
        .output()
        .expect("run --lint-rules-markdown");
    assert!(out_lint.status.success());
    assert_eq!(String::from_utf8_lossy(&out_lint.stdout), lint_md);
}

#[test]
fn b5_cli_xml2rfc_export() {
    use std::io::Write as _;
    use std::process::Stdio;

    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let mut child = Command::new(bin)
        .args(["--xml2rfc", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn sorane-render --xml2rfc");
    let md = "---\ntitle: Test Spec\ndocName: draft-sorane-test-00\n---\n\n# Introduction\n\nImplementations MUST comply.\n";
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(md.as_bytes())
        .expect("write stdin");
    let output = child.wait_with_output().expect("wait");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let xml = String::from_utf8_lossy(&output.stdout);
    assert!(xml.contains("<rfc"));
    assert!(xml.contains("draft-sorane-test-00"));
    assert!(xml.contains("Test Spec"));
}

#[test]
fn a4_external_src_fence_embedding_and_plantuml_guard() {
    let mut files = BTreeMap::new();
    files.insert(
        "schemas/errors.yaml".to_owned(),
        "codes:\n  - code: E_EXT_01\n    severity: error\n    message: External schema error\n"
            .to_owned(),
    );
    files.insert(
        "diagrams/evil.puml".to_owned(),
        "@startuml\nA -> B\n@enduml\n".to_owned(),
    );
    let resolver = MapResolver(files);

    let md = r#"# Single Source of Truth

```error-codes src="schemas/errors.yaml"
```

Reference [[err:E_EXT_01]].

```plantuml src="diagrams/evil.puml"
```
"#;
    let assets = resolve_document_assets(md, &resolver).expect("resolve assets");
    assert!(assets.includes.contains_key("schemas/errors.yaml"));
    assert!(!assets.includes.contains_key("diagrams/evil.puml"));

    let opts = RenderOptions {
        includes: assets.includes,
        ..RenderOptions::default()
    };
    let doc = render(md, &opts).expect("render");
    assert!(doc.html.contains("E_EXT_01"));
    assert!(doc.html.contains("External schema error"));
    #[cfg(feature = "spec-core")]
    {
        use sorane_mark::extract_specs;
        assert!(doc.html.contains("href=\"#err-E_EXT_01\""));

        let specs = extract_specs(md, &opts).expect("extract");
        assert!(
            specs
                .specs
                .iter()
                .any(|s| s.kind == "error-codes" && s.entities.iter().any(|e| e.id == "E_EXT_01"))
        );
    }
}

#[test]
fn a1_multi_chapter_crossrefs_and_prefixed_numbering() {
    #[cfg(feature = "spec-core")]
    let ch1 = r#"---
lang: en
---

# Overview

See @fig:layout in Chapter 2 and [[req:REQ-CH2]] and [[err:E_CH2]].

![Flow](flow.svg)

Pipeline Flow {#fig:flow}

Local ref @fig:flow.
"#;
    #[cfg(not(feature = "spec-core"))]
    let ch1 = r#"---
lang: en
---

# Overview

See @fig:layout in Chapter 2 and [[req:REQ-CH2]].

![Flow](flow.svg)

Pipeline Flow {#fig:flow}

Local ref @fig:flow.
"#;
    #[cfg(feature = "spec-core")]
    let ch2 = r#"---
lang: en
---

# Layout Engine

Refer back to @fig:flow.

![Layout](layout.svg)

Box Layout {#fig:layout}

:::requirement{id=REQ-CH2 level=MUST title="Deterministic Pagination"}
The engine MUST paginate deterministically.
:::

```error-codes
codes:
  - code: E_CH2
    severity: error
    message: Layout overflow
```
"#;
    #[cfg(not(feature = "spec-core"))]
    let ch2 = r#"---
lang: en
---

# Layout Engine

Refer back to @fig:flow.

![Layout](layout.svg)

Box Layout {#fig:layout}

:::requirement{id=REQ-CH2 level=MUST title="Deterministic Pagination"}
The engine MUST paginate deterministically.
:::
"#;

    let rendered = render_publication_chapters(
        &[
            PublicationChapter {
                url: "ch01.html",
                source: ch1,
            },
            PublicationChapter {
                url: "ch02.html",
                source: ch2,
            },
        ],
        &RenderOptions::default(),
    )
    .expect("render chapters");

    assert_eq!(rendered.len(), 2);
    // Chapter 1 gets prefixed Figure 1.1 and cross-chapter links to ch02.html
    assert!(rendered[0].html.contains("<strong>Figure 1.1</strong>:"));
    assert!(
        rendered[0]
            .html
            .contains("<a href=\"#fig:flow\">Figure 1.1</a>")
    );
    assert!(
        rendered[0]
            .html
            .contains("<a href=\"ch02.html#fig:layout\" class=\"sorane-xref\">Figure 2.1</a>")
    );
    assert!(rendered[0].html.contains("href=\"ch02.html#req-REQ-CH2\""));
    #[cfg(feature = "spec-core")]
    assert!(rendered[0].html.contains("href=\"ch02.html#err-E_CH2\""));
    assert!(
        rendered[0].diagnostics.is_empty(),
        "unexpected ch1 diagnostics: {:?}",
        rendered[0].diagnostics
    );

    // Chapter 2 gets prefixed Figure 2.1 and cross-chapter link back to ch01.html
    assert!(rendered[1].html.contains("<strong>Figure 2.1</strong>:"));
    assert!(
        rendered[1]
            .html
            .contains("<a href=\"ch01.html#fig:flow\" class=\"sorane-xref\">Figure 1.1</a>")
    );
    assert!(
        rendered[1].diagnostics.is_empty(),
        "unexpected ch2 diagnostics: {:?}",
        rendered[1].diagnostics
    );
}
