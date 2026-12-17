// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::BTreeMap,
    io::Write,
    process::{Command, Stdio},
};

use serde_json::Value;
use sorane_mark::{
    Audience, GlossaryTerm, HeadingIds, LabelKind, LinkKind, LintError, LintOptions, LintSeverity,
    ManualProfile, RenderOptions, RuleLevel, analyze, lint,
};

fn run_cli(args: &[&str], stdin_data: &str) -> std::process::Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin_data.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn analyze_extracts_structure_with_accurate_utf8_and_crlf_spans() {
    let source = "\u{feff}---\r\ntitle: 案内\r\naudience: external\r\nmanual_profile: student\r\n---\r\n\r\n# 概要\r\n\r\n(sec_label)=\r\n## 手続 {#apply}\r\n\r\n{ref}`手続き案内 <sec_label>` と [[#概要|概要へ]] と [[Note#Heading|別ノート]] と [[term:receipt]] と @fig:flow と [@knuth1984]。\r\n\r\n[案内](#apply) と [![ロゴ](logo.png)](https://example.com) と <https://example.com/auto> 。\r\n\r\n図の説明 {#fig:flow}\r\n\r\n```mermaid\r\n%% alt: 処理フロー\r\nflowchart LR\r\n  A --> B\r\n```\r\n\r\n```rust\r\nfn main() {}\r\n```\r\n\r\n```{figure} assets/diagram.png\r\n:label: fig_myst\r\n:alt: MyST図\r\nキャプション\r\n```\r\n\r\n| 列A <!-- colspan:2 --> | | 列C |\r\n| --- | --- | --- |\r\n| 1 | 2 | 3 |\r\n\r\n脚注参照[^note1]。\r\n\r\n[^note1]: 脚注の説明。\r\n";

    let mut options = RenderOptions::default();
    options.glossary.insert(
        "receipt".into(),
        GlossaryTerm {
            title: "受付票".into(),
            href: "/glossary/receipt".into(),
            description: None,
        },
    );

    let analysis = analyze(source, &options).expect("valid analysis");
    assert_eq!(analysis.audience, Some(Audience::External));
    assert_eq!(analysis.manual_profile, Some(ManualProfile::Student));

    assert_eq!(analysis.headings.len(), 2);
    assert_eq!(analysis.headings[0].id, "概要");
    assert_eq!(analysis.headings[0].explicit_id, None);
    assert_eq!(analysis.headings[0].span.line, 7);
    assert_eq!(analysis.headings[0].span.column, 1);
    assert_eq!(analysis.headings[0].section_end, source.len());

    assert_eq!(analysis.headings[1].id, "apply");
    assert_eq!(analysis.headings[1].explicit_id.as_deref(), Some("apply"));
    assert_eq!(analysis.headings[1].span.line, 10);
    assert_eq!(analysis.headings[1].section_end, source.len());

    // Labels: (sec_label)=, {#apply}, {#fig:flow}, :label: fig_myst
    assert!(
        analysis
            .labels
            .iter()
            .any(|l| l.id == "sec_label" && l.kind == LabelKind::Heading)
    );
    assert!(
        analysis
            .labels
            .iter()
            .any(|l| l.id == "apply" && l.kind == LabelKind::Heading)
    );
    assert!(
        analysis
            .labels
            .iter()
            .any(|l| l.id == "fig:flow" && l.kind == LabelKind::Figure)
    );
    assert!(
        analysis
            .labels
            .iter()
            .any(|l| l.id == "fig_myst" && l.kind == LabelKind::Directive)
    );

    // Links across syntaxes
    assert!(
        analysis
            .links
            .iter()
            .any(|l| l.kind == LinkKind::MystRef && l.target == "sec_label")
    );
    assert!(
        analysis
            .links
            .iter()
            .any(|l| l.kind == LinkKind::WikiHeading && l.target == "概要")
    );
    assert!(
        analysis
            .links
            .iter()
            .any(|l| l.kind == LinkKind::WikiNote && l.target == "Note#Heading")
    );
    assert!(
        analysis
            .links
            .iter()
            .any(|l| l.kind == LinkKind::Term && l.target == "receipt" && l.text == "受付票")
    );
    assert!(
        analysis
            .links
            .iter()
            .any(|l| l.kind == LinkKind::CrossRef && l.target == "fig:flow")
    );
    assert!(
        analysis
            .links
            .iter()
            .any(|l| l.kind == LinkKind::Citation && l.target == "[@knuth1984]")
    );
    assert!(
        analysis
            .links
            .iter()
            .any(|l| l.kind == LinkKind::Markdown && l.target == "#apply")
    );
    assert!(analysis.links.iter().any(|l| l.kind == LinkKind::Markdown
        && l.target == "https://example.com"
        && l.text == "ロゴ"));
    assert!(
        analysis
            .links
            .iter()
            .any(|l| l.kind == LinkKind::Autolink && l.target == "https://example.com/auto")
    );

    // Images: markdown image + MyST figure
    assert_eq!(analysis.images.len(), 2);
    assert_eq!(analysis.images[0].dest, "logo.png");
    assert_eq!(analysis.images[0].alt, "ロゴ");
    assert!(!analysis.images[0].is_myst_figure);
    assert_eq!(analysis.images[1].dest, "assets/diagram.png");
    assert_eq!(analysis.images[1].alt, "MyST図");
    assert!(analysis.images[1].is_myst_figure);

    // Fences: mermaid visual with alt, rust non-visual, myst figure
    let mermaid = analysis
        .fences
        .iter()
        .find(|f| f.language == "mermaid")
        .unwrap();
    assert!(mermaid.is_visual);
    assert_eq!(mermaid.alt.as_deref(), Some("処理フロー"));

    let rust = analysis
        .fences
        .iter()
        .find(|f| f.language == "rust")
        .unwrap();
    assert!(!rust.is_visual);
    assert_eq!(rust.alt, None);

    // Table header with colspan
    assert_eq!(analysis.tables.len(), 1);
    assert_eq!(analysis.tables[0].header_cells.len(), 3);
    assert!(!analysis.tables[0].header_cells[0].covered_by_span);
    assert!(analysis.tables[0].header_cells[1].covered_by_span);
    assert!(!analysis.tables[0].header_cells[2].covered_by_span);

    // Footnote
    assert_eq!(analysis.footnotes.len(), 1);
    assert_eq!(analysis.footnotes[0].label, "note1");
    assert_eq!(analysis.footnotes[0].defined.len(), 1);
    assert_eq!(analysis.footnotes[0].references.len(), 1);
}

