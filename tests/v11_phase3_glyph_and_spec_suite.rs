// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fs;
use std::process::Command;

use sorane_mark::{SPEC_SUITE_SCHEMA_VERSION, SpecSuiteManifest};

#[cfg(feature = "spec-core")]
#[test]
fn b6_glyph_table_and_ivs_map_render_extract_diff_and_validate() {
    use sorane_mark::{
        ChangeKind, DiffSeverity, RenderOptions, diff_specs, export_ai_markdown, extract_specs,
        fence_catalog_markdown, render,
    };

    let md = r#"# Character Mapping Specification

```glyph-table
title: MJ+ to Unicode IVS Table
glyphs:
  - id: MJ059369
    char: "邊\U000E0101"
    mj: MJ059369
    gj: GJ-0412
    fallback: "辺"
    note: Administrative name variant
  - id: MJ000123
    char: "高"
    codepoint: "U+9AD8 U+E0100"
    mj: MJ000123
    note: Intentional IVS mismatch test
```

See [[glyph:MJ059369]] for canonical IVS mapping.

```ivs-map
glyphs:
  - id: IVS-A
    char: "葛\U000E0100"
    fallback: "葛"
```
"#;

    let opts = RenderOptions::default();
    let doc = render(md, &opts).expect("render glyph-table");
    assert!(doc.html.contains("MJ+ to Unicode IVS Table"));
    assert!(doc.html.contains("class=\"sorane-glyph-sample\""));
    assert!(doc.html.contains("id=\"glyph-MJ059369\""));
    assert!(doc.html.contains("U+908A U+E0101"));
    assert!(doc.html.contains("href=\"#glyph-MJ059369\""));
    assert!(doc.html.contains("id=\"glyph-IVS-A\""));
    assert!(doc.html.contains("U+845B U+E0100"));
    assert!(
        doc.html.contains("does not match") || doc.html.contains("mismatch"),
        "expected IVS mismatch audit finding in rendered table: {}",
        doc.html
    );

    let extracted = extract_specs(md, &opts).expect("extract_specs");
    assert!(
        extracted
            .specs
            .iter()
            .any(|s| s.kind == "glyph-table" && s.entities.iter().any(|e| e.id == "MJ059369"))
    );
    assert!(
        extracted
            .specs
            .iter()
            .any(|s| s.kind == "glyph-table" && s.entities.iter().any(|e| e.id == "IVS-A"))
    );

    // Removing a glyph entry must be flagged as a breaking change.
    let after = r#"# Character Mapping Specification

```glyph-table
title: MJ+ to Unicode IVS Table
glyphs:
  - id: MJ000123
    char: "高"
    mj: MJ000123
```
"#;
    let diff = diff_specs(md, after, &opts).expect("diff_specs");
    assert!(diff.has_breaking_changes);
    assert!(diff.entity_changes.iter().any(|c| {
        c.entity_kind == "glyph"
            && c.id == "MJ059369"
            && c.change == ChangeKind::Removed
            && c.severity == DiffSeverity::Breaking
    }));

    // Plain-text summary for AI Markdown.
    let ai = export_ai_markdown(md, &opts, &Default::default()).expect("ai markdown");
    assert!(ai.markdown.contains("MJ059369"));
    assert!(ai.markdown.contains("U+908A U+E0101"));

    // Fence catalog lists glyph-table with alias ivs-map.
    let catalog = fence_catalog_markdown();
    assert!(catalog.contains("| `glyph-table` | `ivs-map` |"));
}

