// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

use serde_json::Value;
use sorane_mark::{
    Audience, BASE_CSS, ChunkOptions, CriticMarkup, GlossaryTerm, HeadingIds, RenderOptions,
    ResolveOptions, StandaloneOptions, Theme, chunk, render_standalone, resolve_markdown,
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
fn chunk_enforces_editions_revisions_and_variables_before_splitting() {
    let source = concat!(
        "---\n",
        "title: 申請手順\n",
        "vars:\n",
        "  ver: \"2.1\"\n",
        "---\n\n",
        "前文の案内です。\n\n",
        "# 手続き\n\n",
        "## {申請|しんせい}の流れ\n\n",
        "版 {{vars.ver}} で {++新設++}{--旧設--} の [redacted: SECRET_KEY_123] と [[term:receipt]] と [ガイド](guide.md)。\n\n",
        ":::internal-only\n",
        "社内限定の秘密手順 INTERNAL_ONLY_MARKER。\n",
        ":::\n\n",
        "### 詳細ステップ\n\n",
        "==重要==な手順です。\n",
    );

    let mut options = RenderOptions::default();
    options.glossary.insert(
        "receipt".into(),
        GlossaryTerm {
            title: "受付票".into(),
            href: "/glossary/receipt".into(),
            description: None,
        },
    );

    let external = chunk(source, &options, &ChunkOptions::default()).unwrap();
    assert_eq!(external.audience, Some(Audience::External));
    assert_eq!(external.chunks.len(), 4);

    // Preamble
    assert_eq!(external.chunks[0].id, "preamble");
    assert_eq!(external.chunks[0].heading_id, None);
    assert!(external.chunks[0].heading_path.is_empty());
    assert_eq!(external.chunks[0].text, "前文の案内です。");

    // h1
    assert_eq!(external.chunks[1].heading_id.as_deref(), Some("手続き"));
    assert_eq!(external.chunks[1].level, Some(1));
    assert_eq!(external.chunks[1].heading_path, vec!["手続き"]);

    // h2 with ruby, vars, critic accept, redaction, glossary, wikilink
    let h2 = &external.chunks[2];
    assert_eq!(h2.level, Some(2));
    assert_eq!(h2.heading_path, vec!["手続き", "申請の流れ"]);
    assert!(
        h2.text
            .contains("版 2.1 で 新設 の [REDACTED] と 受付票 と ガイド")
    );
    assert!(!h2.text.contains("SECRET_KEY_123"));
    assert!(!h2.text.contains("INTERNAL_ONLY_MARKER"));
    assert!(!h2.markdown.contains("INTERNAL_ONLY_MARKER"));
    assert!(!h2.text.contains("旧設"));

    // h3
    let h3 = &external.chunks[3];
    assert_eq!(h3.level, Some(3));
    assert_eq!(
        h3.heading_path,
        vec!["手続き", "申請の流れ", "詳細ステップ"]
    );
    assert!(h3.text.contains("重要な手順です。"));

    // Internal + Reject edition recovers deleted text and internal-only content.
    let internal_opts = RenderOptions {
        audience: Some(Audience::Internal),
        critic_markup: CriticMarkup::Reject,
        ..options
    };
    let internal = chunk(source, &internal_opts, &ChunkOptions::default()).unwrap();
    assert!(internal.chunks[2].text.contains("SECRET_KEY_123"));
    assert!(internal.chunks[2].text.contains("INTERNAL_ONLY_MARKER"));
    assert!(internal.chunks[2].text.contains("旧設"));
    assert!(!internal.chunks[2].text.contains("新設"));
}

#[test]
fn chunk_respects_heading_profiles_max_heading_level_and_code_stripping() {
    let source = concat!(
        "## 受付\n\n",
        "本文1。\n\n",
        "### サブ節\n\n",
        "```rust\nfn secret_code() {}\n```\n\n",
        "## 受付\n\n",
        "本文2。\n",
    );

    let docs = chunk(
        source,
        &RenderOptions {
            heading_ids: HeadingIds::Docs,
            ..RenderOptions::default()
        },
        &ChunkOptions {
            max_chars: None,
            max_heading_level: 2,
            include_code_in_text: false,
            ..ChunkOptions::default()
        },
    )
    .unwrap();

    assert_eq!(docs.chunks.len(), 2);
    assert_eq!(docs.chunks[0].id, "受付");
    // h3 stays inside h2 when max_heading_level == 2.
    assert!(docs.chunks[0].text.contains("サブ節"));
    assert!(!docs.chunks[0].text.contains("secret_code"));
    // Docs duplicate suffix starts at -1.
    assert_eq!(docs.chunks[1].id, "受付-1");
}

#[test]
fn chunk_splits_oversized_sections_at_block_boundaries_without_breaking_fences() {
    let source = concat!(
        "# ガイド\n\n",
        "最初の段落は十分な長さを持つテスト用の文章です。\n\n",
        "```sh\necho 'line 1'\necho 'line 2'\n```\n\n",
        "最後の段落も別のチャンクに分割される長さです。\n",
    );

    let out = chunk(
        source,
        &RenderOptions::default(),
        &ChunkOptions {
            max_chars: Some(36),
            max_heading_level: 6,
            include_code_in_text: true,
            ..ChunkOptions::default()
        },
    )
    .unwrap();

    assert!(out.chunks.len() >= 2, "{:?}", out.chunks);
    for (idx, item) in out.chunks.iter().enumerate() {
        assert_eq!(item.index, idx);
        assert_eq!(item.id, format!("ガイド#{}", idx + 1));
        assert_eq!(item.heading_id.as_deref(), Some("ガイド"));
        assert_eq!(item.heading_path, vec!["ガイド"]);
        assert_eq!(item.char_count, item.text.chars().count());
    }
    // Verify fenced code block stays intact inside a single chunk.
    let code_chunk = out
        .chunks
        .iter()
        .find(|c| c.markdown.contains("```sh"))
        .expect("code chunk");
    assert!(code_chunk.markdown.contains("echo 'line 2'\n```"));
    assert!(code_chunk.span.line >= 3);
}

#[test]
fn resolve_markdown_filters_editions_expands_vars_and_preserves_code_blank_lines() {
    let source = concat!(
        "---\n",
        "title: 手順\n",
        "vars:\n",
        "  name: 窓口\n",
        "---\n\n",
        ":::internal-only\n",
        "非公開\n",
        ":::\n\n\n\n",
        "{{vars.name}} の {++最新++}{--古い--} 案内。\n\n",
        "```txt\nline1\n\n\nline2\n```\n",
    );

    let resolved = resolve_markdown(
        source,
        &RenderOptions::default(),
        &ResolveOptions::default(),
    )
    .unwrap();
    assert!(!resolved.contains("title: 手順"));
    assert!(!resolved.contains("非公開"));
    assert!(resolved.starts_with("窓口 の 最新 案内。\n\n```txt\nline1\n\n\nline2\n```\n"));

    let with_fm = resolve_markdown(
        source,
        &RenderOptions::default(),
        &ResolveOptions {
            include_front_matter: true,
            normalize_blank_lines: true,
            ..ResolveOptions::default()
        },
    )
    .unwrap();
    assert!(with_fm.starts_with("---\ntitle: 手順\n"));
    assert!(with_fm.contains("窓口 の 最新 案内。"));
}

#[test]
fn render_standalone_builds_complete_html_with_print_styles_and_theme() {
    let ja_doc = "---\ntitle: 窓口 <案内>\n---\n\n# 見出し\n\n本文です。\n";
    let html = render_standalone(
        ja_doc,
        &RenderOptions::default(),
        None,
        &StandaloneOptions::default(),
    )
    .unwrap();
    assert!(html.starts_with("<!DOCTYPE html>\n<html lang=\"ja\">"));
    assert!(html.contains("<title>窓口 &lt;案内&gt;</title>"));
    assert!(html.contains(BASE_CSS));
    assert!(html.contains("@media print"));
    assert!(html.contains("<main class=\"sorane-document\">"));

    // English heading fallback + disabled print styles + explicit override.
    let en_doc = "# Getting Started\n\nHello world.\n";
    let no_print = render_standalone(
        en_doc,
        &RenderOptions::default(),
        None,
        &StandaloneOptions {
            title: None,
            lang: None,
            print_styles: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(no_print.starts_with("<!DOCTYPE html>\n<html lang=\"en\">"));
    assert!(no_print.contains("<title>Getting Started</title>"));
    assert!(!no_print.contains("@media print"));

    // Theme CSS is embedded when Theme is supplied.
    let theme = Theme::from_yaml("colors:\n  primary: \"#1d4ed8\"\n").unwrap();
    let themed = render_standalone(
        en_doc,
        &RenderOptions::default(),
        Some(&theme),
        &StandaloneOptions {
            title: Some("Custom".into()),
            lang: Some("en-US".into()),
            print_styles: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(themed.contains("<html lang=\"en-US\">"));
    assert!(themed.contains("<title>Custom</title>"));
    assert!(themed.contains("#1d4ed8"));

    let dark_theme =
        Theme::from_yaml("colors:\n  surface: \"#0f172a\"\n  text: \"#f8fafc\"\n").unwrap();
    let dark_standalone = render_standalone(
        en_doc,
        &RenderOptions::default(),
        Some(&dark_theme),
        &StandaloneOptions::default(),
    )
    .unwrap();
    let body_pos = dark_standalone
        .find("body { background: #0f172a; color: #f8fafc; }")
        .expect("dark body override");
    let print_pos = dark_standalone.find("@media print").expect("print rules");
    assert!(body_pos < print_pos, "{dark_standalone}");
}

#[test]
fn cli_multi_output_flags_work_and_reject_conflicts() {
    let source =
        "---\ntitle: Guide\nvars:\n  env: prod\n---\n\n# Intro\n\n## Sub\n\nEnv {{vars.env}}.\n";

    // --chunks-json
    let chunks_out = run_cli(
        &[
            "--chunks-json",
            "--max-chunk-chars",
            "100",
            "--max-heading-level",
            "2",
            "-",
        ],
        source,
    );
    assert!(
        chunks_out.status.success(),
        "{}",
        String::from_utf8_lossy(&chunks_out.stderr)
    );
    let parsed: Value = serde_json::from_slice(&chunks_out.stdout).unwrap();
    assert_eq!(parsed["chunks"].as_array().unwrap().len(), 2);
    assert_eq!(parsed["chunks"][1]["text"], "Sub\nEnv prod.");

    // --resolved-markdown --keep-front-matter
    let resolved_out = run_cli(&["--resolved-markdown", "--keep-front-matter", "-"], source);
    assert!(resolved_out.status.success());
    let resolved_str = String::from_utf8(resolved_out.stdout).unwrap();
    assert!(resolved_str.starts_with("---\ntitle: Guide"));
    assert!(resolved_str.contains("Env prod."));

    // --standalone --no-print-styles --theme
    let theme_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/themes/dads.yaml");
    let tokens_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("node_modules/@digital-go-jp/design-tokens/dist/tokens.css");
    let mut standalone_args = vec!["--standalone", "--no-print-styles"];
    if theme_path.exists() && tokens_path.exists() {
        standalone_args.extend([
            "--theme",
            theme_path.to_str().unwrap(),
            "--theme-tokens-css",
            tokens_path.to_str().unwrap(),
        ]);
    }
    standalone_args.push("-");
    let standalone_out = run_cli(&standalone_args, source);
    assert!(
        standalone_out.status.success(),
        "{}",
        String::from_utf8_lossy(&standalone_out.stderr)
    );
    let html = String::from_utf8(standalone_out.stdout).unwrap();
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(!html.contains("@media print"));

    // Invalid flag combinations
    let bad_chunk_flag = run_cli(&["--max-chunk-chars", "50", "-"], source);
    assert!(!bad_chunk_flag.status.success());
    let bad_fm = run_cli(&["--keep-front-matter", "-"], source);
    assert!(!bad_fm.status.success());
    let bad_print = run_cli(&["--no-print-styles", "-"], source);
    assert!(!bad_print.status.success());
    let conflict = run_cli(&["--standalone", "--json", "-"], source);
    assert!(!conflict.status.success());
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
fn cli_batch_export_to_out_dir_and_chunks() {
    let temp = make_temp_dir("batch-export");
    let src_dir = temp.0.join("docs");
    std::fs::create_dir_all(src_dir.join(".git")).unwrap();
    std::fs::create_dir_all(src_dir.join("nested")).unwrap();
    std::fs::write(src_dir.join(".git/skip.md"), "# Skip\n").unwrap();
    std::fs::write(
        src_dir.join("intro.md"),
        "---\ntitle: Intro\n---\n\n# Intro\n\n```qr\nhttps://sorane.dev\n```\n",
    )
    .unwrap();
    std::fs::write(
        src_dir.join("nested/guide.md"),
        "---\ntitle: Guide\n---\n\n# Guide\n\n:::internal-only\nSECRET\n:::\n\n```qr\nhttps://sorane.dev\n```\n",
    )
    .unwrap();

    let src_str = src_dir.to_str().unwrap();

    // 1. Batch --chunks-json to stdout.
    let chunks_stdout = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--chunks-json", src_str])
        .output()
        .unwrap();
    assert!(
        chunks_stdout.status.success(),
        "{}",
        String::from_utf8_lossy(&chunks_stdout.stderr)
    );
    let chunks_json: Value = serde_json::from_slice(&chunks_stdout.stdout).unwrap();
    let files = chunks_json["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert!(files[0]["path"].as_str().unwrap().ends_with("intro.md"));
    assert!(
        files[1]["path"]
            .as_str()
            .unwrap()
            .ends_with("nested/guide.md")
    );

    // 2. Batch --chunks-json --out-dir.
    let out_chunks = temp.0.join("out-chunks");
    let chunks_dir = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args([
            "--chunks-json",
            "--out-dir",
            out_chunks.to_str().unwrap(),
            src_str,
        ])
        .output()
        .unwrap();
    assert!(chunks_dir.status.success());
    assert!(out_chunks.join("intro.chunks.json").is_file());
    assert!(out_chunks.join("nested/guide.chunks.json").is_file());
    assert!(!out_chunks.join(".git").exists());

    // 3. Batch --standalone --theme dark.yaml --out-dir.
    let out_html = temp.0.join("out-html");
    let dark_theme = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/themes/dark.yaml");
    let html_dir = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args([
            "--standalone",
            "--theme",
            dark_theme.to_str().unwrap(),
            "--out-dir",
            out_html.to_str().unwrap(),
            src_str,
        ])
        .output()
        .unwrap();
    assert!(
        html_dir.status.success(),
        "{}",
        String::from_utf8_lossy(&html_dir.stderr)
    );
    let intro_html = std::fs::read_to_string(out_html.join("intro.html")).unwrap();
    let guide_html = std::fs::read_to_string(out_html.join("nested/guide.html")).unwrap();
    assert!(intro_html.starts_with("<!DOCTYPE html>"));
    assert!(intro_html.contains("--sm-surface: #0f172a;"));
    assert!(guide_html.contains("Guide"));
    assert!(!guide_html.contains("SECRET"));

    // 4. Batch --resolved-markdown --out-dir.
    let out_md = temp.0.join("out-md");
    let md_dir = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args([
            "--resolved-markdown",
            "--out-dir",
            out_md.to_str().unwrap(),
            src_str,
        ])
        .output()
        .unwrap();
    assert!(md_dir.status.success());
    let resolved_guide = std::fs::read_to_string(out_md.join("nested/guide.md")).unwrap();
    assert!(!resolved_guide.contains("SECRET"));
    assert!(resolved_guide.contains("# Guide"));

    // 5. Reject missing --out-dir for directory standalone export or --out-dir with stdin.
    let missing_out = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args(["--standalone", src_str])
        .output()
        .unwrap();
    assert!(!missing_out.status.success());

    let stdin_out_dir = run_cli(
        &["--standalone", "--out-dir", out_html.to_str().unwrap(), "-"],
        "# Hi\n",
    );
    assert!(!stdin_out_dir.status.success());
}
