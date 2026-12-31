// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    env,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use sorane_mark::{Audience, RenderOptions, Theme};

use super::{args::*, html::*, snapshot::*};
use crate::cli_support::theme::LoadedTheme;

fn os_args(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

#[test]
fn parse_args_supports_theme_and_tokens() {
    let parsed = parse_args(
        os_args(&[
            "--watch",
            "--no-open",
            "--highlight",
            "--cache-dir",
            ".sorane-cache",
            "--theme",
            "assets/themes/dads.yaml",
            "--theme-tokens-css",
            "tokens.css",
            "doc.md",
        ]),
        None,
    )
    .unwrap();
    assert_eq!(
        parsed,
        ParsedArgs::Run(CliArgs {
            watch: true,
            editor_sync: false,
            workspace_dir: None,
            launch: false,
            highlight: true,
            allow_safe_html: false,
            input: PathBuf::from("doc.md"),
            config_file: None,
            no_config: false,
            profile: None,
            targets: Vec::new(),
            vars_files: Vec::new(),
            include_dir: None,
            cache_dir: Some(PathBuf::from(".sorane-cache")),
            no_cache: false,
            options_file: None,
            theme_file: Some(PathBuf::from("assets/themes/dads.yaml")),
            token_file: Some((true, PathBuf::from("tokens.css"))),
            typeset_bin: None,
            pdf_page_size: None,
            pdf_writing_mode: None,
            pdf_standard: None,
            pdf_attachments: Vec::new(),
            pdf_fonts: Vec::new(),
            publication_checker: None,
            publication_policy: None,
        })
    );

    let dtcg = parse_args(
        os_args(&[
            "--theme",
            "theme.yaml",
            "--theme-tokens-json",
            "tokens.json",
            "--zed-file",
        ]),
        Some(OsString::from("note.md")),
    )
    .unwrap();
    assert_eq!(
        dtcg,
        ParsedArgs::Run(CliArgs {
            watch: false,
            editor_sync: false,
            workspace_dir: None,
            launch: true,
            highlight: false,
            allow_safe_html: false,
            input: PathBuf::from("note.md"),
            config_file: None,
            no_config: false,
            profile: None,
            targets: Vec::new(),
            vars_files: Vec::new(),
            include_dir: None,
            cache_dir: None,
            no_cache: false,
            options_file: None,
            theme_file: Some(PathBuf::from("theme.yaml")),
            token_file: Some((false, PathBuf::from("tokens.json"))),
            typeset_bin: None,
            pdf_page_size: None,
            pdf_writing_mode: None,
            pdf_standard: None,
            pdf_attachments: Vec::new(),
            pdf_fonts: Vec::new(),
            publication_checker: None,
            publication_policy: None,
        })
    );
}

#[test]
fn parse_args_supports_single_source_flags_and_validation() {
    let parsed = parse_args(
        os_args(&[
            "--profile",
            "partner",
            "--target",
            "doc,slides",
            "--target",
            "Slides,summary",
            "--vars",
            "base.yaml",
            "--vars",
            "override.json",
            "--include-dir",
            "includes",
            "guide.md",
        ]),
        None,
    )
    .unwrap();
    assert_eq!(
        parsed,
        ParsedArgs::Run(CliArgs {
            watch: false,
            editor_sync: false,
            workspace_dir: None,
            launch: true,
            highlight: false,
            allow_safe_html: false,
            input: PathBuf::from("guide.md"),
            config_file: None,
            no_config: false,
            profile: Some("partner".into()),
            targets: vec!["doc".into(), "slides".into(), "summary".into()],
            vars_files: vec![PathBuf::from("base.yaml"), PathBuf::from("override.json")],
            include_dir: Some(PathBuf::from("includes")),
            cache_dir: None,
            no_cache: false,
            options_file: None,
            theme_file: None,
            token_file: None,
            typeset_bin: None,
            pdf_page_size: None,
            pdf_writing_mode: None,
            pdf_standard: None,
            pdf_attachments: Vec::new(),
            pdf_fonts: Vec::new(),
            publication_checker: None,
            publication_policy: None,
        })
    );
    assert!(
        parse_args(
            os_args(&["--profile", "partner", "--no-config", "doc.md"]),
            None
        )
        .is_err()
    );
    assert!(parse_args(os_args(&["--profile", "   ", "doc.md"]), None).is_err());
}

#[test]
fn parse_args_and_sync_confinement_and_overlay() {
    let parsed = parse_args(
        os_args(&["--workspace", "docs", "--no-open", "docs/index.md"]),
        None,
    )
    .unwrap();
    assert_eq!(
        parsed,
        ParsedArgs::Run(CliArgs {
            watch: false,
            editor_sync: true,
            workspace_dir: Some(PathBuf::from("docs")),
            launch: false,
            highlight: false,
            allow_safe_html: false,
            input: PathBuf::from("docs/index.md"),
            config_file: None,
            no_config: false,
            profile: None,
            targets: Vec::new(),
            vars_files: Vec::new(),
            include_dir: None,
            cache_dir: None,
            no_cache: false,
            options_file: None,
            theme_file: None,
            token_file: None,
            typeset_bin: None,
            pdf_page_size: None,
            pdf_writing_mode: None,
            pdf_standard: None,
            pdf_attachments: Vec::new(),
            pdf_fonts: Vec::new(),
            publication_checker: None,
            publication_policy: None,
        })
    );

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = env::temp_dir().join(format!("sorane-preview-sync-{stamp}"));
    let outside = env::temp_dir().join(format!("sorane-preview-outside-{stamp}.md"));
    fs::create_dir_all(&root).unwrap();
    let inside = root.join("doc.md");
    fs::write(&inside, "# Inside\n").unwrap();
    fs::write(&outside, "# Outside\n").unwrap();
    let root_canon = fs::canonicalize(&root).unwrap();

    assert!(super::resolve_sync_path_for_test(&root_canon, "doc.md").is_ok());
    assert!(super::resolve_sync_path_for_test(&root_canon, outside.to_str().unwrap()).is_err());
    let rel_escape = format!("../sorane-preview-outside-{stamp}.md");
    assert!(super::resolve_sync_path_for_test(&root_canon, &rel_escape).is_err());

    let mut snap = Snapshot::new();
    snap.update_from_overlay(
        &inside,
        "# Unsaved\n\nBody text.\n",
        None,
        &RenderOptions::default(),
        &LoadedTheme::None,
    );
    assert!(
        snap.json.contains("data-source-line=\\\"1\\\""),
        "{}",
        snap.json
    );
    assert!(
        snap.json.contains("data-source-line=\\\"3\\\""),
        "{}",
        snap.json
    );
    assert!(snap.json.contains("Unsaved"), "{}", snap.json);

    let page = build_page_html_mode(
        false,
        true,
        false,
        "nonce123",
        crate::cli_support::theme::LoadedThemeRef::None,
    );
    assert!(page.contains("const editorSync = true;"));
    assert!(page.contains("new EventSource(\"events\")"));

    let _ = fs::remove_file(&outside);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn parse_document_query_decodes_audience_and_target() {
    assert_eq!(parse_document_query(""), DocumentViewOverride::default());
    assert_eq!(
        parse_document_query("audience=internal&target=Slides%20Deck"),
        DocumentViewOverride {
            audience: Some(Audience::Internal),
            target: Some("slides deck".into()),
        }
    );
    assert_eq!(
        parse_document_query("audience=unknown&target="),
        DocumentViewOverride::default()
    );
}

#[test]
fn parse_args_rejects_invalid_theme_flag_combinations() {
    assert!(parse_args(os_args(&["--theme-tokens-css", "a.css", "doc.md"]), None).is_err());
    assert!(parse_args(os_args(&["--cache-dir", "c", "--no-cache", "doc.md"]), None).is_err());
    assert!(
        parse_args(
            os_args(&["--theme", "a.yaml", "--theme", "b.yaml", "doc.md"]),
            None
        )
        .is_err()
    );
    assert!(
        parse_args(
            os_args(&[
                "--theme",
                "a.yaml",
                "--theme-tokens-css",
                "a.css",
                "--theme-tokens-json",
                "a.json",
                "doc.md"
            ]),
            None
        )
        .is_err()
    );
}

#[test]
fn snapshot_update_reuses_fence_cache_when_prose_changes() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let file = env::temp_dir().join(format!("sorane-preview-cache-{unique}.md"));
    let _cleanup = Cleanup(&file);

    fs::write(&file, "# One\n\n```qr\nhttps://sorane.dev\n```\n").unwrap();
    let mut snapshot = Snapshot::new();
    let options = RenderOptions::default();
    snapshot.update(&file, &options, &LoadedTheme::None);
    assert_eq!(snapshot.revision, 1);
    assert_eq!(snapshot.cache.misses(), 1);
    assert_eq!(snapshot.cache.hits(), 0);

    fs::write(
        &file,
        "# Two\n\nExtra prose line.\n\n```qr\nhttps://sorane.dev\n```\n",
    )
    .unwrap();
    snapshot.update(&file, &options, &LoadedTheme::None);
    assert_eq!(snapshot.revision, 2);
    assert!(snapshot.cache.hits() >= 1);
    assert!(snapshot.json.contains("Two"));
}

#[test]
fn snapshot_watches_include_dir_and_switches_views_in_memory() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = env::temp_dir().join(format!("sorane-preview-ss-{unique}"));
    let inc_dir = root.join("includes");
    fs::create_dir_all(&inc_dir).unwrap();
    let _cleanup = CleanupDir(&root);

    let main = root.join("main.md");
    let snippet = inc_dir.join("snippet.md");
    fs::write(&snippet, "Initial snippet.\n").unwrap();
    fs::write(
        &main,
        concat!(
            ":::only doc\nDoc edition.\n:::\n\n",
            ":::only slides\nSlides edition.\n:::\n\n",
            ":::internal-only\nInternal note.\n:::\n\n",
            "{{include:snippet.md}}\n",
        ),
    )
    .unwrap();

    let mut snapshot = Snapshot::new();
    let options = RenderOptions::default();
    snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, &LoadedTheme::None);
    assert_eq!(snapshot.revision, 1);
    assert!(snapshot.available_targets.contains(&"doc".to_owned()));
    assert!(snapshot.available_targets.contains(&"slides".to_owned()));
    assert!(snapshot.json.contains("Initial snippet."));
    assert!(!snapshot.json.contains("Internal note."));

    // Non-watch view switch renders from cached source & includes even if disk changes/vanishes.
    let orig_main = fs::read_to_string(&main).unwrap();
    fs::remove_file(&main).unwrap();
    let (slides_json, slides_tag) = snapshot.render_for_view(
        &main,
        &options,
        &LoadedTheme::None,
        &DocumentViewOverride {
            audience: Some(Audience::Internal),
            target: Some("slides".into()),
        },
    );
    assert_eq!(slides_tag, "\"1:internal:slides\"");
    assert!(slides_json.contains("Slides edition."));
    assert!(slides_json.contains("Internal note."));
    assert!(slides_json.contains("Initial snippet."));

    // Restore main.md with original content, then update only the included file under watch.
    fs::write(&main, orig_main).unwrap();
    snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, &LoadedTheme::None);
    let prev_rev = snapshot.revision;
    fs::write(&snippet, "Updated snippet content that changed size.\n").unwrap();
    snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, &LoadedTheme::None);
    assert!(snapshot.revision > prev_rev);
    assert!(snapshot.json.contains("Updated snippet content"));
}