#[test]
fn analyze_heading_ids_follow_docs_and_sites_profiles() {
    let source = "## 受付\n\n## 受付\n\n### 子見出し\n";
    let sites = analyze(source, &RenderOptions::default()).unwrap();
    assert_eq!(sites.headings[0].id, "受付");
    assert_eq!(sites.headings[1].id, "受付-2");
    assert_eq!(sites.headings[0].section_end, sites.headings[1].span.start);
    assert_eq!(sites.headings[1].section_end, source.len());

    let docs = analyze(
        source,
        &RenderOptions {
            heading_ids: HeadingIds::Docs,
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert_eq!(docs.headings[0].id, "受付");
    assert_eq!(docs.headings[1].id, "受付-1");
}

#[test]
fn lint_detects_structural_and_accessibility_rules_without_false_positives() {
    let source = concat!(
        "## 最初の見出し\n\n",
        "#### 階層飛び\n\n",
        "## 最初の見出し\n\n",
        "[正常](#最初の見出し) [URLエンコード](#%E6%9C%80%E5%88%9D%E3%81%AE%E8%A6%8B%E5%87%BA%E3%81%97) [壊れたリンク](#missing)\n\n",
        "[](https://example.com) [こちら](https://example.com) [![代替テキスト](a.png)](https://example.com)\n\n",
        "![](no-alt.png)\n\n",
        "```mermaid\nflowchart LR\n  A --> B\n```\n\n",
        "```trace-waterfall layout=source\nspans:\n  - { id: a, name: req, start_ms: 0, duration_ms: 5 }\n```\n\n",
        "| 見出し1 <!-- colspan:2 --> | | |\n",
        "| --- | --- | --- |\n",
        "| a | b | c |\n\n",
        "[^unused]: 使われない脚注。\n",
    );

    let report = lint(source, &RenderOptions::default(), &LintOptions::default()).unwrap();
    let rules: Vec<&str> = report.issues.iter().map(|i| i.rule.as_str()).collect();

    assert!(rules.contains(&"heading-level-skip"));
    assert!(rules.contains(&"duplicate-heading"));
    assert_eq!(
        rules
            .iter()
            .filter(|&&r| r == "broken-fragment-link")
            .count(),
        1
    );
    assert_eq!(rules.iter().filter(|&&r| r == "empty-link-text").count(), 1);
    assert_eq!(
        rules.iter().filter(|&&r| r == "generic-link-text").count(),
        1
    );
    assert_eq!(
        rules.iter().filter(|&&r| r == "missing-image-alt").count(),
        1
    );
    // Only the visual mermaid fence without alt should trigger (not trace-waterfall layout=source).
    assert_eq!(
        rules
            .iter()
            .filter(|&&r| r == "missing-diagram-alt")
            .count(),
        1
    );
    // Cell 1 is covered by colspan:2; only cell 2 is genuinely empty.
    assert_eq!(
        rules.iter().filter(|&&r| r == "empty-table-header").count(),
        1
    );
    assert_eq!(rules.iter().filter(|&&r| r == "unused-footnote").count(), 1);
    assert!(!rules.contains(&"render-diagnostic"));
    assert!(report.has_errors());
    assert!(report.has_warnings());
}

#[test]
fn lint_draft_marker_and_potential_secret_respect_editions_and_code() {
    let source = concat!(
        "公開本文 TODO: あとで消す。トークン ghp_123456789012345678901234567890123456 露出。\n\n",
        "伏せ字 [redacted: ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa] は公開版ではマスクされる。\n\n",
        "```text\nTODO inside code block should not trigger draft-marker\n```\n\n",
        ":::internal-only\n",
        "社内限 TODO 情報と AKIAIOSFODNN7EXAMPLE\n",
        ":::\n",
    );

    let external_report = lint(source, &RenderOptions::default(), &LintOptions::default()).unwrap();
    let draft_issues: Vec<_> = external_report
        .issues
        .iter()
        .filter(|i| i.rule == "draft-marker")
        .collect();
    assert_eq!(draft_issues.len(), 1, "{draft_issues:?}");
    assert_eq!(draft_issues[0].line, 1);

    let secret_issues: Vec<_> = external_report
        .issues
        .iter()
        .filter(|i| i.rule == "potential-secret")
        .collect();
    assert_eq!(secret_issues.len(), 1, "{secret_issues:?}");
    assert_eq!(secret_issues[0].line, 1);

    // Internal edition disables external-only draft-marker & potential-secret checks.
    let internal_opts = RenderOptions {
        audience: Some(Audience::Internal),
        ..RenderOptions::default()
    };
    let internal_report = lint(source, &internal_opts, &LintOptions::default()).unwrap();
    assert!(
        !internal_report
            .issues
            .iter()
            .any(|i| matches!(i.rule.as_str(), "draft-marker" | "potential-secret"))
    );
}

#[test]
fn lint_supports_render_diagnostics_custom_patterns_and_rule_overrides() {
    let source = concat!(
        "# Title\n\n",
        "$$\\left($$\n\n",
        "[xss](javascript:alert(1)) and @fig:missing and INTERNAL_TOKEN_999.\n\n",
        "```svg alt=\"broken\"\n<not-svg/>\n```\n",
    );

    let mut lint_options = LintOptions {
        custom_secret_patterns: vec![r"INTERNAL_TOKEN_\d+".into()],
        ..LintOptions::default()
    };
    let report = lint(source, &RenderOptions::default(), &lint_options).unwrap();
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "render-diagnostic" && i.message.contains("invalid_math")),
        "{:?}",
        report.issues
    );
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "render-diagnostic" && i.message.contains("unsafe_url"))
    );
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "render-diagnostic" && i.message.contains("invalid_fence"))
    );
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "render-diagnostic" && i.message.contains("unresolved_reference"))
    );
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "potential-secret" && i.severity == LintSeverity::Error)
    );

    // Disable render diagnostics and downgrade potential-secret to info.
    lint_options.include_render_diagnostics = false;
    lint_options.rules = BTreeMap::from([("potential-secret".into(), RuleLevel::Info)]);
    let overridden = lint(source, &RenderOptions::default(), &lint_options).unwrap();
    assert!(
        !overridden
            .issues
            .iter()
            .any(|i| i.rule == "render-diagnostic")
    );
    let secret = overridden
        .issues
        .iter()
        .find(|i| i.rule == "potential-secret")
        .unwrap();
    assert_eq!(secret.severity, LintSeverity::Info);
    assert!(!overridden.has_errors());
    assert!(!overridden.has_warnings());
}