#[test]
fn d3_spec_suite_manifest_parsing_validation_and_plan() {
    let toml_text = r#"
[spec-suite]
id = "SORANE-STACK-SPEC"
title = "Sorane Stack Specification"
version = "1.0.0-draft"
status = "draft"
lang = "en"
author = "Sorane Working Group"
size = "A4"
margin = "22mm 20mm"
spread = true
pdf_standard = "pdf-a3b-ua1"
shared_vars = ["vars.yaml"]
attachments = ["spec-ir.json:application/json:Specification IR"]

[[spec-suite.components]]
id = "mark"
title = "sorane-mark"
root = "../mark"
chapters = ["docs/ch01.md"]
schemas = ["schemas/config.json"]

[[spec-suite.components]]
id = "typeset"
root = "../typeset"
chapters = ["docs/ch02.md", "docs/ch03.md"]
"#;

    let suite = SpecSuiteManifest::from_toml(toml_text).expect("parse [spec-suite]");
    assert_eq!(suite.id, "SORANE-STACK-SPEC");
    assert_eq!(suite.components.len(), 2);

    let chapters = suite.flatten_chapters();
    assert_eq!(chapters.len(), 3);
    assert_eq!(chapters[0].component_id, "mark");
    assert_eq!(chapters[0].output_url, "mark/docs/ch01.html");
    assert_eq!(chapters[1].output_url, "typeset/docs/ch02.html");
    assert_eq!(chapters[2].output_url, "typeset/docs/ch03.html");

    let pub_cfg = suite.to_publication_config();
    assert_eq!(pub_cfg.title.as_deref(), Some("Sorane Stack Specification"));
    assert_eq!(pub_cfg.entries.len(), 3);
    assert_eq!(pub_cfg.output.as_deref(), Some("sorane-stack-spec.pdf"));
    assert!(pub_cfg.spread);

    let plan = suite.to_typeset_plan_json();
    assert_eq!(plan["schema_version"], SPEC_SUITE_SCHEMA_VERSION);
    assert_eq!(plan["pdf_standard"], "pdf-a3b-ua1");
    assert_eq!(plan["chapters"].as_array().unwrap().len(), 3);

    // Validation guards: duplicate component id & unsafe chapter path.
    let dup = r#"
id = "X"
title = "X"
[[components]]
id = "a"
chapters = ["one.md"]
[[components]]
id = "a"
chapters = ["two.md"]
"#;
    assert!(SpecSuiteManifest::from_toml(dup).is_err());

    let traversal = r#"
id = "X"
title = "X"
[[components]]
id = "a"
chapters = ["../secret.md"]
"#;
    assert!(SpecSuiteManifest::from_toml(traversal).is_err());

    let schema_traversal = r#"
id = "X"
title = "X"
[[components]]
id = "a"
chapters = ["one.md"]
schemas = ["../outside.json"]
"#;
    assert!(SpecSuiteManifest::from_toml(schema_traversal).is_err());
}

#[test]
fn d3_cli_spec_suite_builds_multi_repo_bundle_with_cross_component_links() {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "sorane_mark_spec_suite_{}_{}",
        std::process::id(),
        unique
    ));
    let suite_dir = root.join("suite");
    let repo_a = root.join("repo-a");
    let repo_b = root.join("repo-b");
    let out_dir = root.join("dist");

    fs::create_dir_all(suite_dir.as_path()).unwrap();
    fs::create_dir_all(repo_a.join("schemas")).unwrap();
    fs::create_dir_all(repo_b.as_path()).unwrap();

    fs::write(suite_dir.join("vars.yaml"), "stack_version: \"1.1.0\"\n").unwrap();
    fs::write(
        suite_dir.join("glossary.yaml"),
        "ivs:\n  title: Ideographic Variation Sequence\n  href: https://unicode.org/ivd/\n",
    )
    .unwrap();
    fs::write(
        repo_a.join("schemas/errors.yaml"),
        "codes:\n  - code: E_SUITE_01\n    severity: error\n    message: Cross-component schema error\n",
    )
    .unwrap();

    #[cfg(feature = "spec-core")]
    let ch_a = r#"---
title: Component A Overview
lang: en
---

# Component A Overview

Suite version {{stack_version}} uses [[term:ivs]].

See @fig:pipeline in Component B, [[req:REQ-B-01]], and [[glyph:MJ059369]].

```error-codes src="schemas/errors.yaml"
```
"#;
    #[cfg(not(feature = "spec-core"))]
    let ch_a = r#"---
title: Component A Overview
lang: en
---

# Component A Overview

Suite version {{stack_version}} uses [[term:ivs]].

See @fig:pipeline in Component B and [[req:REQ-B-01]].
"#;

    #[cfg(feature = "spec-core")]
    let ch_b = r#"---
title: Component B Details
lang: en
---

# Component B Details

Refer back to [[err:E_SUITE_01]].

![Pipeline](pipe.svg)