#[test]
fn build_page_html_injects_theme_chrome_and_preserves_header_selectors() {
    let unthemed = build_page_html(false, "abc123", None);
    assert!(unthemed.contains(r#"data-bg="auto" data-theme-dark="false""#));
    assert!(unthemed.contains(r#"<link rel="stylesheet" href="preview.css">"#));
    assert!(unthemed.contains(r#"<iframe id="preview-frame" title="Document preview" sandbox="allow-same-origin"></iframe>"#));
    assert!(!unthemed.contains("<style"));
    assert!(!unthemed.contains("innerHTML"));
    assert!(unthemed.contains(r#"class="bg-toggle""#));
    assert!(unthemed.contains("<b>soraneMark</b><span></span>"));
    assert!(unthemed.contains("</div><button id=\"layout-check\" type=\"button\" class=\"export-pdf\">Check layout</button><a id=\"export-pdf\" class=\"export-pdf\" href=\"export.pdf\" download>Export PDF</a><small></small></header>"));
    assert_eq!(unthemed.matches("<header>").count(), 1);

    let dark = Theme::from_yaml(include_str!("../../../assets/themes/dark.yaml")).unwrap();
    let themed = build_page_html(true, "def456", Some(&dark));
    assert!(themed.contains(r#"data-bg="auto" data-theme-dark="true""#));
    let css = build_preview_css(crate::cli_support::theme::LoadedThemeRef::Single(&dark));
    assert!(css.contains("--preview-bg: #0f172a;"));
    assert!(css.contains(&dark.stylesheet().class_name));
}

#[test]
fn preview_security_helpers_enforce_constant_time_token_origin_and_strict_csp() {
    let cap_value = "a1b2".repeat(8);
    let other_value = format!("{}{}", "a1b2".repeat(7), "a1b3");
    assert!(super::ct_token_eq(&cap_value, &cap_value));
    assert!(!super::ct_token_eq(&cap_value, &other_value));
    assert!(!super::ct_token_eq(&cap_value, "short"));

    assert_eq!(
        super::split_capability_route(&format!("/{cap_value}/"), &cap_value),
        Some("")
    );
    assert_eq!(
        super::split_capability_route(&format!("/{cap_value}/preview.css"), &cap_value),
        Some("preview.css")
    );
    assert_eq!(
        super::split_capability_route(&format!("/{cap_value}/document"), &cap_value),
        Some("document")
    );
    assert_eq!(
        super::split_capability_route("/wrong/document", &cap_value),
        None
    );
    assert_eq!(super::split_capability_route("/", &cap_value), None);

    assert!(super::is_allowed_origin(None, "127.0.0.1:4321"));
    assert!(super::is_allowed_origin(
        Some("http://127.0.0.1:4321"),
        "127.0.0.1:4321"
    ));
    assert!(!super::is_allowed_origin(Some("null"), "127.0.0.1:4321"));
    assert!(!super::is_allowed_origin(
        Some("https://evil.example"),
        "127.0.0.1:4321"
    ));
    assert!(!super::is_allowed_origin(
        Some("http://127.0.0.1:9999"),
        "127.0.0.1:4321"
    ));

    let csp = super::build_preview_csp("nonceXYZ");
    assert!(!csp.contains("unsafe-inline"));
    assert!(csp.contains("style-src 'self'"));
    assert!(csp.contains("frame-src 'self'"));
    assert!(csp.contains("script-src 'nonce-nonceXYZ'"));
}

#[test]
fn collect_available_targets_handles_multibyte_container_directives() {
    let options = RenderOptions::default();
    let targets = collect_available_targets(
        "# Title\n\n:::note 事項\n本文\n:::\n\n:::only doc,slides\nx\n:::\n",
        &options,
        None,
    );
    assert_eq!(targets, vec!["doc".to_owned(), "slides".to_owned()]);

    let dialects_targets = collect_available_targets(
        include_str!("../../../tests/fixtures/compatibility/dialects.md"),
        &options,
        None,
    );
    assert!(!dialects_targets.contains(&"事項".to_owned()));

    let parsed =
        sorane_mark::parse_metadata("targets: [Exec, Ops]\n", sorane_mark::MetadataFormat::Yaml)
            .unwrap();
    let from_meta = collect_available_targets("# Head\n", &options, Some(&parsed));
    assert_eq!(from_meta, vec!["exec".to_owned(), "ops".to_owned()]);
}

#[test]
fn snapshot_watches_only_referenced_includes_transitively_and_on_creation() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = env::temp_dir().join(format!("sorane-preview-refwatch-{unique}"));
    let inc_dir = root.join("includes");
    fs::create_dir_all(&inc_dir).unwrap();
    let _cleanup = CleanupDir(&root);

    let main = root.join("main.md");
    let a_md = inc_dir.join("a.md");
    let b_md = inc_dir.join("b.md");
    let unrelated = inc_dir.join("unrelated.md");
    let future = inc_dir.join("future.md");

    fs::write(&b_md, "Leaf B v1\n").unwrap();
    fs::write(&a_md, "Part A -> {{include:b.md}}\n").unwrap();
    fs::write(&unrelated, "Unrelated v1\n").unwrap();
    fs::write(
        &main,
        "# Root\n\n{{include:a.md}}\n\n::: include future.md\n",
    )
    .unwrap();

    let mut snapshot = Snapshot::new();
    let options = RenderOptions::default();
    snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, &LoadedTheme::None);
    assert_eq!(snapshot.revision, 1);
    assert!(snapshot.json.contains("Leaf B v1"));

    // Unrelated file modification must not invalidate stamp or bump revision.
    fs::write(&unrelated, "Unrelated v2 with much longer body!\n").unwrap();
    snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, &LoadedTheme::None);
    assert_eq!(snapshot.revision, 1);

    // Transitive include change triggers reload.
    fs::write(&b_md, "Leaf B v2 updated\n").unwrap();
    snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, &LoadedTheme::None);
    assert_eq!(snapshot.revision, 2);
    assert!(snapshot.json.contains("Leaf B v2 updated"));

    // Creating a previously missing referenced include triggers reload.
    fs::write(&future, "Future content arrived\n").unwrap();
    snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, &LoadedTheme::None);
    assert_eq!(snapshot.revision, 3);
    assert!(snapshot.json.contains("Future content arrived"));
}

#[test]
fn etag_for_view_hashes_non_ascii_and_caps_view_cache() {
    let mut snap = Snapshot::new();
    snap.revision = 3;
    snap.cached_source = Some("# Hi\n".into());

    let clean = DocumentViewOverride {
        audience: Some(Audience::Internal),
        target: Some("slides".into()),
    };
    assert_eq!(snap.etag_for_view(&clean), "\"3:internal:slides\"");

    let hostile = DocumentViewOverride {
        audience: Some(Audience::External),
        target: Some("slides\"\r\nX-Inject: 1 日本語".into()),
    };
    let tag = snap.etag_for_view(&hostile);
    assert!(tag.starts_with("\"3:external:h-"), "{tag}");
    assert!(tiny_http::Header::from_bytes(&b"ETag"[..], tag.as_bytes()).is_ok());

    for i in 0..40 {
        let view = DocumentViewOverride {
            audience: None,
            target: Some(format!("target-{i}")),
        };
        snap.render_for_view(
            Path::new("doc.md"),
            &RenderOptions::default(),
            &LoadedTheme::None,
            &view,
        );
    }
    assert!(snap.view_cache.len() <= 32, "len={}", snap.view_cache.len());
}

#[test]
fn prefers_markdown_parses_rfc_9110_accept_headers() {
    use super::prefers_markdown;

    assert!(!prefers_markdown(None));
    assert!(!prefers_markdown(Some("")));
    assert!(!prefers_markdown(Some("*/*")));
    assert!(!prefers_markdown(Some(
        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"
    )));
    assert!(prefers_markdown(Some("text/markdown")));
    assert!(prefers_markdown(Some(
        "TEXT/MARKDOWN; charset=utf-8; q=0.9, text/html; q=0.8"
    )));
    assert!(prefers_markdown(Some("text/x-markdown;q=1.0, */*;q=0.1")));
    assert!(!prefers_markdown(Some("text/markdown;q=0, text/html;q=1")));
    assert!(!prefers_markdown(Some(
        "text/markdown;q=0.4, text/html;q=0.9"
    )));
    assert!(!prefers_markdown(Some("text/markdown;q=bad")));
}

#[test]
fn render_markdown_for_view_handles_editions_and_data_files() {
    let mut snap = Snapshot::new();
    snap.revision = 5;
    snap.cached_source =
        Some("# Policy\n\n:::internal-only\nInternal Secret\n:::\n\nPublic Guide.\n".into());

    let (ext_md, ext_tokens, ext_tag) = snap
        .render_markdown_for_view(
            Path::new("guide.md"),
            &RenderOptions::default(),
            &DocumentViewOverride::default(),
        )
        .unwrap();
    assert!(!ext_md.contains("Internal Secret"));
    assert!(ext_md.contains("Public Guide."));
    assert!(ext_tokens > 0);
    assert_eq!(ext_tag, "\"md-5\"");

    let (int_md, _, int_tag) = snap
        .render_markdown_for_view(
            Path::new("guide.md"),
            &RenderOptions::default(),
            &DocumentViewOverride {
                audience: Some(Audience::Internal),
                target: None,
            },
        )
        .unwrap();
    assert!(int_md.contains("Internal Secret"));
    assert_eq!(int_tag, "\"md-5:internal:\"");

    snap.is_markdown = false;
    snap.cached_source = Some("id,note\n1,```embedded\n".into());
    let (csv_md, csv_tokens, _) = snap
        .render_markdown_for_view(
            Path::new("data.csv"),
            &RenderOptions::default(),
            &DocumentViewOverride::default(),
        )
        .unwrap();
    assert!(csv_md.starts_with("````csv\n"));
    assert!(csv_md.ends_with("\n````\n"));
    assert!(csv_tokens > 0);
}

#[test]
fn pdf_export_args_query_filename_and_standalone_html() {
    use super::pdf_export::{parse_pdf_query, resolve_writing_mode, sanitize_pdf_filename};

    let parsed = parse_args(
        os_args(&[
            "--typeset-bin",
            "/tmp/sorane-typeset",
            "--pdf-page-size",
            "JIS-B5",
            "--pdf-writing-mode",
            "Vertical",
            "--pdf-standard",
            "pdf-a3b-ua1",
            "--pdf-attach",
            "spec-ir.json:application/json:Specification IR",
            "--pdf-font-regular",
            "/fonts/reg.ttf",
            "--pdf-font-cjk",
            "/fonts/cjk.ttf",
            "book.md",
        ]),
        None,
    )
    .unwrap();
    match parsed {
        ParsedArgs::Run(cli) => {
            assert_eq!(cli.typeset_bin, Some(PathBuf::from("/tmp/sorane-typeset")));
            assert_eq!(cli.pdf_page_size.as_deref(), Some("JIS-B5"));
            assert_eq!(cli.pdf_writing_mode.as_deref(), Some("vertical"));
            assert_eq!(cli.pdf_standard.as_deref(), Some("pdf-a3b-ua1"));
            assert_eq!(
                cli.pdf_attachments,
                vec!["spec-ir.json:application/json:Specification IR".to_owned()]
            );
            assert_eq!(
                cli.pdf_fonts,
                vec![
                    ("--font-regular".to_owned(), PathBuf::from("/fonts/reg.ttf")),
                    ("--font-cjk".to_owned(), PathBuf::from("/fonts/cjk.ttf")),
                ]
            );
            let export_args = super::pdf_export::build_export_args(
                Some("Spec"),
                &super::pdf_export::PdfExportConfig {
                    typeset_bin: cli.typeset_bin.clone(),
                    page_size: cli.pdf_page_size.clone(),
                    writing_mode: cli.pdf_writing_mode.clone(),
                    standard: cli.pdf_standard.clone(),
                    attachments: cli.pdf_attachments.clone(),
                    fonts: cli.pdf_fonts.clone(),
                },
                false,
            );
            assert!(
                export_args
                    .windows(2)
                    .any(|w| w == ["--pdf-standard", "pdf-a3b-ua1"]),
                "expected --pdf-standard forwarded: {export_args:?}"
            );
            assert!(
                export_args
                    .windows(2)
                    .any(|w| w == ["--attach", "spec-ir.json:application/json:Specification IR"]),
                "expected --attach forwarded: {export_args:?}"
            );
        }
        ParsedArgs::Help => panic!("expected Run"),
    }
    assert!(parse_args(os_args(&["--pdf-standard", "pdf-invalid", "book.md"]), None).is_err());
    assert!(
        parse_args(
            os_args(&["--pdf-writing-mode", "diagonal", "book.md"]),
            None
        )
        .is_err()
    );

    let (view, ps, wm) =
        parse_pdf_query("audience=internal&target=pdf&page_size=A5&writing_mode=vertical");
    assert_eq!(view.audience, Some(Audience::Internal));
    assert_eq!(view.target.as_deref(), Some("pdf"));
    assert_eq!(ps.as_deref(), Some("A5"));
    assert_eq!(wm.as_deref(), Some("vertical"));
    assert_eq!(
        resolve_writing_mode(wm.as_deref()),
        sorane_mark::WritingMode::Vertical
    );
    assert_eq!(
        resolve_writing_mode(Some("horizontal")),
        sorane_mark::WritingMode::Horizontal
    );

    assert_eq!(
        sanitize_pdf_filename(Path::new("/docs/my report (v2).md")),
        "myreportv2.pdf"
    );
    assert_eq!(
        sanitize_pdf_filename(Path::new("日本語.md")),
        "document.pdf"
    );

    let page_html = build_page_html(false, "nonce123", None);
    assert!(page_html.contains("href=\"export.pdf\""));
    assert!(page_html.contains("id=\"export-pdf\""));

    let mut snap = Snapshot::new();
    snap.update(
        Path::new("nonexistent_for_setup.md"),
        &RenderOptions::default(),
        &LoadedTheme::None,
    );
    snap.is_markdown = true;
    snap.cached_source = Some("# 縦組み検証\n\n$E = mc^2$".to_owned());
    let (standalone_html, title) = snap
        .render_standalone_html_for_view(
            Path::new("sample-book.md"),
            &RenderOptions::default(),
            &LoadedTheme::None,
            &DocumentViewOverride::default(),
            super::pdf_export::PdfPageStyle {
                size: Some("JIS-B5"),
                writing_mode: sorane_mark::WritingMode::Vertical,
                checked: false,
            },
        )
        .unwrap();
    assert_eq!(title.as_deref(), Some("sample-book"));
    assert!(standalone_html.contains("JIS-B5"));
    assert!(standalone_html.contains("vertical-rl"));
    assert!(standalone_html.contains("<math"));
}

#[test]
fn preview_resolves_and_watches_fence_src_assets_and_allow_safe_html() {
    let parsed = parse_args(os_args(&["--allow-safe-html", "book.md"]), None).unwrap();
    match parsed {
        ParsedArgs::Run(cli) => assert!(cli.allow_safe_html),
        ParsedArgs::Help => panic!("expected Run"),
    }

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = env::temp_dir().join(format!("sorane-preview-src-{unique}"));
    let _cleanup = CleanupDir(&root);
    let sub = root.join("doc");
    let schemas = sub.join("schemas");
    fs::create_dir_all(&schemas).unwrap();
    fs::write(root.join("outside.yaml"), "secret: leaked\n").unwrap();

    let asset = schemas.join("codes.yaml");
    fs::write(
        &asset,
        "codes:\n  - code: E100\n    message: Initial error\n",
    )
    .unwrap();
    let md_path = sub.join("spec.md");
    fs::write(
        &md_path,
        concat!(
            "# Spec\n\n",
            "```error-codes src=\"schemas/codes.yaml\"\n",
            "```\n\n",
            "```yaml preview src=\"../outside.yaml\"\n",
            "```\n",
        ),
    )
    .unwrap();

    let mut snap = Snapshot::new();
    let opts = RenderOptions::default();
    snap.update_with_includes(&md_path, Some((&sub, false)), &opts, &LoadedTheme::None);
    assert!(
        snap.json.contains("E100") && snap.json.contains("Initial error"),
        "expected fence src= content rendered in preview snapshot: {}",
        snap.json
    );
    assert!(
        !snap.json.contains("leaked"),
        "path escaping document root must not be loaded: {}",
        snap.json
    );
    let rev1 = snap.revision;

    // Modify the external asset on disk (different length guarantees watch stamp change even within same mtime tick)
    fs::write(
        &asset,
        "codes:\n  - code: E200\n    message: Updated external asset payload\n",
    )
    .unwrap();
    snap.update_with_includes(&md_path, Some((&sub, false)), &opts, &LoadedTheme::None);
    assert!(
        snap.revision > rev1,
        "expected preview revision to bump when referenced src= asset changed"
    );
    assert!(
        snap.json.contains("E200") && snap.json.contains("Updated external asset payload"),
        "expected updated fence src= content after reload: {}",
        snap.json
    );
}

struct Cleanup<'a>(&'a Path);
impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.0);
    }
}

struct CleanupDir<'a>(&'a Path);
impl Drop for CleanupDir<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0);
    }
}
