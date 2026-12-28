// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{
    FootnoteMode, LintOptions, LintProfile, RenderOptions, StandaloneOptions, lint, render,
    render_standalone,
};

#[test]
fn a1_extended_crossrefs_and_auto_lists() {
    let md = r#"---
lang: en
---

# Specification Overview

:::list-of-figures

:::list-of-tables

:::list-of-requirements

:::list-of-issues

![Arch](arch.svg)

System Architecture {#fig:arch}

| Key | Value |
| --- | --- |
| A | 1 |

Parameter Summary {#tbl:params}

```rust
fn parse() {}
```

Parser Entrypoint {#lst:parse}

:::algorithm{id=algo:norm title="Normalize Input"}
1. Trim whitespace.
:::

:::example{id=ex:basic title="Basic Example"}
Input yields canonical output.
:::

:::requirement{id=REQ-01 level=MUST since=1.0 component=parser profile=core status=stable}
The parser MUST accept UTF-8 input.
:::

:::issue{id=ISS-01 status=open owner=core title="Clarify BOM handling"}
Should UTF-8 BOM be stripped?
:::

See @fig:arch, @tbl:params, @lst:parse, @algo:norm, @ex:basic, [[req:REQ-01]], [[issue:ISS-01]], and [[algo:algo:norm]].
"#;

    let doc = render(md, &RenderOptions::default()).expect("render");
    assert!(doc.html.contains("href=\"#fig:arch\""));
    assert!(doc.html.contains("href=\"#tbl:params\""));
    assert!(doc.html.contains("href=\"#lst:parse\""));
    assert!(doc.html.contains("href=\"#algo:norm\""));
    assert!(doc.html.contains("href=\"#ex:basic\""));
    assert!(doc.html.contains("href=\"#req-REQ-01\""));
    assert!(doc.html.contains("href=\"#issue-ISS-01\""));

    // Auto lists expanded
    assert!(doc.html.contains("class=\"sorane-lof\""));
    assert!(doc.html.contains("System Architecture"));
    assert!(doc.html.contains("class=\"sorane-lot\""));
    assert!(doc.html.contains("Parameter Summary"));
    assert!(doc.html.contains("class=\"sorane-lor\""));
    assert!(doc.html.contains("REQ-01"));
    assert!(doc.html.contains("class=\"sorane-loi\""));
    assert!(doc.html.contains("ISS-01"));
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        doc.diagnostics
    );
}

#[test]
fn a2_index_terms_sidenotes_and_named_footnote_streams() {
    let md = r#"---
lang: en
---

# Typography & Notes

The [Paged Media]{.index sort="paged media"} model supports [sidenotes]{.index term="Sidenote" sub="CSS Paged"} [Margin commentary here]{.sidenote}.

:::sidenote
Block-level margin note for print.
:::

Body with sidenote ref[^sn-1], normative footnote[^norm-1], editorial note[^ed-1], and custom stream[^stream-legal-1].

[^sn-1]: Inline sidenote via prefix.
[^norm-1]: Normative footnote text.
[^ed-1]: Editorial footnote text.
[^stream-legal-1]: Legal citation note.

:::index[Subject Index]
"#;

    let opts = RenderOptions {
        footnotes: FootnoteMode::InlinePaged,
        ..RenderOptions::default()
    };
    let doc = render(md, &opts).expect("render paged");
    assert!(doc.html.contains("class=\"sorane-index-term\""));
    assert!(doc.html.contains("data-index=\"Paged Media\""));
    assert!(doc.html.contains("data-index=\"Sidenote\""));
    assert!(doc.html.contains("data-index-sub=\"CSS Paged\""));
    assert!(doc.html.contains("class=\"sorane-sidenote\""));
    assert!(doc.html.contains("Block-level margin note for print."));
    assert!(doc.html.contains("data-footnote-stream=\"normative\""));
    assert!(doc.html.contains("data-footnote-stream=\"editorial\""));
    assert!(doc.html.contains("data-footnote-stream=\"legal\""));
    assert!(doc.html.contains("class=\"sorane-index\""));
    assert!(doc.html.contains("Subject Index"));
    assert!(doc.html.contains("sorane-idx-1"));
    assert!(doc.html.contains("sorane-idx-2"));
}

#[test]
fn a3_normativity_blocks_requirement_lifecycle_and_spec_frontmatter() {
    let md = r#"---
title: sorane-mark Specification
lang: en
doc_id: SORANE-MARK-001
doc_status: Working Draft
version: 1.1.0
editors:
  - Alice Example
  - Bob Example
keywords:
  - markdown
  - specification
supersedes: SORANE-MARK-000
errata_url: https://sorane.dev/errata/mark-001
---

# Introduction

:::normative
Implementations MUST follow the grammar in Section 2.
:::

:::informative[Background]
For context, implementations MUST NOT rely on undocumented quirks.
:::

:::requirement{id=REQ-LIFE level=SHOULD since=1.0 deprecated=1.1 component=exporter profile=web verify="tests/v11.rs"}
Exporters SHOULD emit canonical metadata.
:::

:::issue{id=ISS-OPEN status=open owner=spec-wg}
Finalize deprecation timeline.
:::
"#;

    let standalone = render_standalone(
        md,
        &RenderOptions::default(),
        None,
        &StandaloneOptions {
            include_title_page: true,
            ..StandaloneOptions::default()
        },
    )
    .expect("standalone");
    assert!(standalone.contains("<meta name=\"document-id\" content=\"SORANE-MARK-001\">"));
    assert!(standalone.contains("<meta name=\"sorane.doc-status\" content=\"Working Draft\">"));
    assert!(standalone.contains("<meta name=\"sorane.version\" content=\"1.1.0\">"));
    assert!(
        standalone
            .contains("<meta name=\"sorane.editors\" content=\"Alice Example, Bob Example\">")
    );
    assert!(standalone.contains("<meta name=\"keywords\" content=\"markdown, specification\">"));
    assert!(standalone.contains("<meta name=\"sorane.supersedes\" content=\"SORANE-MARK-000\">"));
    assert!(standalone.contains(
        "<meta name=\"sorane.errata-url\" content=\"https://sorane.dev/errata/mark-001\">"
    ));
    assert!(standalone.contains("<meta name=\"generator\" content=\"sorane-mark\">"));
    assert!(standalone.contains("sorane-titlepage-spec-id"));
    assert!(standalone.contains("data-sorane-req-since=\"1.0\""));
    assert!(standalone.contains("data-sorane-req-deprecated=\"1.1\""));
    assert!(standalone.contains("data-sorane-req-component=\"exporter\""));
    assert!(standalone.contains("data-sorane-req-profile=\"web\""));
    assert!(standalone.contains("data-sorane-req-verify=\"tests/v11.rs\""));

    // Standards lint flags uppercase RFC 2119 keyword inside :::informative and open :::issue
    let report = lint(
        md,
        &RenderOptions::default(),
        &LintOptions {
            profile: Some(LintProfile::Standards),
            ..LintOptions::default()
        },
    )
    .expect("lint");
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "informative-normative-keyword"),
        "expected informative-normative-keyword warning, got: {:?}",
        report.issues
    );
    assert!(
        report.issues.iter().any(|i| i.rule == "open-spec-issue"),
        "expected open-spec-issue warning, got: {:?}",
        report.issues
    );
}