Unified Pipeline {#fig:pipeline}

:::requirement{id=REQ-B-01 level=MUST title="Cross-Repo Consistency"}
Components MUST share a deterministic specification manifest.
:::

```glyph-table
glyphs:
  - id: MJ059369
    char: "邊\U000E0101"
    mj: MJ059369
    fallback: "辺"
```
"#;
    #[cfg(not(feature = "spec-core"))]
    let ch_b = r#"---
title: Component B Details
lang: en
---

# Component B Details

![Pipeline](pipe.svg)

Unified Pipeline {#fig:pipeline}

:::requirement{id=REQ-B-01 level=MUST title="Cross-Repo Consistency"}
Components MUST share a deterministic specification manifest.
:::
"#;

    fs::write(repo_a.join("01-overview.md"), ch_a).unwrap();
    fs::write(repo_b.join("02-details.md"), ch_b).unwrap();

    let manifest = r#"
[spec-suite]
id = "SORANE-SUITE-TEST"
title = "Sorane Multi-Repo Suite"
version = "1.1.0"
lang = "en"
author = "Sorane Team"
size = "A4"
margin = "20mm"
shared_vars = ["vars.yaml"]
shared_glossary = ["glossary.yaml"]
attachments = ["spec-ir.json:application/json:Suite Spec IR"]

[[spec-suite.components]]
id = "comp-a"
root = "../repo-a"
chapters = ["01-overview.md"]
schemas = ["schemas/errors.yaml"]

[[spec-suite.components]]
id = "comp-b"
root = "../repo-b"
chapters = ["02-details.md"]
"#;
    let manifest_path = suite_dir.join("sorane-spec-suite.toml");
    fs::write(&manifest_path, manifest).unwrap();

    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let out = Command::new(bin)
        .args([
            "--no-config",
            "--spec-suite",
            manifest_path.to_str().unwrap(),
            "--out-dir",
            out_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run sorane-render --spec-suite");
    assert!(
        out.status.success(),
        "sorane-render --spec-suite failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let html_a = fs::read_to_string(out_dir.join("comp-a/01-overview.html")).unwrap();
    let html_b = fs::read_to_string(out_dir.join("comp-b/02-details.html")).unwrap();
    let pub_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out_dir.join("publication.json")).unwrap())
            .unwrap();
    let suite_json: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out_dir.join("spec-suite.json")).unwrap())
            .unwrap();
    let spec_ir: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(out_dir.join("spec-ir.json")).unwrap()).unwrap();
    let llms_txt = fs::read_to_string(out_dir.join("llms.txt")).unwrap();

    // Shared vars + shared glossary + relative stylesheet path.
    assert!(html_a.contains("Suite version 1.1.0"));
    assert!(html_a.contains("https://unicode.org/ivd/"));
    assert!(html_a.contains("href=\"../sorane-mark.css\""));
    // Cross-component links from comp-a/01-overview.html -> ../comp-b/02-details.html.
    assert!(
        html_a.contains("../comp-b/02-details.html#fig:pipeline"),
        "expected cross-component @fig:pipeline link in comp-a HTML:\n{html_a}"
    );
    assert!(html_b.contains("Unified Pipeline"));
    assert!(html_b.contains("Figure 2.1"));
    assert!(
        html_a.contains("../comp-b/02-details.html#req-REQ-B-01"),
        "expected cross-component [[req:REQ-B-01]] link in comp-a HTML:\n{html_a}"
    );
    #[cfg(feature = "spec-core")]
    {
        assert!(
            html_a.contains("../comp-b/02-details.html#glyph-MJ059369"),
            "expected cross-component [[glyph:MJ059369]] link in comp-a HTML:\n{html_a}"
        );
        assert!(html_a.contains("E_SUITE_01"));
        assert!(
            html_b.contains("../comp-a/01-overview.html#err-E_SUITE_01"),
            "expected back-link to [[err:E_SUITE_01]] in comp-b HTML:\n{html_b}"
        );
    }

    assert!(out_dir.join("sorane-mark.css").is_file());
    assert!(out_dir.join("toc.html").is_file());
    assert!(out_dir.join("vivliostyle.config.js").is_file());
    assert_eq!(pub_json["name"], "Sorane Multi-Repo Suite");
    assert_eq!(suite_json["schema_version"], SPEC_SUITE_SCHEMA_VERSION);
    assert_eq!(suite_json["id"], "SORANE-SUITE-TEST");
    assert_eq!(spec_ir["suite_id"], "SORANE-SUITE-TEST");
    assert_eq!(spec_ir["files"].as_array().unwrap().len(), 2);
    assert!(llms_txt.contains("Sorane Multi-Repo Suite"));
    assert!(llms_txt.contains("comp-a/01-overview.html"));

    let staged = suite_json["staged_attachments"]
        .as_array()
        .expect("staged_attachments array");
    assert!(
        staged.iter().any(|a| a["path"] == "spec-ir.json"
            && a["mime_type"] == "application/json"
            && a["relationship"] == "Data"
            && a["sha256"].as_str().is_some_and(|h| h.len() == 64)),
        "expected spec-ir.json in staged_attachments: {staged:?}"
    );
    #[cfg(feature = "spec-core")]
    {
        let err_att = staged
            .iter()
            .find(|a| {
                a["path"]
                    .as_str()
                    .is_some_and(|p| p.ends_with("errors.yaml"))
            })
            .expect("expected errors.yaml staged attachment");
        assert_eq!(err_att["mime_type"], "application/yaml");
        assert_eq!(err_att["relationship"], "Source");
        assert_eq!(err_att["sha256"].as_str().unwrap().len(), 64);
        assert!(
            out_dir.join(err_att["path"].as_str().unwrap()).is_file(),
            "staged schema file should exist on disk"
        );
    }
    let typeset_args = suite_json["typeset_args"]
        .as_array()
        .expect("typeset_args array");
    assert!(
        typeset_args.iter().any(|a| a == "--attach"),
        "expected --attach entries in typeset_args: {typeset_args:?}"
    );

    // Clean up temporary directory.
    let _ = fs::remove_dir_all(&root);
}
