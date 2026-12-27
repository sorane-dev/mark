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

#[test]
fn typesetting_samples_validate_end_to_end() {
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(prefix: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let id = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("{prefix}-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let root = repo_root();
    let showcase = "examples/typesetting-and-editors.md";
    let showcase_src = fs::read_to_string(root.join(showcase)).unwrap();
    let showcase_doc = render(&showcase_src, &RenderOptions::default()).unwrap();
    assert!(
        showcase_doc.diagnostics.is_empty(),
        "unexpected render diagnostics in {showcase}: {:?}",
        showcase_doc.diagnostics
    );

    let lint = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .current_dir(&root)
        .args([
            "--no-config",
            "--lint",
            "--lint-profile",
            "gov-accessible",
            "--deny-warnings",
            showcase,
        ])
        .output()
        .unwrap();
    assert!(
        lint.status.success(),
        "{showcase} failed gov-accessible lint:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&lint.stdout),
        String::from_utf8_lossy(&lint.stderr)
    );

    let standalone = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .current_dir(&root)
        .args([
            "--no-config",
            "--standalone",
            "--title-page",
            "--inline-footnotes",
            "--sectionize",
            "--page-size",
            "B5",
            "--spread",
            "--target-counter-pages",
            "--css-layer",
            showcase,
        ])
        .output()
        .unwrap();
    assert!(
        standalone.status.success(),
        "standalone paged render failed on {showcase}: {}",
        String::from_utf8_lossy(&standalone.stderr)
    );
    let standalone_html = String::from_utf8(standalone.stdout).unwrap();
    for expected in [
        "sorane-titlepage",
        "@layer sorane-base {",
        "size: B5;",
        "@page :left",
        "target-counter(",
        "class=\"footnote\"",
        "<section class=\"level1\">",
        "role=\"doc-colophon\"",
    ] {
        assert!(
            standalone_html.contains(expected),
            "{showcase} standalone HTML missing {expected:?}"
        );
    }

    let typst = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .current_dir(&root)
        .args([
            "--no-config",
            "--typst",
            "--typst-paper",
            "jis-b5",
            showcase,
        ])
        .output()
        .unwrap();
    assert!(
        typst.status.success(),
        "typst export failed on {showcase}: {}",
        String::from_utf8_lossy(&typst.stderr)
    );
    let typst_out = String::from_utf8(typst.stdout).unwrap();
    for expected in [
        "#set document(",
        "#set page(paper: \"jis-b5\")",
        "#outline()",
        "#footnote[",
        "#pagebreak(to: \"odd\")",
    ] {
        assert!(
            typst_out.contains(expected),
            "{showcase} Typst export missing {expected:?}"
        );
    }

    let book_dir = root.join("examples/publication-book");
    for md_path in collect_markdown_files(&book_dir) {
        let src = fs::read_to_string(&md_path).unwrap();
        let doc = render(&src, &RenderOptions::default()).unwrap();
        assert!(
            doc.diagnostics.is_empty(),
            "unexpected render diagnostics in {}: {:?}",
            md_path.display(),
            doc.diagnostics
        );
    }

    let tmp = TempDir::new("sorane-book-sample");
    let viv = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .current_dir(&root)
        .args([
            "--vivliostyle",
            "--out-dir",
            tmp.0.to_str().unwrap(),
            book_dir.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        viv.status.success(),
        "vivliostyle export failed on examples/publication-book:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&viv.stdout),
        String::from_utf8_lossy(&viv.stderr)
    );

    let manifest_raw = fs::read_to_string(tmp.0.join("publication.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest_raw).unwrap();
    let urls: Vec<&str> = manifest["readingOrder"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["url"].as_str().unwrap())
        .collect();
    assert_eq!(
        urls,
        vec![
            "toc.html",
            "01-introduction.html",
            "02-layout-and-notes.html",
            "03-colophon.html"
        ]
    );
    assert!(tmp.0.join("vivliostyle.config.js").is_file());
    assert!(tmp.0.join("toc.html").is_file());
    let shared_css = fs::read_to_string(tmp.0.join("sorane-mark.css")).unwrap();
    assert!(shared_css.contains("@layer sorane-base {"));
    assert!(shared_css.contains("size: B5;"));
    for ch in [
        "01-introduction.html",
        "02-layout-and-notes.html",
        "03-colophon.html",
    ] {
        let html = fs::read_to_string(tmp.0.join(ch)).unwrap();
        assert!(
            html.contains("<link rel=\"stylesheet\" href=\"sorane-mark.css\">"),
            "{ch}"
        );
        assert!(html.contains("<section class=\"level1\">"), "{ch}");
    }
    let ch2 = fs::read_to_string(tmp.0.join("02-layout-and-notes.html")).unwrap();
    assert!(
        ch2.contains("class=\"footnote\""),
        "expected inline footnote in 02-layout-and-notes.html"
    );
}

#[cfg(feature = "specifications")]
#[test]
fn identity_security_and_ops_showcase_validates_end_to_end() {
    let root = repo_root();
    let rel = "examples/identity-security-and-ops.md";
    let src = fs::read_to_string(root.join(rel)).unwrap();
    let opts = RenderOptions::default();

    let doc = render(&src, &opts).unwrap();
    assert!(
        doc.diagnostics.is_empty(),
        "unexpected render diagnostics in {rel}: {:?}",
        doc.diagnostics
    );

    for expected in [
        "Credential URI の EBNF 構文図",
        "wallet-envelope",
        "CN=wallet.sorane.example",
        "ML-DSA-65",
        "Verified in _sd",
        "Hanako",
        "did:web:issuer.sorane.example",
        "ResidentCardCredential",
        "security@sorane.example",
        "GHSA-2026-sorane-0001",
        "T1552.004",
        "SignCredentialsOnly",
        "wallet-bastion",
        "WalletIssuanceLatencyHigh",
        "Public Portal Redaction Overlay",
        "wallet.issueCredential",
        "3/3 Supports (100%)",
    ] {
        assert!(
            doc.html.contains(expected),
            "{rel} HTML missing {expected:?}"
        );
    }

    // Dual-theme <picture> switch across all 8 diagram fences (ebnf, cddl, gitlab-ci,
    // github-actions, docker-compose, k8s, wireguard, otel-collector)
    let light = Theme::light();
    let dark = Theme::dark();
    let dual = Renderer::with_options(&opts)
        .theme_pair(&light, &dark)
        .render(&src)
        .unwrap();
    assert!(
        dual.document.html.matches("<picture><source").count() >= 8,
        "expected >= 8 dual-theme <picture> blocks in {rel}"
    );

    let extracted = sorane_mark::extract_specs(&src, &opts).unwrap();
    assert!(
        extracted.specs.len() >= 18,
        "expected >= 18 extracted spec blocks in {rel}, got {}",
        extracted.specs.len()
    );

    let lint_out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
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
        lint_out.status.success(),
        "{rel} failed gov-accessible lint:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&lint_out.stdout),
        String::from_utf8_lossy(&lint_out.stderr)
    );
}