#[test]
fn lint_rejects_invalid_custom_secret_regex() {
    let lint_options = LintOptions {
        custom_secret_patterns: vec!["(unclosed".into()],
        ..LintOptions::default()
    };
    let err = lint("# Ok\n", &RenderOptions::default(), &lint_options).unwrap_err();
    assert!(matches!(err, LintError::InvalidPattern { .. }), "{err:?}");
}

#[test]
fn cli_analyze_and_lint_flags_work_and_validate_conflicts() {
    // --analyze-json
    let analyze_out = run_cli(
        &["--analyze-json", "-"],
        "# 見出し\n\n[リンク](https://example.com)\n",
    );
    assert!(
        analyze_out.status.success(),
        "{}",
        String::from_utf8_lossy(&analyze_out.stderr)
    );
    let analyzed: Value = serde_json::from_slice(&analyze_out.stdout).unwrap();
    assert_eq!(analyzed["headings"][0]["id"], "見出し");

    // --lint with warning only: succeeds without --deny-warnings, fails with --deny-warnings.
    let warn_doc = "# 見出し\n\n![](pic.png)\n";
    let warn_ok = run_cli(&["--lint", "-"], warn_doc);
    assert!(warn_ok.status.success());
    let stdout = String::from_utf8(warn_ok.stdout).unwrap();
    assert!(stdout.contains("warning [missing-image-alt]"), "{stdout}");

    let warn_denied = run_cli(&["--lint", "--deny-warnings", "-"], warn_doc);
    assert!(!warn_denied.status.success());
    assert!(warn_denied.stderr.is_empty());

    // --lint-json with error returns failure exit code and valid JSON.
    let err_doc = "# 見出し\n\n[壊れ](#none)\n";
    let lint_json_out = run_cli(&["--lint-json", "-"], err_doc);
    assert!(!lint_json_out.status.success());
    let report: Value = serde_json::from_slice(&lint_json_out.stdout).unwrap();
    assert_eq!(report["summary"]["errors"], 1);
    assert_eq!(report["issues"][0]["rule"], "broken-fragment-link");

    // --lint-config disables broken-fragment-link so exit code succeeds.
    let cfg_path =
        std::env::temp_dir().join(format!("sorane-mark-lint-cfg-{}.json", std::process::id()));
    std::fs::write(&cfg_path, r#"{"rules":{"broken-fragment-link":"off"}}"#).unwrap();
    let cfg_out = run_cli(
        &[
            "--lint-json",
            "--lint-config",
            cfg_path.to_str().unwrap(),
            "-",
        ],
        err_doc,
    );
    let _ = std::fs::remove_file(&cfg_path);
    assert!(cfg_out.status.success());
    let cfg_report: Value = serde_json::from_slice(&cfg_out.stdout).unwrap();
    assert_eq!(cfg_report["summary"]["errors"], 0);

    // Conflicting flags are rejected.
    let conflict = run_cli(&["--lint", "--lint-json", "-"], "# Ok\n");
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("either --lint or --lint-json"));

    let orphan_deny = run_cli(&["--deny-warnings", "-"], "# Ok\n");
    assert!(!orphan_deny.status.success());
    assert!(String::from_utf8_lossy(&orphan_deny.stderr).contains("require --lint or --lint-json"));
}

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_temp_dir(name: &str) -> TempDirGuard {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sorane-mark-{name}-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    TempDirGuard(dir)
}

