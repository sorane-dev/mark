// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashSet},
    process::Command,
};

use serde_json::Value;
use sorane_mark::{
    DiagnosticKind, HeadingIds, LintOptions, ProjectConfig, RenderOptions, RuleLevel, fix_lint,
    lint, lint_workspace, lint_workspace_with_known_paths, render,
};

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
fn diagnostic_messages_explain_failures_and_serialize_in_json() {
    let md = concat!(
        "# Title {#fig:dup}\n\n",
        "## Second {#fig:dup}\n\n",
        "```qr\n\n```\n\n",
        "```json preview\n{bad}\n```\n\n",
        "```math\n\\frac{1\n```\n\n",
        "See @fig:missing and [[term:unknown]] and [bad](javascript:alert(1)).\n\n",
        "Footnote ref[^fn].\n\n",
        "[^fn]: One\n\n",
        "[^fn]: Two\n",
    );
    let doc = render(md, &RenderOptions::default()).unwrap();
    let find_msg = |kind: DiagnosticKind| {
        doc.diagnostics
            .iter()
            .find(|d| d.kind == kind)
            .and_then(|d| d.message.as_deref())
            .unwrap_or_else(|| panic!("missing diagnostic {kind:?}: {:?}", doc.diagnostics))
    };

    assert!(find_msg(DiagnosticKind::DuplicateLabel).contains("duplicate"));
    assert!(find_msg(DiagnosticKind::InvalidFence).contains("QR data is empty"));
    assert!(!find_msg(DiagnosticKind::InvalidStructuredPreview).is_empty());
    assert!(!find_msg(DiagnosticKind::InvalidMath).is_empty());
    assert!(find_msg(DiagnosticKind::UnresolvedReference).contains("fig:missing"));
    assert!(find_msg(DiagnosticKind::UnknownTerm).contains("unknown"));
    assert!(find_msg(DiagnosticKind::UnsafeUrl).contains("unsafe URL"));
    assert!(find_msg(DiagnosticKind::DuplicateFootnote).contains("fn"));

    let serialized: Value = serde_json::to_value(&doc).unwrap();
    assert!(
        serialized["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| d["message"].as_str().is_some_and(|m| !m.is_empty()))
    );

    let report = lint(md, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(
        report
            .issues
            .iter()
            .any(|i| i.rule == "render-diagnostic" && i.message.contains("QR data is empty"))
    );
}

#[test]
fn lint_workspace_validates_cross_file_markdown_and_wiki_links() {
    let files = [
        (
            "docs/index.md",
            "# Home\n\n- [Setup](guide.md#setup)\n- [Missing File](missing.md)\n- [Bad Frag](guide.md#missing)\n- [External](../outside.md)\n- [[guide#Setup|Guide]]\n- [[UnknownNote]]\n- [[guide#NoSuchSection]]\n",
        ),
        (
            "docs/guide.md",
            "# Guide\n\n## Setup {#setup}\n\n[Back](index.md#home)\n",
        ),
    ];
    let opts = RenderOptions {
        dialect: sorane_mark::InputDialect::Obsidian,
        ..Default::default()
    };
    let report = lint_workspace(&files, &opts, &LintOptions::default()).unwrap();
    let index_issues = &report.files[0].report.issues;
    let rules_and_msgs: Vec<(&str, &str)> = index_issues
        .iter()
        .map(|i| (i.rule.as_str(), i.message.as_str()))
        .collect();
    assert!(
        rules_and_msgs
            .iter()
            .any(|(r, m)| *r == "broken-relative-link" && m.contains("docs/missing.md")),
        "{rules_and_msgs:?}"
    );
    assert!(
        rules_and_msgs
            .iter()
            .any(|(r, m)| *r == "broken-fragment-link" && m.contains("#missing")),
        "{rules_and_msgs:?}"
    );
    assert!(
        rules_and_msgs
            .iter()
            .any(|(r, m)| *r == "broken-relative-link" && m.contains("outside.md")),
        "{rules_and_msgs:?}"
    );
    assert!(
        rules_and_msgs
            .iter()
            .any(|(r, m)| *r == "broken-relative-link" && m.contains("UnknownNote")),
        "{rules_and_msgs:?}"
    );
    assert!(
        rules_and_msgs
            .iter()
            .any(|(r, m)| *r == "broken-fragment-link" && m.contains("#nosuchsection")),
        "{rules_and_msgs:?}"
    );
    assert_eq!(report.files[1].report.summary.errors, 0);

    // Providing `outside.md` in existing_paths clears that cross-link error,
    // and `RuleLevel::Off` disables `broken-relative-link`.
    let existing = HashSet::from(["outside.md".to_owned()]);
    let mut lint_options = LintOptions {
        rules: BTreeMap::from([("broken-relative-link".into(), RuleLevel::Off)]),
        ..LintOptions::default()
    };
    let filtered = lint_workspace_with_known_paths(
        &files,
        &existing,
        &RenderOptions::default(),
        &lint_options,
    )
    .unwrap();
    assert!(
        !filtered.files[0]
            .report
            .issues
            .iter()
            .any(|i| i.rule == "broken-relative-link")
    );
    lint_options.rules.clear();
    let with_existing = lint_workspace_with_known_paths(
        &files,
        &existing,
        &RenderOptions::default(),
        &lint_options,
    )
    .unwrap();
    assert!(
        !with_existing.files[0]
            .report
            .issues
            .iter()
            .any(|i| i.message.contains("outside.md"))
    );

    // CLI `--lint` resolves external relative `.md` links on disk and rejects missing ones.
    let temp = make_temp_dir("ws-cli");
    let root = &temp.0;
    std::fs::create_dir_all(root.join("docs")).unwrap();
    std::fs::write(root.join("outside.md"), "# Outside\n").unwrap();
    std::fs::write(
        root.join("docs/a.md"),
        "# A\n\n[Ext](../outside.md)\n[Broken](nope.md)\n",
    )
    .unwrap();
    std::fs::write(root.join("docs/b.md"), "# B\n\n[Back](a.md#a)\n").unwrap();

    let out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--lint", root.join("docs").to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(!stdout.contains("outside.md"), "{stdout}");
    assert!(
        stdout.contains("broken-relative-link") && stdout.contains("nope.md"),
        "{stdout}"
    );
}

#[test]
fn fix_lint_and_cli_fix_apply_safe_non_destructive_edits() {
    let input = concat!(
        "# Title\n\n",
        "### Skipped {#setup}\n\n",
        "#### Nested\n\n",
        "## Repeat\n\n",
        "## Repeat\n\n",
        "[Jump](#SETUP)\n\n",
        "![](pic.png)\n\n",
        "```qr\nhttps://example.org\n```\n",
    );
    let fixed = fix_lint(input, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(fixed.source.contains("## Skipped {#setup}"));
    assert!(fixed.source.contains("### Nested"));
    assert!(fixed.source.contains("## Repeat {#repeat-2}"));
    assert!(fixed.source.contains("[Jump](#setup)"));
    assert!(fixed.source.contains("![Image](pic.png)"));
    assert!(fixed.source.contains("```qr alt=\"QR code\""));
    assert_eq!(fixed.remaining.summary.errors, 0);
    assert!(
        !fixed.remaining.issues.iter().any(|i| matches!(
            i.rule.as_str(),
            "heading-level-skip"
                | "broken-fragment-link"
                | "missing-image-alt"
                | "missing-diagram-alt"
        )),
        "{:?}",
        fixed.remaining.issues
    );

    // CLI `--lint --fix` modifies files in-place cleanly.
    let temp = make_temp_dir("cli-fix");
    let file = temp.0.join("guide.md");
    std::fs::write(
        &file,
        "# Guide\n\n### Intro\n\n![](img.png)\n\n```qr\nhttps://example.org\n```\n",
    )
    .unwrap();
    let fix_out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--lint", "--fix", "--deny-warnings", file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        fix_out.status.success(),
        "stderr={}\nstdout={}",
        String::from_utf8_lossy(&fix_out.stderr),
        String::from_utf8_lossy(&fix_out.stdout)
    );
    let stderr = String::from_utf8(fix_out.stderr).unwrap();
    assert!(stderr.contains("Fixed 3 issue(s)"), "{stderr}");

    let updated = std::fs::read_to_string(&file).unwrap();
    assert!(updated.contains("## Intro"));
    assert!(updated.contains("![Image](img.png)"));
    assert!(updated.contains("alt=\"QR code\""));
}

#[test]
fn project_config_toml_parsing_discovery_and_cli_precedence() {
    let valid = r#"
theme = "assets/themes/dark.yaml"

[options]
heading_ids = "docs"

[lint.rules]
generic-link-text = "off"

[standalone]
print_styles = false
"#;
    let parsed = ProjectConfig::from_toml(valid).unwrap();
    assert_eq!(parsed.theme.as_deref(), Some("assets/themes/dark.yaml"));
    assert_eq!(parsed.options.unwrap().heading_ids, HeadingIds::Docs);
    assert_eq!(
        parsed.lint.unwrap().rules.get("generic-link-text"),
        Some(&RuleLevel::Off)
    );
    assert!(!parsed.standalone.unwrap().print_styles);

    assert!(
        ProjectConfig::from_toml(
            "theme = \"a.yaml\"\ntheme_tokens_css = \"a.css\"\ntheme_tokens_json = \"a.json\""
        )
        .is_err()
    );
    assert!(ProjectConfig::from_toml("theme_tokens_css = \"a.css\"").is_err());

    let temp = make_temp_dir("proj-config");
    let root = &temp.0;
    let sub = root.join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(
        root.join("theme.yaml"),
        "colors:\n  surface: '#112233'\n  text: '#ffffff'\n",
    )
    .unwrap();
    std::fs::write(
        root.join("sorane-mark.toml"),
        "theme = \"theme.yaml\"\n\n[options]\nheading_ids = \"docs\"\n\n[lint.rules]\ngeneric-link-text = \"off\"\n",
    )
    .unwrap();
    let page = sub.join("page.md");
    std::fs::write(&page, "# Title\n\n## A - B\n\n[here](#a---b)\n").unwrap();

    // Discovers parent sorane-mark.toml automatically (uses docs IDs `a---b` and theme `#112233`).
    let rendered = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .arg(page.to_str().unwrap())
        .output()
        .unwrap();
    assert!(
        rendered.status.success(),
        "{}",
        String::from_utf8_lossy(&rendered.stderr)
    );
    let html = String::from_utf8(rendered.stdout).unwrap();
    assert!(html.contains("#112233"), "{html}");
    assert!(html.contains(r##"id="a---b""##), "{html}");

    // `--lint` respects [lint] in sorane-mark.toml without choking on `theme = "theme.yaml"`.
    let linted = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--lint", "--deny-warnings", page.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        linted.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&linted.stdout),
        String::from_utf8_lossy(&linted.stderr)
    );

    // `--no-config` ignores parent sorane-mark.toml (sites ID `a-b`, no theme).
    let no_cfg = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--no-config", page.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(no_cfg.status.success());
    let no_cfg_html = String::from_utf8(no_cfg.stdout).unwrap();
    assert!(!no_cfg_html.contains("#112233"), "{no_cfg_html}");
    assert!(no_cfg_html.contains(r##"id="a-b""##), "{no_cfg_html}");
}