#[cfg(feature = "specifications")]
#[test]
fn b1_b2_b3_b4_spec_fences_extraction_and_breaking_diff() {
    use sorane_mark::{diff_specs, extract_specs};
    let md_v1 = r#"# Core Protocol

```algorithm
id: canonical-hash
title: Canonical Digest
complexity: O(n)
inputs:
  - document: UTF-8 byte stream
outputs:
  - digest: SHA-256 hex
errors:
  - E_MARK_001
steps:
  - Normalize CRLF to LF.
  - Hash bytes with SHA-256.
```

```error-codes
title: Parser Errors
codes:
  - code: E_MARK_001
    severity: error
    http_status: 400
    message: Invalid UTF-8 input
    recovery: Re-encode as UTF-8
  - code: E_MARK_002
    severity: warning
    message: Deprecated directive
```

```limits
title: Security Budgets
limits:
  - name: max_nesting_depth
    default: "64"
    configurable: true
    error_code: E_MARK_001
    rationale: Prevent stack exhaustion
```

```compat-matrix
title: Target Support
targets: [Web, PDF, WASM]
rows:
  - feature: Sidenotes
    Web: supported
    PDF: supported
    WASM: supported
  - feature: XML2RFC
    Web: partial
    PDF: unsupported
    WASM: planned
```

Refer to @algo:canonical-hash and [[err:E_MARK_001]] and [[algo:canonical-hash]].
"#;

    let doc = render(md_v1, &RenderOptions::default()).expect("render");
    assert!(doc.html.contains("class=\"spec-preview sorane-algorithm\""));
    assert!(doc.html.contains("id=\"algo:canonical-hash\""));
    assert!(doc.html.contains("id=\"err-E_MARK_001\""));
    assert!(doc.html.contains("href=\"#err-E_MARK_001\""));
    assert!(doc.html.contains("href=\"#algo:canonical-hash\""));
    assert!(doc.html.contains("max_nesting_depth"));
    assert!(doc.html.contains("sorane-compat-supported"));
    assert!(doc.html.contains("sorane-compat-planned"));
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        doc.diagnostics
    );

    let extracted = extract_specs(md_v1, &RenderOptions::default()).expect("extract");
    assert!(extracted.specs.iter().any(|s| s.kind == "algorithm"));
    assert!(extracted.specs.iter().any(|s| s.kind == "error-codes"));
    assert!(extracted.specs.iter().any(|s| s.kind == "limits"));
    assert!(extracted.specs.iter().any(|s| s.kind == "compat-matrix"));

    // Removing E_MARK_002 must be classified as a breaking change by diff_specs
    let md_v2 = md_v1.replace(
        "  - code: E_MARK_002\n    severity: warning\n    message: Deprecated directive\n",
        "",
    );
    let diff = diff_specs(md_v1, &md_v2, &RenderOptions::default()).expect("diff");
    assert!(
        diff.has_breaking_changes,
        "removing an error code should be a breaking change: {:?}",
        diff
    );
}