#[test]
fn sarif_log_formats_valid_sarif_2_1_0() {
    let report = lint(
        "# Title\n\n![](img.png)\n\n[broken](#missing)\n",
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    let sarif = sorane_mark::sarif_log(&[("docs/sample.md", &report)]);
    assert_eq!(sarif["version"], "2.1.0");
    assert_eq!(
        sarif["$schema"],
        "https://json.schemastore.org/sarif-2.1.0.json"
    );
    assert_eq!(sarif["runs"][0]["tool"]["driver"]["name"], "sorane-mark");
    let rules = sarif["runs"][0]["tool"]["driver"]["rules"]
        .as_array()
        .unwrap();
    let rule_ids: Vec<&str> = rules.iter().filter_map(|r| r["id"].as_str()).collect();
    assert_eq!(rule_ids, vec!["broken-fragment-link", "missing-image-alt"]);

    let results = sarif["runs"][0]["results"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["ruleId"], "missing-image-alt");
    assert_eq!(results[0]["level"], "warning");
    assert_eq!(
        results[0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "docs/sample.md"
    );
    assert_eq!(
        results[0]["locations"][0]["physicalLocation"]["region"]["startLine"],
        3
    );
    assert_eq!(results[1]["ruleId"], "broken-fragment-link");
    assert_eq!(results[1]["level"], "error");
}

#[test]
fn cli_batch_directory_lint_json_and_sarif() {
    let temp = make_temp_dir("batch-lint");
    let root = &temp.0;
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join(".git/ignored.md"), "# Ignored\n\n[x](#bad)\n").unwrap();
    std::fs::write(root.join("a.md"), "# Top\n\n![](hero.png)\n").unwrap();
    std::fs::write(root.join("sub/b.md"), "# Sub\n\n[bad](#nope)\n").unwrap();

    let root_str = root.to_str().unwrap();

    // --lint directory: warnings + errors across files, skipping .git.
    let lint_out = std::process::Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--lint", root_str])
        .output()
        .unwrap();
    assert!(!lint_out.status.success());
    let text = String::from_utf8(lint_out.stdout).unwrap();
    assert!(!text.contains(".git"), "{text}");
    assert!(
        text.contains("a.md:3:1 warning [missing-image-alt]"),
        "{text}"
    );
    assert!(
        text.contains("sub/b.md:3:1 error [broken-fragment-link]"),
        "{text}"
    );

    // --lint-json aggregates counts per file and overall.
    let json_out = std::process::Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--lint-json", root_str])
        .output()
        .unwrap();
    assert!(!json_out.status.success());
    let parsed: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    assert_eq!(parsed["summary"]["files"], 2);
    assert_eq!(parsed["summary"]["warnings"], 1);
    assert_eq!(parsed["summary"]["errors"], 1);
    assert_eq!(parsed["files"].as_array().unwrap().len(), 2);

    // --lint-sarif across multiple explicit files & stdin.
    let sarif_out = std::process::Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--lint-sarif", root_str])
        .output()
        .unwrap();
    assert!(!sarif_out.status.success());
    let sarif: Value = serde_json::from_slice(&sarif_out.stdout).unwrap();
    assert_eq!(sarif["version"], "2.1.0");
    assert_eq!(sarif["runs"][0]["results"].as_array().unwrap().len(), 2);

    let stdin_sarif = run_cli(&["--lint-sarif", "-"], "# Clean\n\nOk.\n");
    assert!(stdin_sarif.status.success());
    let stdin_json: Value = serde_json::from_slice(&stdin_sarif.stdout).unwrap();
    assert_eq!(
        stdin_json["runs"][0]["results"].as_array().unwrap().len(),
        0
    );

    // Passing warning-only file succeeds without --deny-warnings, fails with it.
    let a_str = root.join("a.md");
    let a_str = a_str.to_str().unwrap();
    let warn_ok = std::process::Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--lint-sarif", a_str])
        .output()
        .unwrap();
    assert!(warn_ok.status.success());
    let warn_denied = std::process::Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--lint-sarif", "--deny-warnings", a_str])
        .output()
        .unwrap();
    assert!(!warn_denied.status.success());

    // Conflicts
    let bad_out_dir = run_cli(&["--lint", "--out-dir", root_str, a_str], "");
    assert!(!bad_out_dir.status.success());
    let bad_multi_stdin = std::process::Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--lint", a_str, "-"])
        .output()
        .unwrap();
    assert!(!bad_multi_stdin.status.success());
}
