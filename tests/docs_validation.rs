// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(all(feature = "standard-fences", feature = "browser-mockups"))]

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use sorane_mark::{RenderOptions, Renderer, Theme, render};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn collect_markdown_files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            (path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("md"))
                .then_some(path)
        })
        .collect();
    files.sort();
    files
}

#[test]
fn docs_pass_gov_accessible_lint_profile_with_zero_warnings() {
    let out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .current_dir(repo_root())
        .args([
            "--no-config",
            "--lint",
            "--lint-profile",
            "gov-accessible",
            "--deny-warnings",
            "docs/",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "docs/ failed gov-accessible lint:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn docs_readme_and_examples_pass_workspace_lint() {
    let out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .current_dir(repo_root())
        .args([
            "--no-config",
            "--lint",
            "--deny-warnings",
            "docs/",
            "README.md",
            "examples/",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "workspace lint failed on docs/, README.md, or examples/:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn all_docs_and_examples_render_with_zero_diagnostics_and_v05_showcase_works() {
    let root = repo_root();
    let mut paths = collect_markdown_files(&root.join("docs"));
    paths.extend(collect_markdown_files(&root.join("examples")));
    paths.push(root.join("README.md"));

    for path in &paths {
        let src = fs::read_to_string(path).unwrap();
        let doc = render(&src, &RenderOptions::default()).unwrap();
        assert!(
            doc.diagnostics.is_empty(),
            "unexpected render diagnostics in {}: {:?}",
            path.display(),
            doc.diagnostics
        );
    }

    let v05_src = fs::read_to_string(root.join("examples/v05-machine-readable.md")).unwrap();
    let v05_doc = render(&v05_src, &RenderOptions::default()).unwrap();
    for expected in [
        "基盤セキュリティ標準カタログ",
        "SA-2026-001",
        "sorane-render-linux-x86_64.tar.gz",
        "デジタル手続標準化モデル法",
        "services.csv",
        "Open Government Data Catalog",
        "pay-flow",
        "checkout-availability",
        "org.example.order.confirmed",
        "Sorane Review Agent",
        "search_sections",
        "sorane-spec-classifier",
    ] {
        assert!(
            v05_doc.html.contains(expected),
            "examples/v05-machine-readable.md HTML missing {expected:?}"
        );
    }

    let light = Theme::light();
    let dark = Theme::dark();
    let dual = Renderer::with_options(&RenderOptions::default())
        .theme_pair(&light, &dark)
        .render(&v05_src)
        .unwrap();
    assert!(
        dual.document.html.contains("<picture><source"),
        "expected <picture> dual-theme switch for Arazzo SVG diagram in v05-machine-readable.md"
    );
}

#[test]
fn docs_llms_txt_matches_fresh_generation() {
    let root = repo_root();
    let committed = fs::read_to_string(root.join("docs/llms.txt")).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .current_dir(&root)
        .args([
            "--no-config",
            "--llms-txt",
            "--site-title",
            "soraneMark Documentation",
            "--site-summary",
            "Complete notation guide, specification fence catalog, theming, AI export, and tooling reference for soraneMark.",
            "docs/",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "llms-txt generation failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let generated = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        generated, committed,
        "docs/llms.txt is stale; regenerate via sorane-render --no-config --llms-txt"
    );
}

#[test]
fn standalone_html_builds_cleanly_for_guide_and_v05_example() {
    let root = repo_root();
    for rel in [
        "docs/sorane-mark-guide.md",
        "examples/v05-machine-readable.md",
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
            .current_dir(&root)
            .args([
                "--no-config",
                "--standalone",
                "--theme",
                "auto",
                "--highlight",
                rel,
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "standalone render failed on {rel}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let html = String::from_utf8(out.stdout).unwrap();
        assert!(
            html.starts_with("<!DOCTYPE html>"),
            "missing DOCTYPE for {rel}"
        );
    }
}

#[cfg(feature = "lsp")]
#[test]
fn notation_guide_documents_every_registered_fence_language() {
    let guide = fs::read_to_string(repo_root().join("docs/sorane-mark-guide.md")).unwrap();
    for spec in sorane_mark::fence_specs() {
        let needle = format!("`{}`", spec.canonical);
        assert!(
            guide.contains(&needle),
            "docs/sorane-mark-guide.md is missing canonical fence language `{}`",
            spec.canonical
        );
    }
}

#[cfg(feature = "specifications")]
#[test]
fn v06_semantic_specs_showcase_validates_end_to_end() {
    let root = repo_root();
    let rel = "examples/v06-semantic-specs.md";
    let src = fs::read_to_string(root.join(rel)).unwrap();
    let opts = RenderOptions::default();

    let doc = render(&src, &opts).unwrap();
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected render diagnostics in {rel}: {:?}",
        doc.diagnostics
    );
    for expected in [
        "デジタル申請手続モデル法",
        "REQ-AUTH-01",
        "申請手数料区分",
        "authz.portal",
        "POL-PORTAL-SUBMIT",
        "住民登録オンライン申請フォーム",
        "自治体オープンデータカタログ",
        "オンライン申請ポータル DPIA",
        "ocds-portal-001",
        "モデル法 目的条項（日英対訳）",
        "href=\"#law-art-1\"",
        "href=\"#req-REQ-AUTH-01\"",
        "href=\"#screen-FORM-RESIDENT\"",
        "href=\"#dataset-DS-PERMITS\"",
        "href=\"#ctrl-CTRL-KMS\"",
        "href=\"#threat-THREAT-LEAK\"",
        "href=\"#ref-ocds-portal-001\"",
        "href=\"#ref-seg-purpose\"",
    ] {
        assert!(
            doc.html.contains(expected),
            "{rel} HTML missing {expected:?}"
        );
    }

    let standalone = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .current_dir(&root)
        .args(["--no-config", "--standalone", rel])
        .output()
        .unwrap();
    assert!(
        standalone.status.success(),
        "standalone failed on {rel}: {}",
        String::from_utf8_lossy(&standalone.stderr)
    );
    let standalone_html = String::from_utf8(standalone.stdout).unwrap();
    for expected in ["application/ld+json", "sorane-skip-link", "@page"] {
        assert!(
            standalone_html.contains(expected),
            "{rel} standalone HTML missing {expected:?}"
        );
    }

    let extracted = sorane_mark::extract_specs(&src, &opts).unwrap();
    assert_eq!(
        extracted.summary.error_specs, 0,
        "extract_specs errors in {rel}: {:#?}",
        extracted.specs
    );
    assert!(extracted.summary.parsed_specs >= 8);

    let graph = sorane_mark::build_spec_graph(&[(rel, &src)], &opts).unwrap();
    assert!(graph.nodes.iter().any(|n| n.defined));
    assert!(!graph.edges.is_empty());

    let verify = sorane_mark::verify_decision_tables(&src, &opts).unwrap();
    assert!(verify.ok, "decision verification failed: {verify:#?}");
    assert_eq!(verify.total_tests, 3);
    assert_eq!(verify.tests_passed, 3);

    let lint = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .current_dir(&root)
        .args([
            "--no-config",
            "--lint",
            "--lint-profile",
            "gov-accessible",
            "--deny-warnings",
            rel,
        ])
        .output()
        .unwrap();
    assert!(
        lint.status.success(),
        "{rel} failed gov-accessible lint:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );
}
