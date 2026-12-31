// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use sorane_mark::{
    AiMarkdownOptions, LlmsOptions, ProjectConfig, RenderOptions, estimate_tokens,
    export_ai_markdown, generate_llms_full_txt, generate_llms_txt, llms_entry_from_source,
};

fn fixture_path(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ai_export")
        .join(rel)
}

fn fixture_options() -> RenderOptions {
    let mut opts = RenderOptions::default();
    opts.includes.insert(
        "snippets/notice.md".to_owned(),
        fs::read_to_string(fixture_path("snippets/notice.md")).unwrap(),
    );
    opts
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sorane-mark-{prefix}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn library_ai_export_and_llms_generation_against_fixtures() {
    let options = fixture_options();
    let guide_src = fs::read_to_string(fixture_path("guide.md")).unwrap();
    let auth_src = fs::read_to_string(fixture_path("api/auth.md")).unwrap();
    let changelog_src = fs::read_to_string(fixture_path("CHANGELOG.md")).unwrap();

    let exported = export_ai_markdown(&guide_src, &options, &AiMarkdownOptions::default()).unwrap();
    assert_eq!(exported.title, "Public Administration Spec Guide");
    assert_eq!(
        exported.description.as_deref(),
        Some("Machine-readable guide for external partners and AI agents.")
    );
    assert!(exported.estimated_tokens > 0);
    // Front matter & external-filtered editions are stripped.
    assert!(!exported.markdown.contains("release: \"0.5\""));
    assert!(!exported.markdown.contains("DO NOT PUBLISH"));
    assert!(!exported.markdown.contains("Confidential token rotation"));
    assert!(exported.markdown.contains(r"\[REDACTED\]"));
    assert!(!exported.markdown.contains("Ignored Snippet Title"));
    // Includes, variables, CriticMarkup, MyST callouts & layout containers resolved cleanly.
    assert!(exported.markdown.contains("schema 0.5"));
    assert!(
        exported
            .markdown
            .contains("運用ガイド 0.5 準拠の共有注記です。")
    );
    assert!(exported.markdown.contains("および追加案内"));
    assert!(!exported.markdown.contains("および廃止事項"));
    assert!(exported.markdown.contains("**CLI**"));
    assert!(exported.markdown.contains("**HTTP**"));
    assert!(exported.markdown.contains("Left column guidance."));
    assert!(!exported.markdown.contains(":::tabs"));
    assert!(!exported.markdown.contains(":::columns"));
    // Structured policy fence expanded, normal Rust fence kept intact.
    assert!(exported.markdown.contains("POL-01"));
    assert!(exported.markdown.contains("Machine Readable Docs"));
    assert!(!exported.markdown.contains("```policy"));
    assert!(
        exported
            .markdown
            .contains("```rust\npub fn render_example()")
    );

    // Opting out preserves front matter, structured fences, and layout containers.
    let kept = export_ai_markdown(
        &guide_src,
        &options,
        &AiMarkdownOptions {
            include_front_matter: true,
            expand_structured_fences: false,
            strip_layout_containers: false,
            normalize_blank_lines: true,
            strict_public_gate: false,
        },
    )
    .unwrap();
    assert!(
        kept.markdown
            .starts_with("---\ntitle: Public Administration Spec Guide")
    );
    assert!(kept.markdown.contains("```policy"));
    assert!(kept.markdown.contains(":::tabs"));

    // Build llms.txt & llms-full.txt across fixtures.
    let llms_opts = LlmsOptions {
        title: "Government Specs".into(),
        summary: Some("Public AI-ready reference.".into()),
        base_url: Some("https://docs.example.gov/".into()),
        ..Default::default()
    };
    let (e_guide, _) =
        llms_entry_from_source("guide.md", &guide_src, &options, &llms_opts).unwrap();
    let (e_auth, auth_doc) =
        llms_entry_from_source("api/auth.md", &auth_src, &options, &llms_opts).unwrap();
    let (e_changelog, _) =
        llms_entry_from_source("CHANGELOG.md", &changelog_src, &options, &llms_opts).unwrap();

    assert_eq!(e_auth.title, "API Authentication");
    assert_eq!(e_auth.section.as_deref(), Some("Api"));
    assert!(
        auth_doc
            .markdown
            .contains("$$\ntokens = ceil(ascii / 4) + non_ascii\n$$")
    );
    assert!(
        e_auth.estimated_tokens
            >= estimate_tokens("政府ポータルAPIの認証およびトークン見積りの仕様です。")
    );
    assert!(e_changelog.optional);

    let llms_txt = generate_llms_txt(&[e_guide, e_auth, e_changelog], &llms_opts);
    assert!(llms_txt.starts_with("# Government Specs\n\n> Public AI-ready reference.\n"));
    assert!(llms_txt.contains("## Guides\n\n- [Public Administration Spec Guide](https://docs.example.gov/guide.md): Machine-readable guide for external partners and AI agents.\n"));
    assert!(llms_txt.contains("## Api\n\n- [API Authentication](https://docs.example.gov/api/auth.md): 政府ポータルAPIの認証およびトークン見積りの仕様です。\n"));
    assert!(llms_txt.contains("## Optional\n\n- [Changelog](https://docs.example.gov/CHANGELOG.md): Summary of notable release history and migration notes.\n"));

    let full_txt = generate_llms_full_txt(
        &[
            ("guide.md", &guide_src),
            ("api/auth.md", &auth_src),
            ("CHANGELOG.md", &changelog_src),
        ],
        &options,
        &llms_opts,
    )
    .unwrap();
    assert!(full_txt.contains("Source: https://docs.example.gov/guide.md"));
    assert!(full_txt.contains("Source: https://docs.example.gov/api/auth.md"));
    assert!(full_txt.contains("Source: https://docs.example.gov/CHANGELOG.md"));
    assert!(!full_txt.contains("DO NOT PUBLISH"));
}

#[test]
fn project_config_parses_llms_and_profile_overrides() {
    let cfg = ProjectConfig::from_toml(
        r#"
[llms]
title = "Root Title"
base_url = "https://root.example.gov"

[llms.ai_markdown]
expand_structured_fences = true

[profiles.raw.llms]
title = "Raw Title"

[profiles.raw.llms.ai_markdown]
expand_structured_fences = false
keep_front_matter_invalid = false
"#,
    );
    assert!(cfg.is_err());

    let valid = ProjectConfig::from_toml(
        r#"
[llms]
title = "Root Title"
base_url = "https://root.example.gov"

[llms.ai_markdown]
expand_structured_fences = true

[profiles.raw.llms]
title = "Raw Title"

[profiles.raw.llms.ai_markdown]
expand_structured_fences = false
include_front_matter = true
"#,
    )
    .unwrap();
    let prof = valid.resolve_profile("raw").unwrap();
    let llms = prof.llms.unwrap();
    assert_eq!(llms.title, "Raw Title");
    assert_eq!(llms.base_url.as_deref(), Some("https://root.example.gov"));
    assert!(!llms.ai_markdown.expand_structured_fences);
    assert!(llms.ai_markdown.include_front_matter);
}

#[test]
fn cli_supports_ai_markdown_llms_and_static_site_md_mirrors() {
    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let guide = fixture_path("guide.md");

    let ai_out = Command::new(bin)
        .args(["--no-config", "--ai-markdown"])
        .arg(&guide)
        .output()
        .unwrap();
    assert!(
        ai_out.status.success(),
        "{}",
        String::from_utf8_lossy(&ai_out.stderr)
    );
    let ai_stdout = String::from_utf8(ai_out.stdout).unwrap();
    assert!(ai_stdout.contains("POL-01"));
    assert!(!ai_stdout.contains("```policy"));
    assert!(!ai_stdout.contains("title: Public Administration Spec Guide"));
    assert!(ai_stdout.contains("運用ガイド 0.5 準拠の共有注記です。"));

    let raw_fences = Command::new(bin)
        .args([
            "--no-config",
            "--ai-markdown",
            "--no-expand-fences",
            "--keep-front-matter",
            "--keep-layout-containers",
        ])
        .arg(&guide)
        .output()
        .unwrap();
    assert!(
        raw_fences.status.success(),
        "{}",
        String::from_utf8_lossy(&raw_fences.stderr)
    );
    let raw_stdout = String::from_utf8(raw_fences.stdout).unwrap();
    assert!(raw_stdout.starts_with("---\ntitle: Public Administration Spec Guide"));
    assert!(raw_stdout.contains("```policy"));
    assert!(raw_stdout.contains(":::tabs"));

    // Directory --llms-txt & --llms-full-txt to stdout.
    let fixture_dir = fixture_path("");
    let llms_stdout = Command::new(bin)
        .args(["--no-config", "--llms-txt", "--site-title", "Fixtures"])
        .arg(&fixture_dir)
        .output()
        .unwrap();
    assert!(
        llms_stdout.status.success(),
        "{}",
        String::from_utf8_lossy(&llms_stdout.stderr)
    );
    let llms_text = String::from_utf8(llms_stdout.stdout).unwrap();
    assert!(llms_text.starts_with("# Fixtures\n"));
    assert!(llms_text.contains("[Public Administration Spec Guide](guide.md)"));
    assert!(llms_text.contains("[API Authentication](api/auth.md)"));
    assert!(llms_text.contains("## Optional"));

    let full_stdout = Command::new(bin)
        .args(["--no-config", "--llms-full-txt"])
        .arg(&fixture_dir)
        .output()
        .unwrap();
    assert!(
        full_stdout.status.success(),
        "{}",
        String::from_utf8_lossy(&full_stdout.stderr)
    );
    let full_text = String::from_utf8(full_stdout.stdout).unwrap();
    assert!(full_text.contains("Source: api/auth.md"));
    assert!(full_text.contains("Source: guide.md"));

    // Full static AI-ready site build: HTML + .md mirrors + llms.txt + llms-full.txt.
    let site_out = TempDir::new("ai-site");
    let build = Command::new(bin)
        .args([
            "--no-config",
            "--standalone",
            "--md-mirrors",
            "--llms-txt",
            "--llms-full-txt",
            "--site-title",
            "Gov Portal",
            "--site-summary",
            "Official machine-readable specs",
            "--base-url",
            "https://docs.example.gov",
            "--jobs",
            "2",
            "--out-dir",
        ])
        .arg(site_out.path())
        .arg(&fixture_dir)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    assert!(site_out.path().join("guide.html").is_file());
    assert!(site_out.path().join("guide.md").is_file());
    assert!(site_out.path().join("api/auth.html").is_file());
    assert!(site_out.path().join("api/auth.md").is_file());
    assert!(site_out.path().join("CHANGELOG.html").is_file());
    assert!(site_out.path().join("CHANGELOG.md").is_file());
    assert!(site_out.path().join("llms.txt").is_file());
    assert!(site_out.path().join("llms-full.txt").is_file());

    let built_guide_html = fs::read_to_string(site_out.path().join("guide.html")).unwrap();
    let built_guide_md = fs::read_to_string(site_out.path().join("guide.md")).unwrap();
    let built_llms = fs::read_to_string(site_out.path().join("llms.txt")).unwrap();
    let built_llms_full = fs::read_to_string(site_out.path().join("llms-full.txt")).unwrap();
    assert!(built_guide_html.starts_with("<!DOCTYPE html>"));
    assert!(!built_guide_md.contains("DO NOT PUBLISH"));
    assert!(built_guide_md.contains("POL-01"));
    assert!(built_llms.starts_with("# Gov Portal\n\n> Official machine-readable specs\n"));
    assert!(built_llms.contains("https://docs.example.gov/api/auth.md"));
    assert!(built_llms_full.contains("Source: https://docs.example.gov/guide.md"));

    // Pure --llms-txt --llms-full-txt --out-dir must NOT emit .html files.
    let pure_llms_out = TempDir::new("pure-llms");
    let pure = Command::new(bin)
        .args(["--no-config", "--llms-txt", "--llms-full-txt", "--out-dir"])
        .arg(pure_llms_out.path())
        .arg(&fixture_dir)
        .output()
        .unwrap();
    assert!(
        pure.status.success(),
        "{}",
        String::from_utf8_lossy(&pure.stderr)
    );
    assert!(pure_llms_out.path().join("llms.txt").is_file());
    assert!(pure_llms_out.path().join("llms-full.txt").is_file());
    assert!(!pure_llms_out.path().join("guide.html").exists());
    assert!(!pure_llms_out.path().join("guide.md").exists());

    // Error flag combinations.
    let both_stdout = Command::new(bin)
        .args(["--no-config", "--llms-txt", "--llms-full-txt"])
        .arg(&fixture_dir)
        .output()
        .unwrap();
    assert!(!both_stdout.status.success());

    let mirror_no_out = Command::new(bin)
        .args(["--no-config", "--md-mirrors"])
        .arg(&fixture_dir)
        .output()
        .unwrap();
    assert!(!mirror_no_out.status.success());

    let title_no_llms = Command::new(bin)
        .args(["--no-config", "--site-title", "X"])
        .arg(&guide)
        .output()
        .unwrap();
    assert!(!title_no_llms.status.success());

    let standalone_llms_no_out = Command::new(bin)
        .args(["--no-config", "--standalone", "--llms-txt"])
        .arg(&fixture_dir)
        .output()
        .unwrap();
    assert!(!standalone_llms_no_out.status.success());
}
