// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 0 Conformance test harness for the Pure Rust CSS Paged Media typesetting subset
//! and `soraneDocs` Markdown tag compatibility contract.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use cssparser::{Parser, Token};
use serde::Deserialize;
use sorane_mark::{
    AiMarkdownOptions, BASE_CSS, FootnoteMode, HeadingIds, PublicationConfig, PublicationEntry,
    RenderOptions, Renderer, StandaloneOptions, Theme, TypstExportOptions, WritingMode,
    build_paged_media_css, export_ai_markdown, export_typst, generate_vivliostyle_config,
    generate_webpub_manifest, render_standalone,
};

const FIXTURE_DIR: &str = "tests/fixtures/typesetting";

/// Strict allowlist of CSS at-rules permitted in `@media print` / Paged Media stylesheets.
const PRINT_ALLOWED_AT_RULES: &[&str] = &[
    "media",
    "layer",
    "page",
    "footnote",
    "font-face",
    "counter-style",
    "top-left-corner",
    "top-left",
    "top-center",
    "top-right",
    "top-right-corner",
    "right-top",
    "right-middle",
    "right-bottom",
    "bottom-right-corner",
    "bottom-right",
    "bottom-center",
    "bottom-left",
    "bottom-left-corner",
    "left-bottom",
    "left-middle",
    "left-top",
];

/// CSS properties belonging to the normative Pure Rust typesetting subset (Phases 1–5).
const TYPESET_SUBSET_PROPERTIES: &[&str] = &[
    // Box, sizing, table, and local sub-layout (taffy delegation inside unfragmented blocks)
    "align-items",
    "align-self",
    "aspect-ratio",
    "block-size",
    "border",
    "border-block",
    "border-block-end",
    "border-block-end-color",
    "border-block-start",
    "border-bottom",
    "border-collapse",
    "border-color",
    "border-inline",
    "border-inline-end",
    "border-inline-start",
    "border-inline-start-color",
    "border-left",
    "border-radius",
    "border-right",
    "border-spacing",
    "border-top",
    "border-width",
    "bottom",
    "box-sizing",
    "column-gap",
    "display",
    "flex",
    "flex-direction",
    "flex-shrink",
    "flex-wrap",
    "gap",
    "grid-column",
    "grid-row",
    "grid-template-columns",
    "grid-template-rows",
    "height",
    "inline-size",
    "inset",
    "inset-block",
    "inset-block-end",
    "inset-block-start",
    "inset-inline",
    "inset-inline-end",
    "inset-inline-start",
    "justify-content",
    "justify-items",
    "left",
    "margin",
    "margin-block",
    "margin-block-end",
    "margin-block-start",
    "margin-bottom",
    "margin-inline",
    "margin-inline-end",
    "margin-inline-start",
    "margin-left",
    "margin-right",
    "margin-top",
    "max-block-size",
    "max-height",
    "max-inline-size",
    "max-width",
    "min-block-size",
    "min-height",
    "min-inline-size",
    "min-width",
    "order",
    "overflow",
    "padding",
    "padding-block",
    "padding-block-end",
    "padding-block-start",
    "padding-bottom",
    "padding-inline",
    "padding-inline-end",
    "padding-inline-start",
    "padding-left",
    "padding-right",
    "padding-top",
    "place-items",
    "position",
    "right",
    "row-gap",
    "table-layout",
    "top",
    "vertical-align",
    "width",
    "z-index",
    // Fragmentation, Paged Media, GCPM, and Page Floats
    "bleed",
    "box-decoration-break",
    "break-after",
    "break-before",
    "break-inside",
    "caption-side",
    "clear",
    "content",
    "counter-increment",
    "counter-reset",
    "float",
    "footnote-display",
    "footnote-policy",
    "marks",
    "orphans",
    "page",
    "page-break-after",
    "page-break-before",
    "page-break-inside",
    "quotes",
    "size",
    "string-set",
    "widows",
    // Typography, vertical writing, and Japanese typesetting (JLREQ)
    "-sorane-gyodori",
    "-sorane-gyodori-trim",
    "-sorane-jidori",
    "-sorane-paragraph-start-bracket",
    "-sorane-warichu-brackets",
    "-sorane-widow-chars",
    "-webkit-text-emphasis",
    "font",
    "font-family",
    "font-feature-settings",
    "font-size",
    "font-style",
    "font-variant",
    "font-variant-numeric",
    "font-weight",
    "hanging-punctuation",
    "hyphens",
    "letter-spacing",
    "line-break",
    "line-height",
    "overflow-wrap",
    "ruby-align",
    "ruby-position",
    "text-align",
    "text-align-last",
    "text-combine-upright",
    "text-decoration",
    "text-emphasis",
    "text-indent",
    "text-orientation",
    "text-transform",
    "text-underline-offset",
    "white-space",
    "word-break",
    "word-spacing",
    "writing-mode",
    // Multi-column, color, lists, and media
    "background",
    "background-color",
    "background-image",
    "background-position",
    "background-repeat",
    "background-size",
    "color",
    "column-count",
    "column-rule",
    "column-span",
    "column-width",
    "list-style",
    "list-style-position",
    "list-style-type",
    "object-fit",
    "opacity",
    "print-color-adjust",
    "visibility",
];

/// Screen-only properties present in `BASE_CSS` that a print engine must safely ignore.
const SCREEN_IGNORED_PROPERTIES: &[&str] = &[
    "-webkit-overflow-scrolling",
    "appearance",
    "box-shadow",
    "clip-path",
    "cursor",
    "filter",
    "outline",
    "outline-color",
    "outline-offset",
    "overflow-x",
    "overflow-y",
    "pointer-events",
    "scroll-margin-top",
    "transform",
    "transition",
    "user-select",
];

#[derive(Debug, Deserialize)]
struct ConformanceManifest {
    schema_version: u32,
    phase: u32,
    fixtures: Vec<FixtureEntry>,
    tracked_gaps: Vec<TrackedGap>,
}

#[derive(Debug, Deserialize)]
struct FixtureEntry {
    id: String,
    path: String,
    render: FixtureRenderConfig,
    standalone: FixtureStandaloneConfig,
    required_html: Vec<String>,
    required_html_with_references: Vec<String>,
    required_css: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct FixtureRenderConfig {
    heading_ids: HeadingIds,
    footnotes: String,
    sectionize: bool,
    highlight_code: bool,
}

#[derive(Debug, Deserialize)]
struct FixtureStandaloneConfig {
    page_size: Option<String>,
    page_margin: Option<String>,
    writing_mode: WritingMode,
    spread: bool,
    target_counter_pages: bool,
    paged_footnotes_css: bool,
    include_title_page: bool,
    #[serde(default)]
    from_metadata: bool,
}

#[allow(dead_code)]
#[derive(Debug, Deserialize)]
struct TrackedGap {
    id: String,
    soranedocs_syntax: String,
    target_phase: u32,
    expected_future_contract: String,
}

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURE_DIR)
}

fn load_manifest() -> ConformanceManifest {
    let raw = fs::read_to_string(fixture_root().join("manifest.json")).expect("read manifest.json");
    serde_json::from_str(&raw).expect("parse manifest.json")
}

fn build_options(entry: &FixtureEntry) -> (RenderOptions, StandaloneOptions) {
    let footnotes = match entry.render.footnotes.as_str() {
        "inline_paged" => FootnoteMode::InlinePaged,
        "endnotes" => FootnoteMode::Endnotes,
        other => panic!("unknown footnotes mode {other:?} in fixture {}", entry.id),
    };
    let render_opts = RenderOptions {
        heading_ids: entry.render.heading_ids,
        footnotes,
        sectionize: entry.render.sectionize,
        highlight_code: entry.render.highlight_code,
        ..RenderOptions::default()
    };
    let standalone_opts = StandaloneOptions {
        page_size: entry.standalone.page_size.clone(),
        page_margin: entry.standalone.page_margin.clone(),
        writing_mode: entry.standalone.writing_mode,
        spread: entry.standalone.spread,
        target_counter_pages: entry.standalone.target_counter_pages,
        paged_footnotes_css: entry.standalone.paged_footnotes_css,
        include_title_page: entry.standalone.include_title_page,
        ..StandaloneOptions::default()
    };
    (render_opts, standalone_opts)
}

fn extract_style_blocks(html: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut rest = html;
    while let Some(start_idx) = rest.find("<style") {
        let after_tag = &rest[start_idx..];
        let Some(gt) = after_tag.find('>') else {
            break;
        };
        let body_start = &after_tag[gt + 1..];
        let Some(end_idx) = body_start.find("</style>") else {
            break;
        };
        blocks.push(&body_start[..end_idx]);
        rest = &body_start[end_idx + "</style>".len()..];
    }
    blocks
}

#[derive(Default)]
struct CssAudit {
    all_at_rules: BTreeSet<String>,
    all_properties: BTreeSet<String>,
    print_at_rules: BTreeSet<String>,
    print_properties: BTreeSet<String>,
    bad_tokens: Vec<String>,
}

fn scan_declaration_or_nested_block(parser: &mut Parser<'_>, in_print: bool, audit: &mut CssAudit) {
    let mut expecting_prop = true;
    while let Ok(token) = parser.next_including_whitespace_and_comments() {
        match token {
            Token::WhiteSpace(_) | Token::Comment(_) => {}
            Token::BadString(s) => audit.bad_tokens.push(format!("BadString({s})")),
            Token::BadUrl(u) => audit.bad_tokens.push(format!("BadUrl({u})")),
            Token::Semicolon => expecting_prop = true,
            Token::AtKeyword(kw) => {
                let name = kw.to_ascii_lowercase();
                audit.all_at_rules.insert(name.clone());
                if in_print {
                    audit.print_at_rules.insert(name);
                }
                // Consume until `{` block or `;`
                loop {
                    match parser.next() {
                        Ok(Token::Semicolon) | Err(_) => break,
                        Ok(Token::BadString(s)) => {
                            audit.bad_tokens.push(format!("BadString({s})"));
                        }
                        Ok(Token::BadUrl(u)) => audit.bad_tokens.push(format!("BadUrl({u})")),
                        Ok(Token::CurlyBracketBlock) => {
                            let res = parser.parse_nested_block(|nested| {
                                scan_declaration_or_nested_block(nested, in_print, audit);
                                Ok::<(), cssparser::ParseError<()>>(())
                            });
                            if let Err(e) = res {
                                audit.bad_tokens.push(format!("NestedBlockError({e:?})"));
                            }
                            break;
                        }
                        Ok(_) => {}
                    }
                }
                expecting_prop = true;
            }
            Token::Ident(ident) if expecting_prop => {
                let prop = ident.to_ascii_lowercase();
                if !prop.starts_with("--") {
                    // Confirm a colon follows (ignoring whitespace/comments)
                    let state = parser.state();
                    let is_decl = matches!(parser.next(), Ok(Token::Colon));
                    if is_decl {
                        audit.all_properties.insert(prop.clone());
                        if in_print {
                            audit.print_properties.insert(prop);
                        }
                        expecting_prop = false;
                    } else {
                        parser.reset(&state);
                    }
                } else {
                    expecting_prop = false;
                }
            }
            Token::CurlyBracketBlock => {
                let res = parser.parse_nested_block(|nested| {
                    scan_tokens_for_bad(nested, audit);
                    Ok::<(), cssparser::ParseError<()>>(())
                });
                if let Err(e) = res {
                    audit.bad_tokens.push(format!("BlockError({e:?})"));
                }
            }
            Token::ParenthesisBlock | Token::SquareBracketBlock | Token::Function(_) => {
                let res = parser.parse_nested_block(|nested| {
                    scan_tokens_for_bad(nested, audit);
                    Ok::<(), cssparser::ParseError<()>>(())
                });
                if let Err(e) = res {
                    audit.bad_tokens.push(format!("ValueBlockError({e:?})"));
                }
            }
            _ => {}
        }
    }
}

fn scan_tokens_for_bad(parser: &mut Parser<'_>, audit: &mut CssAudit) {
    while let Ok(token) = parser.next() {
        match token {
            Token::BadString(s) => audit.bad_tokens.push(format!("BadString({s})")),
            Token::BadUrl(u) => audit.bad_tokens.push(format!("BadUrl({u})")),
            Token::CurlyBracketBlock
            | Token::ParenthesisBlock
            | Token::SquareBracketBlock
            | Token::Function(_) => {
                let res = parser.parse_nested_block(|nested| {
                    scan_tokens_for_bad(nested, audit);
                    Ok::<(), cssparser::ParseError<()>>(())
                });
                if let Err(e) = res {
                    audit.bad_tokens.push(format!("TokenBlockError({e:?})"));
                }
            }
            _ => {}
        }
    }
}

fn scan_stylesheet(parser: &mut Parser<'_>, in_print: bool, audit: &mut CssAudit) {
    while let Ok(token) = parser.next() {
        match token {
            Token::BadString(s) => audit.bad_tokens.push(format!("BadString({s})")),
            Token::BadUrl(u) => audit.bad_tokens.push(format!("BadUrl({u})")),
            Token::AtKeyword(kw) => {
                let name = kw.to_ascii_lowercase();
                audit.all_at_rules.insert(name.clone());
                if in_print {
                    audit.print_at_rules.insert(name.clone());
                }
                let mut prelude = String::new();
                loop {
                    match parser.next() {
                        Ok(Token::Semicolon) | Err(_) => break,
                        Ok(Token::BadString(s)) => {
                            audit.bad_tokens.push(format!("BadString({s})"));
                        }
                        Ok(Token::BadUrl(u)) => audit.bad_tokens.push(format!("BadUrl({u})")),
                        Ok(Token::Ident(i)) => {
                            prelude.push_str(i);
                            prelude.push(' ');
                        }
                        Ok(Token::CurlyBracketBlock) => {
                            let child_in_print = in_print
                                || (name == "media"
                                    && prelude.to_ascii_lowercase().contains("print"));
                            let is_decl_rule = matches!(
                                name.as_str(),
                                "page"
                                    | "footnote"
                                    | "font-face"
                                    | "counter-style"
                                    | "top-left-corner"
                                    | "top-left"
                                    | "top-center"
                                    | "top-right"
                                    | "top-right-corner"
                                    | "right-top"
                                    | "right-middle"
                                    | "right-bottom"
                                    | "bottom-right-corner"
                                    | "bottom-right"
                                    | "bottom-center"
                                    | "bottom-left"
                                    | "bottom-left-corner"
                                    | "left-bottom"
                                    | "left-middle"
                                    | "left-top"
                            );
                            let res = parser.parse_nested_block(|nested| {
                                if is_decl_rule {
                                    scan_declaration_or_nested_block(nested, child_in_print, audit);
                                } else {
                                    scan_stylesheet(nested, child_in_print, audit);
                                }
                                Ok::<(), cssparser::ParseError<()>>(())
                            });
                            if let Err(e) = res {
                                audit
                                    .bad_tokens
                                    .push(format!("AtRuleBlockError({name}: {e:?})"));
                            }
                            break;
                        }
                        Ok(
                            Token::ParenthesisBlock
                            | Token::SquareBracketBlock
                            | Token::Function(_),
                        ) => {
                            let res = parser.parse_nested_block(|nested| {
                                scan_tokens_for_bad(nested, audit);
                                Ok::<(), cssparser::ParseError<()>>(())
                            });
                            if let Err(e) = res {
                                audit
                                    .bad_tokens
                                    .push(format!("PreludeError({name}: {e:?})"));
                            }
                        }
                        Ok(_) => {}
                    }
                }
            }
            Token::CurlyBracketBlock => {
                let res = parser.parse_nested_block(|nested| {
                    scan_declaration_or_nested_block(nested, in_print, audit);
                    Ok::<(), cssparser::ParseError<()>>(())
                });
                if let Err(e) = res {
                    audit.bad_tokens.push(format!("StyleRuleError({e:?})"));
                }
            }
            Token::ParenthesisBlock | Token::SquareBracketBlock | Token::Function(_) => {
                let res = parser.parse_nested_block(|nested| {
                    scan_tokens_for_bad(nested, audit);
                    Ok::<(), cssparser::ParseError<()>>(())
                });
                if let Err(e) = res {
                    audit.bad_tokens.push(format!("SelectorBlockError({e:?})"));
                }
            }
            _ => {}
        }
    }
}

fn audit_css(css: &str) -> CssAudit {
    let mut audit = CssAudit::default();
    let mut parser = Parser::new(css);
    scan_stylesheet(&mut parser, false, &mut audit);
    audit
}

#[test]
fn phase0_manifest_fixtures_render_deterministically_and_match_contracts() {
    let manifest = load_manifest();
    assert_eq!(manifest.schema_version, 1);
    assert_eq!(manifest.phase, 0);
    assert!(manifest.fixtures.len() >= 3);

    let root = fixture_root();
    for entry in &manifest.fixtures {
        let source = fs::read_to_string(root.join(&entry.path))
            .unwrap_or_else(|e| panic!("failed reading {}: {e}", entry.path));
        let (render_opts, mut standalone_opts) = build_options(entry);

        let rendered = Renderer::with_options(&render_opts)
            .render(&source)
            .unwrap_or_else(|e| panic!("render failed for {}: {e}", entry.id));
        if entry.standalone.from_metadata
            && let Some(meta) = rendered.document.metadata.as_ref()
        {
            standalone_opts.apply_metadata(meta);
        }
        if cfg!(feature = "references") {
            assert!(
                rendered.document.diagnostics.is_empty(),
                "unexpected diagnostics in {}: {:?}",
                entry.id,
                rendered.document.diagnostics
            );
        } else {
            let unexpected: Vec<_> = rendered
                .document
                .diagnostics
                .iter()
                .filter(|d| {
                    let msg = d.message.as_deref().unwrap_or("");
                    !msg.contains("require the references feature")
                        && !msg.contains("unresolved citation")
                })
                .collect();
            assert!(
                unexpected.is_empty(),
                "unexpected diagnostics in {} (without references feature): {:?}",
                entry.id,
                unexpected
            );
        }

        let html_1 = render_standalone(&source, &render_opts, None, &standalone_opts)
            .unwrap_or_else(|e| panic!("standalone run 1 failed for {}: {e}", entry.id));
        let html_2 = render_standalone(&source, &render_opts, None, &standalone_opts)
            .unwrap_or_else(|e| panic!("standalone run 2 failed for {}: {e}", entry.id));
        assert_eq!(
            html_1, html_2,
            "non-deterministic standalone output detected for {}",
            entry.id
        );

        for needle in &entry.required_html {
            assert!(
                rendered.document.html.contains(needle) || html_1.contains(needle),
                "fixture {} missing required HTML {needle:?}",
                entry.id
            );
        }
        if cfg!(feature = "references") {
            for needle in &entry.required_html_with_references {
                assert!(
                    rendered.document.html.contains(needle),
                    "fixture {} missing required reference HTML {needle:?}",
                    entry.id
                );
            }
        }
        for needle in &entry.required_css {
            assert!(
                html_1.contains(needle),
                "fixture {} missing required CSS {needle:?}",
                entry.id
            );
        }
    }
}

#[test]
fn phase0_emitted_print_css_conforms_to_typesetting_subset() {
    let manifest = load_manifest();
    let root = fixture_root();

    let print_at_allow: BTreeSet<&str> = PRINT_ALLOWED_AT_RULES.iter().copied().collect();
    let subset_allow: BTreeSet<&str> = TYPESET_SUBSET_PROPERTIES.iter().copied().collect();
    let ignored_allow: BTreeSet<&str> = SCREEN_IGNORED_PROPERTIES.iter().copied().collect();

    // 1. Audit all standalone fixture styles (including light/dark theme emission).
    for entry in &manifest.fixtures {
        let source = fs::read_to_string(root.join(&entry.path)).unwrap();
        let (render_opts, mut standalone_opts) = build_options(entry);
        if entry.standalone.from_metadata
            && let Some(meta) = Renderer::with_options(&render_opts)
                .render(&source)
                .unwrap()
                .document
                .metadata
        {
            standalone_opts.apply_metadata(&meta);
        }
        let theme = Theme::light();
        let html = render_standalone(&source, &render_opts, Some(&theme), &standalone_opts)
            .unwrap_or_else(|e| panic!("themed standalone failed for {}: {e}", entry.id));
        let styles = extract_style_blocks(&html);
        assert!(
            !styles.is_empty(),
            "expected <style> block for {}",
            entry.id
        );

        for css in styles {
            let audit = audit_css(css);
            assert!(
                audit.bad_tokens.is_empty(),
                "CSS syntax errors in fixture {}: {:?}",
                entry.id,
                audit.bad_tokens
            );
            for rule in &audit.print_at_rules {
                assert!(
                    print_at_allow.contains(rule.as_str()),
                    "disallowed @{} inside @media print in fixture {}",
                    rule,
                    entry.id
                );
            }
            for prop in &audit.print_properties {
                assert!(
                    subset_allow.contains(prop.as_str()),
                    "property {prop:?} inside @media print is outside TYPESET_SUBSET_PROPERTIES (fixture {})",
                    entry.id
                );
            }
            for prop in &audit.all_properties {
                assert!(
                    subset_allow.contains(prop.as_str()) || ignored_allow.contains(prop.as_str()),
                    "unclassified CSS property {prop:?} in fixture {} stylesheet",
                    entry.id
                );
            }
        }
    }

    // 2. Audit build_paged_media_css across configuration matrix.
    let matrix = [
        (StandaloneOptions::default(), "en", false),
        (
            StandaloneOptions {
                page_size: Some("A4".to_owned()),
                page_margin: Some("18mm 16mm".to_owned()),
                spread: true,
                target_counter_pages: true,
                paged_footnotes_css: true,
                print_link_urls: true,
                ..StandaloneOptions::default()
            },
            "ja",
            true,
        ),
        (
            StandaloneOptions {
                page_size: Some("JIS-B5".to_owned()),
                page_margin: Some("20mm 18mm".to_owned()),
                spread: true,
                target_counter_pages: true,
                paged_footnotes_css: false,
                print_link_urls: false,
                ..StandaloneOptions::default()
            },
            "en",
            false,
        ),
        (
            StandaloneOptions {
                page_size: Some("A4 landscape".to_owned()),
                page_margin: Some("20mm 15mm".to_owned()),
                columns: Some(2),
                column_separator: true,
                header: Some("極秘資料".to_owned()),
                footer: Some("Page {page} / {pages}".to_owned()),
                watermark: Some("DRAFT".to_owned()),
                classification: Some("社外秘".to_owned()),
                spread: true,
                ..StandaloneOptions::default()
            },
            "ja",
            false,
        ),
        (
            StandaloneOptions {
                font_family: Some("DejaVu Serif, serif".to_owned()),
                east_asian_font: Some("Noto Serif JP".to_owned()),
                font_size: Some("10.5pt".to_owned()),
                line_height: Some("1.75".to_owned()),
                page_grid: Some("40x32".to_owned()),
                indent_paragraphs: Some("1em".to_owned()),
                hanging_indent: Some("1.5em".to_owned()),
                cover_page: true,
                include_title_page: true,
                design_system: Some("gov".to_owned()),
                ..StandaloneOptions::default()
            },
            "ja",
            false,
        ),
        (
            StandaloneOptions {
                hanging_indent: Some("1.5em".to_owned()),
                ..StandaloneOptions::default()
            },
            "en",
            false,
        ),
    ];

    for (idx, (opts, lang, has_fn)) in matrix.iter().enumerate() {
        let css = build_paged_media_css(opts, lang, *has_fn);
        let audit = audit_css(&css);
        assert!(
            audit.bad_tokens.is_empty(),
            "syntax errors in build_paged_media_css matrix[{idx}]: {:?}",
            audit.bad_tokens
        );
        for rule in &audit.print_at_rules {
            assert!(
                print_at_allow.contains(rule.as_str()),
                "disallowed @{rule} in build_paged_media_css matrix[{idx}]"
            );
        }
        for prop in &audit.print_properties {
            assert!(
                subset_allow.contains(prop.as_str()),
                "property {prop:?} in build_paged_media_css matrix[{idx}] outside TYPESET_SUBSET_PROPERTIES"
            );
        }
    }
}

#[test]
fn phase0_css_subset_paged_media_and_ja_contract_coverage() {
    let opts = StandaloneOptions {
        page_size: Some("JIS-B5".to_owned()),
        page_margin: Some("20mm 18mm".to_owned()),
        writing_mode: WritingMode::Vertical,
        spread: true,
        target_counter_pages: true,
        paged_footnotes_css: true,
        print_link_urls: true,
        ..StandaloneOptions::default()
    };
    let paged_css = build_paged_media_css(&opts, "ja", true);

    for token in [
        "@media print",
        "@page",
        "@page :first",
        "@page :left",
        "@page :right",
        "@top-left",
        "@top-right",
        "@bottom-left",
        "@bottom-center",
        "@bottom-right",
        "@footnote",
        "string-set: doc-title content(text);",
        "string(doc-title)",
        "counter(page)",
        "counter(pages)",
        "target-counter(attr(href url), page)",
        "leader(var(--sorane-toc-leader, '・'))",
        "--sorane-toc-leader: \"・\";",
        "float: footnote;",
        "::footnote-call",
        "::footnote-marker",
        "break-after: avoid;",
        "break-inside: avoid;",
        "orphans: 3;",
        "widows: 3;",
        "display: table-header-group;",
    ] {
        assert!(
            paged_css.contains(token),
            "build_paged_media_css missing baseline token {token:?}"
        );
    }

    for token in [
        "writing-mode: vertical-rl;",
        "text-orientation: mixed;",
        "text-combine-upright: all;",
        "text-emphasis: filled dot;",
        "line-break: strict;",
        "hanging-punctuation: allow-end;",
        "break-before: page;",
        "break-before: right;",
        "break-before: left;",
        "page: landscape;",
        "page: portrait;",
        "page: wide;",
        "page: cover;",
        "page: colophon;",
    ] {
        assert!(
            BASE_CSS.contains(token),
            "BASE_CSS missing baseline token {token:?}"
        );
    }
}

#[test]
fn phase0_soranedocs_compat_and_tracked_gaps() {
    let manifest = load_manifest();
    assert!(
        manifest.tracked_gaps.is_empty(),
        "all Phase 1 soraneDocs gaps are resolved and should be cleared from tracked_gaps"
    );

    let root = fixture_root();
    let gaps_src = fs::read_to_string(root.join("04-soranedocs-gaps.md")).unwrap();

    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        ..RenderOptions::default()
    };
    let rendered = Renderer::with_options(&render_opts)
        .render(&gaps_src)
        .expect("render 04-soranedocs-gaps.md");
    let meta = rendered
        .document
        .metadata
        .as_ref()
        .expect("expected front matter metadata in 04-soranedocs-gaps.md");

    let standalone_opts = StandaloneOptions::from_metadata(meta);
    let html = render_standalone(&gaps_src, &render_opts, None, &standalone_opts)
        .expect("render standalone 04-soranedocs-gaps.md");

    assert!(html.contains("class=\"sorane-finding-summary\""), "{html}");
    assert!(
        html.contains("class=\"sorane-finding-summary-empty\""),
        "{html}"
    );
    assert!(html.contains("class=\"sorane-ioc\""), "{html}");
    assert!(html.contains("class=\"sorane-ioc-table\""), "{html}");
    assert!(html.contains("<code>example[.]invalid</code>"), "{html}");
    assert!(html.contains("class=\"sorane-timeline\""), "{html}");
    assert!(html.contains("class=\"sorane-timeline-list\""), "{html}");
    assert!(html.contains("2026-12-18"), "{html}");
    assert!(!html.contains(":::finding-summary"), "{html}");
    assert!(!html.contains(":::ioc"), "{html}");
    assert!(!html.contains(":::timeline"), "{html}");

    #[cfg(feature = "references")]
    {
        for (marker, expected_lang, expected_loc) in [
            ("::: bibliography en-US", "en-US", "en-US"),
            ("::: bibliography ja-JP", "ja-JP", "ja-JP"),
            ("::: bibliography 1041", "ja-JP", "1041"),
        ] {
            let src = format!(
                "Cite [@k1].\n\n{marker}\n\n```bibtex\n@article{{k1,\n  title = {{Locale Test}},\n  author = {{Doe, Jane}},\n  year = {{2026}}\n}}\n```\n"
            );
            let bib_html = Renderer::with_options(&render_opts)
                .render(&src)
                .expect("render bibliography locale")
                .document
                .html;
            assert!(
                bib_html.contains(&format!("lang=\"{expected_lang}\"")),
                "expected lang={expected_lang} for {marker}: {bib_html}"
            );
            assert!(
                bib_html.contains(&format!("data-locale=\"{expected_loc}\"")),
                "expected data-locale={expected_loc} for {marker}: {bib_html}"
            );
        }
    }
}

#[test]
fn phase1a_wave1_tier1_gaps_resolved() {
    let opts = RenderOptions::default();

    // 1. inline-emphasis-alias: [text]{.emphasis} matches [text]{.em}
    let em_alias = Renderer::with_options(&opts)
        .render("[強調]{.emphasis}")
        .unwrap()
        .document
        .html;
    let em_short = Renderer::with_options(&opts)
        .render("[強調]{.em}")
        .unwrap()
        .document
        .html;
    assert_eq!(em_alias, em_short);
    assert!(em_alias.contains("<span class=\"sorane-emphasis\">強調</span>"));

    // 2. directive-columnbreak-standalone: HTML, Typst, AI Markdown, and inside :::columns
    let cb_src = "左段。\n\n::: columnbreak\n\n右段。\n";
    let cb_html = Renderer::with_options(&opts)
        .render(cb_src)
        .unwrap()
        .document
        .html;
    assert!(
        cb_html.contains("<hr class=\"sorane-columnbreak\" aria-hidden=\"true\">"),
        "{cb_html}"
    );
    let cb_typst = export_typst(cb_src, &opts, &TypstExportOptions::default()).unwrap();
    assert!(cb_typst.contains("#colbreak()"), "{cb_typst}");
    let cb_ai = export_ai_markdown(cb_src, &opts, &AiMarkdownOptions::default()).unwrap();
    assert!(
        !cb_ai.markdown.contains("columnbreak"),
        "{}",
        cb_ai.markdown
    );

    let cols_src = ":::columns 2\nA\n\n:::columnbreak\n\nB\n:::\n";
    let cols_html = Renderer::with_options(&opts)
        .render(cols_src)
        .unwrap()
        .document
        .html;
    assert!(
        cols_html.contains("class=\"sorane-columns\""),
        "{cols_html}"
    );
    assert!(
        !cols_html.contains("sorane-columnbreak"),
        "inside :::columns should split grid columns, not emit standalone hr: {cols_html}"
    );

    // 3. paragraph-attr-align: general paragraphs + seq backwards compatibility
    let attr_src = "\
中央揃え。 {#p-centered align=center}

両端揃え。 {align=justify}

Both揃え。 {align=both}

均等割り付け。 {#p-dist text-align=distribute}

不明属性。 {foo=bar}

図 {{seq:figure}} {#setup align=right}
";
    let attr_html = Renderer::with_options(&opts)
        .render(attr_src)
        .unwrap()
        .document
        .html;
    assert!(
        attr_html.contains("<p id=\"p-centered\" class=\"sorane-align-center\">中央揃え。</p>"),
        "{attr_html}"
    );
    assert!(
        attr_html.contains("<p class=\"sorane-align-justify\">両端揃え。</p>"),
        "{attr_html}"
    );
    assert!(
        attr_html.contains("<p class=\"sorane-align-justify\">Both揃え。</p>"),
        "{attr_html}"
    );
    assert!(
        attr_html.contains("<p id=\"p-dist\" class=\"sorane-align-distribute\">均等割り付け。</p>"),
        "{attr_html}"
    );
    assert!(
        attr_html.contains("不明属性。 {foo=bar}"),
        "unknown attr should stay literal: {attr_html}"
    );
    assert!(
        attr_html.contains("<p id=\"setup\" align=\"right\">図 1</p>"),
        "seq paragraph compatibility must remain intact: {attr_html}"
    );

    // 4. endnote-prefix-separation: independent numbering, backlinks, and duplicate refs
    let notes_src = "\
本文[^fn1]と文末注[^en-1]と再参照[^en-1]と第2文末注[^en-2]。

[^fn1]: 通常脚注テキスト。

[^en-1]: 第1文末注テキスト。

[^en-2]: 第2文末注テキスト。
";
    let paged_opts = RenderOptions {
        footnotes: FootnoteMode::InlinePaged,
        ..RenderOptions::default()
    };
    let paged_html = Renderer::with_options(&paged_opts)
        .render(notes_src)
        .unwrap()
        .document
        .html;
    assert!(
        paged_html.contains("<span class=\"footnote\" id=\"sorane-fn-1\" role=\"doc-footnote\">通常脚注テキスト。</span>"),
        "{paged_html}"
    );
    assert!(
        paged_html.contains("<sup class=\"endnote-reference\"><a href=\"#sorane-en-1\" id=\"sorane-enref-1-1\" role=\"doc-noteref\">1</a></sup>"),
        "{paged_html}"
    );
    assert!(
        paged_html.contains("<sup class=\"endnote-reference\"><a href=\"#sorane-en-1\" id=\"sorane-enref-1-2\" role=\"doc-noteref\">1</a></sup>"),
        "{paged_html}"
    );
    assert!(
        paged_html.contains("<sup class=\"endnote-reference\"><a href=\"#sorane-en-2\" id=\"sorane-enref-2-1\" role=\"doc-noteref\">2</a></sup>"),
        "{paged_html}"
    );
    assert!(
        paged_html.contains("<section class=\"sorane-endnotes\" role=\"doc-endnotes\">"),
        "{paged_html}"
    );
    assert!(
        paged_html.contains("id=\"sorane-en-1\" role=\"doc-endnote\"")
            && paged_html.contains("href=\"#sorane-enref-1-1\"")
            && paged_html.contains("href=\"#sorane-enref-1-2\""),
        "{paged_html}"
    );
    assert!(
        paged_html.contains("id=\"sorane-en-2\" role=\"doc-endnote\"")
            && paged_html.contains("href=\"#sorane-enref-2-1\""),
        "{paged_html}"
    );

    let endnotes_html = Renderer::with_options(&opts)
        .render(notes_src)
        .unwrap()
        .document
        .html;
    assert!(
        endnotes_html
            .contains("class=\"footnote-definition\" id=\"sorane-fn-1\" role=\"doc-footnote\""),
        "{endnotes_html}"
    );
    assert!(
        endnotes_html
            .contains("class=\"endnote-definition\" id=\"sorane-en-1\" role=\"doc-endnote\"")
            && endnotes_html.contains("href=\"#sorane-enref-1-1\"")
            && endnotes_html.contains("href=\"#sorane-enref-1-2\""),
        "{endnotes_html}"
    );
    assert!(
        endnotes_html
            .contains("class=\"endnote-definition\" id=\"sorane-en-2\" role=\"doc-endnote\""),
        "{endnotes_html}"
    );
}

#[test]
fn phase1a_wave2_tier2_gaps_resolved() {
    use base64::Engine as _;

    let render_opts = RenderOptions::default();

    // 1. Separate margin_top/right/bottom/left + orientation-only + columns + column_separator
    let split_src = "\
---
title: Split Margins
orientation: landscape
margin_top: 25mm
margin_left: 12mm
columns: 2
column_separator: true
header: Custom Header
footer: \"Page {page} of {pages}\"
even_and_odd_headers: true
watermark: \"DRAFT & <TEST>\"
tlp: amber
---

# 見出し

本文テキスト。
";
    let split_doc = Renderer::with_options(&render_opts)
        .render(split_src)
        .unwrap();
    let split_meta = split_doc.document.metadata.as_ref().unwrap();
    let mut split_opts = StandaloneOptions::from_metadata(split_meta);
    split_opts.include_title_page = true;
    assert_eq!(split_opts.page_size.as_deref(), Some("landscape"));
    assert_eq!(
        split_opts.page_margin.as_deref(),
        Some("25mm 16mm 18mm 12mm")
    );
    assert_eq!(split_opts.columns, Some(2));
    assert!(split_opts.column_separator);
    assert!(split_opts.spread);
    assert_eq!(split_opts.classification.as_deref(), Some("TLP:AMBER"));

    let split_html = render_standalone(split_src, &render_opts, None, &split_opts).unwrap();
    assert!(split_html.contains("size: landscape;"), "{split_html}");
    assert!(
        split_html.contains("margin: 25mm 16mm 18mm 12mm;"),
        "{split_html}"
    );
    assert!(
        split_html.contains(
            ".sorane-document { column-count: 2; column-gap: 8mm; column-rule: 0.5pt solid #888; }"
        ),
        "{split_html}"
    );
    assert!(
        split_html
            .contains("@top-left { content: \"Custom Header\"; font-size: 9pt; color: #555; }"),
        "{split_html}"
    );
    assert!(
        split_html.contains(
            "@bottom-right { content: \"Page \" counter(page) \" of \" counter(pages); font-size: 9pt; color: #555; }"
        ),
        "{split_html}"
    );
    assert!(
        split_html.contains("@top-center { content: \"TLP:AMBER\";"),
        "{split_html}"
    );
    assert!(split_html.contains("@bottom-center { content: \"TLP:AMBER\"; font-size: 12pt;"));
    assert!(!split_html.contains("@bottom-center { content: none; }"));
    assert!(
        split_html.contains("<meta name=\"sorane.classification\" content=\"TLP:AMBER\">"),
        "{split_html}"
    );
    assert!(
        split_html.contains("<p class=\"sorane-titlepage-classification\">TLP:AMBER</p>"),
        "{split_html}"
    );
    assert!(split_html.contains("@page :left"), "{split_html}");
    assert!(split_html.contains("@page :right"), "{split_html}");

    // Decode SVG watermark Data URI and verify valid XML escaping
    let marker = "background-image: url(\"data:image/svg+xml;base64,";
    let b64_start = split_html.find(marker).expect("missing watermark data URI") + marker.len();
    let b64_end = split_html[b64_start..].find("\");").unwrap() + b64_start;
    let svg_bytes = base64::engine::general_purpose::STANDARD
        .decode(&split_html[b64_start..b64_end])
        .expect("valid base64 watermark SVG");
    let svg = String::from_utf8(svg_bytes).expect("utf8 SVG");
    assert!(svg.starts_with("<svg "), "{svg}");
    assert!(svg.contains("DRAFT &amp; &lt;TEST&gt;"), "{svg}");

    // 2. Nested page.* front matter + sensitivity alias + plain footer
    let nested_src = "\
---
title: Nested Page Config
sensitivity: Confidential
page:
  size: JIS-B5
  orientation: portrait
  margins:
    top: 22mm
    right: 14mm
  columns: 3
  header: Nested Header
  footer: Internal Footer
---

Body.
";
    let nested_meta = Renderer::with_options(&render_opts)
        .render(nested_src)
        .unwrap()
        .document
        .metadata
        .unwrap();
    let nested_opts = StandaloneOptions::from_metadata(&nested_meta);
    assert_eq!(nested_opts.page_size.as_deref(), Some("JIS-B5 portrait"));
    assert_eq!(
        nested_opts.page_margin.as_deref(),
        Some("22mm 14mm 18mm 16mm")
    );
    assert_eq!(nested_opts.columns, Some(3));
    assert_eq!(nested_opts.header.as_deref(), Some("Nested Header"));
    assert_eq!(nested_opts.footer.as_deref(), Some("Internal Footer"));
    assert_eq!(nested_opts.classification.as_deref(), Some("Confidential"));

    // 3. Injection safety: </style><script> in header/footer/watermark/classification
    let inject_src = "\
---
title: Safe
header: \"</style><script>alert(1)</script>\"
footer: \"</style><script>alert(2)</script>\"
watermark: \"</style><script>alert(3)</script>\"
機密区分: \"</style><script>alert(4)</script>\"
---

Body.
";
    let inject_meta = Renderer::with_options(&render_opts)
        .render(inject_src)
        .unwrap()
        .document
        .metadata
        .unwrap();
    let inject_opts = StandaloneOptions::from_metadata(&inject_meta);
    let inject_html = render_standalone(inject_src, &render_opts, None, &inject_opts).unwrap();
    let lower = inject_html.to_ascii_lowercase();
    assert_eq!(lower.matches("</style").count(), 1, "{inject_html}");
    let after_style = lower.split_once("</style>").unwrap().1;
    assert!(!after_style.contains("<script"), "{inject_html}");

    // 4. ::: section variants (block, marker + end, consecutive markers, EOF), AI export, Typst, and CSS audit
    let sec_src = "\
::: section next-page size=A4 orientation=landscape columns=2 column_separator=true page_number=1 header=\"Sec 1\" footer=\"Foot 1\"
ブロック形式セクション。
:::

::: section odd-page columns=1
マーカー形式セクション1。

::: section end

::: section even-page size=JIS-B5 margin=15mm
マーカー形式セクション2。

::: section next-column
EOF まで続くセクション3。
";
    let sec_html =
        render_standalone(sec_src, &render_opts, None, &StandaloneOptions::default()).unwrap();
    assert!(
        sec_html.contains("data-sorane-section=\"sorane-sec-1\""),
        "{sec_html}"
    );
    assert!(
        sec_html.contains("sorane-section-break-next-page"),
        "{sec_html}"
    );
    assert!(
        sec_html.contains("data-sorane-section=\"sorane-sec-2\""),
        "{sec_html}"
    );
    assert!(
        sec_html.contains("sorane-section-break-odd-page"),
        "{sec_html}"
    );
    assert!(
        sec_html.contains("data-sorane-section=\"sorane-sec-3\""),
        "{sec_html}"
    );
    assert!(
        sec_html.contains("sorane-section-break-even-page"),
        "{sec_html}"
    );
    assert!(
        sec_html.contains("data-sorane-section=\"sorane-sec-4\""),
        "{sec_html}"
    );
    assert!(
        sec_html.contains("sorane-section-break-next-column"),
        "{sec_html}"
    );
    assert!(sec_html.contains("@page sorane-sec-1"), "{sec_html}");
    assert!(sec_html.contains("size: A4 landscape;"), "{sec_html}");
    assert!(
        sec_html.contains(
            ".sorane-section-1 { page: sorane-sec-1; column-count: 2; column-gap: 8mm; column-rule: 0.5pt solid #888; counter-reset: page 1; }"
        ),
        "{sec_html}"
    );
    assert!(
        sec_html.contains(".sorane-section-2 { column-count: 1; }"),
        "{sec_html}"
    );
    assert!(sec_html.contains("@page sorane-sec-3"), "{sec_html}");
    assert!(sec_html.contains("size: JIS-B5;"), "{sec_html}");
    assert!(sec_html.contains("margin: 15mm;"), "{sec_html}");
    assert!(!sec_html.contains("::: section end"), "{sec_html}");

    let ai = export_ai_markdown(sec_src, &render_opts, &AiMarkdownOptions::default()).unwrap();
    assert!(!ai.markdown.contains("::: section"), "{}", ai.markdown);
    assert!(!ai.markdown.contains("sorane-section"), "{}", ai.markdown);
    assert!(
        ai.markdown.contains("ブロック形式セクション。"),
        "{}",
        ai.markdown
    );
    assert!(
        ai.markdown.contains("EOF まで続くセクション3。"),
        "{}",
        ai.markdown
    );

    let typst = export_typst(sec_src, &render_opts, &TypstExportOptions::default()).unwrap();
    assert!(typst.contains("#pagebreak()"), "{typst}");
    assert!(typst.contains("#pagebreak(to: \"odd\")"), "{typst}");
    assert!(typst.contains("#pagebreak(to: \"even\")"), "{typst}");
    assert!(typst.contains("#colbreak()"), "{typst}");

    // Verify all emitted CSS in split_html and sec_html passes strict AST subset audit.
    let print_at_allow: BTreeSet<&str> = PRINT_ALLOWED_AT_RULES.iter().copied().collect();
    let subset_allow: BTreeSet<&str> = TYPESET_SUBSET_PROPERTIES.iter().copied().collect();
    for (label, html) in [("split", &split_html), ("section", &sec_html)] {
        for css in extract_style_blocks(html) {
            let audit = audit_css(css);
            assert!(
                audit.bad_tokens.is_empty(),
                "CSS bad tokens in {label}: {:?}",
                audit.bad_tokens
            );
            for rule in &audit.print_at_rules {
                assert!(
                    print_at_allow.contains(rule.as_str()),
                    "disallowed @{rule} in {label}"
                );
            }
            for prop in &audit.print_properties {
                assert!(
                    subset_allow.contains(prop.as_str()),
                    "disallowed property {prop:?} in {label}"
                );
            }
        }
    }
}

#[test]
fn phase0_webpub_multi_chapter_manifest_and_determinism() {
    let dir = fixture_root().join("05-webpub-multi");
    let entries = vec![
        PublicationEntry {
            url: "01-ch1.html".to_owned(),
            title: "第1章 序論".to_owned(),
            rel: None,
        },
        PublicationEntry {
            url: "02-ch2.html".to_owned(),
            title: "第2章 レイアウト".to_owned(),
            rel: None,
        },
        PublicationEntry {
            url: "03-colophon.html".to_owned(),
            title: "奥付".to_owned(),
            rel: None,
        },
    ];
    let resources = vec!["publication.css".to_owned()];

    // Verify all chapters render cleanly and deterministically.
    for file in ["01-ch1.md", "02-ch2.md", "03-colophon.md"] {
        let src = fs::read_to_string(dir.join(file)).unwrap();
        let a = render_standalone(
            &src,
            &RenderOptions::default(),
            None,
            &StandaloneOptions::default(),
        )
        .unwrap();
        let b = render_standalone(
            &src,
            &RenderOptions::default(),
            None,
            &StandaloneOptions::default(),
        )
        .unwrap();
        assert_eq!(a, b, "chapter {file} render not deterministic");
    }

    for (mode, expected_progression) in [
        (WritingMode::Horizontal, "ltr"),
        (WritingMode::Vertical, "rtl"),
    ] {
        let cfg = PublicationConfig {
            title: Some("soraneMark 複数章検証".to_owned()),
            author: Some("soraneMark Contributors".to_owned()),
            lang: Some("ja".to_owned()),
            size: Some("JIS-B5".to_owned()),
            margin: Some("20mm 18mm".to_owned()),
            writing_mode: mode,
            spread: true,
            ..PublicationConfig::default()
        };
        let manifest_1 = generate_webpub_manifest(&cfg, &entries, &resources);
        let manifest_2 = generate_webpub_manifest(&cfg, &entries, &resources);
        assert_eq!(manifest_1, manifest_2);
        assert_eq!(manifest_1["readingProgression"], expected_progression);
        assert_eq!(
            manifest_1["conformsTo"],
            "https://github.com/vivliostyle/vivliostyle-cli"
        );
        assert_eq!(manifest_1["readingOrder"].as_array().unwrap().len(), 3);
        assert_eq!(manifest_1["resources"].as_array().unwrap().len(), 1);

        let viv_1 = generate_vivliostyle_config(&cfg, &entries, Some("publication.css"));
        let viv_2 = generate_vivliostyle_config(&cfg, &entries, Some("publication.css"));
        assert_eq!(viv_1, viv_2);
        assert!(viv_1.contains("01-ch1.html"));
        assert!(viv_1.contains("JIS-B5"));
    }
}

#[test]
fn phase1a_wave3_frontmatter_typography_and_cover_resolved() {
    let render_opts = RenderOptions::default();

    // 1. Rich front matter typography, page_grid object, cover object, and design_system defaults.
    let src = "\
---
title: Front Matter Spec
lang: ja
design_system: book
font: DejaVu Serif
east_asian_font: Noto Serif JP
font_size: 11
page_line_pitch: 18pt
page_grid:
  chars_per_line: 40
  lines_per_page: 30
indent_paragraphs: true
hanging_indent: 1.5em
cover:
  badge: DRAFT
  organization: sorane-dev
  subtitle: Typography Pipeline
---

# 第1章

本文段落。
";
    let rendered = Renderer::with_options(&render_opts).render(src).unwrap();
    let meta = rendered.document.metadata.as_ref().unwrap();
    let opts = StandaloneOptions::from_metadata(meta);
    assert_eq!(opts.design_system.as_deref(), Some("book"));
    assert_eq!(opts.font_family.as_deref(), Some("\"DejaVu Serif\""));
    assert_eq!(opts.east_asian_font.as_deref(), Some("\"Noto Serif JP\""));
    assert_eq!(opts.font_size.as_deref(), Some("11pt"));
    assert_eq!(opts.line_height.as_deref(), Some("18pt"));
    assert_eq!(opts.page_grid.as_deref(), Some("40x30"));
    assert_eq!(opts.indent_paragraphs.as_deref(), Some("1em"));
    assert_eq!(opts.hanging_indent.as_deref(), Some("1.5em"));
    assert!(opts.cover_page);
    assert!(opts.include_title_page);

    let html = rendered.standalone_html(&opts);
    assert!(
        html.contains("font-family: \"DejaVu Serif\", \"Noto Serif JP\";"),
        "{html}"
    );
    assert!(html.contains("font-size: 11pt;"), "{html}");
    assert!(html.contains("line-height: 18pt;"), "{html}");
    assert!(html.contains("p { text-indent: 1em; }"), "{html}");
    assert!(
        html.contains(
            ".sorane-bibliography li, .sorane-hanging { padding-inline-start: 1.5em; text-indent: -1.5em; }"
        ),
        "{html}"
    );
    assert!(html.contains("@page cover {"), "{html}");
    assert!(
        html.contains(".sorane-titlepage { page: cover; break-after: page; }"),
        "{html}"
    );
    assert!(
        html.contains("<meta name=\"sorane.design-system\" content=\"book\">"),
        "{html}"
    );
    assert!(
        html.contains("<meta name=\"sorane.page-grid\" content=\"40x30\">"),
        "{html}"
    );
    assert!(html.contains("data-design-system=\"book\""), "{html}");
    assert!(
        html.contains("<p class=\"sorane-titlepage-badge\">DRAFT</p>"),
        "{html}"
    );
    assert!(html.contains("<p>sorane-dev</p>"), "{html}");
    assert!(
        html.contains("<p class=\"sorane-titlepage-subtitle\">Typography Pipeline</p>"),
        "{html}"
    );

    // 2. design_system presets apply only to unset fields (explicit metadata overrides preset).
    let gov_src = "---\ndesign_system: gov\nfont_size: 12pt\n---\n\n# 概要\n";
    let gov_meta = Renderer::with_options(&render_opts)
        .render(gov_src)
        .unwrap()
        .document
        .metadata
        .unwrap();
    let gov_opts = StandaloneOptions::from_metadata(&gov_meta);
    assert_eq!(gov_opts.page_margin.as_deref(), Some("25mm 20mm"));
    assert_eq!(gov_opts.font_size.as_deref(), Some("12pt"));
    assert_eq!(gov_opts.line_height.as_deref(), Some("1.6"));

    // 3. CSS hanging_indent without indent_paragraphs applies to body paragraphs directly.
    let hang_src =
        "---\nhanging_indent: 2em\npage_grid: true\ncover: true\n---\n\n# Ref\n\nBody.\n";
    let hang_rendered = Renderer::with_options(&render_opts)
        .render(hang_src)
        .unwrap();
    let hang_opts =
        StandaloneOptions::from_metadata(hang_rendered.document.metadata.as_ref().unwrap());
    assert_eq!(hang_opts.page_grid.as_deref(), Some("lines"));
    assert_eq!(hang_opts.line_height.as_deref(), Some("1.75"));
    let hang_html = hang_rendered.standalone_html(&hang_opts);
    assert!(
        hang_html.contains("p { padding-inline-start: 2em; text-indent: -2em; }"),
        "{hang_html}"
    );

    // 4. CSS injection values are strictly rejected.
    let evil_src = "\
---
font_family: \"Arial; } </style><script>alert(1)</script>\"
east_asian_font: \"url(https://evil.example/x)\"
font_size: \"12pt; color: red\"
page_line_pitch: \"1.5; background: url(x)\"
indent_paragraphs: \"1em; } body { display: none\"
hanging_indent: \"-2em\"
design_system: \"gov;color:red\"
page_grid: \"40x30</style>\"
---

# Safe
";
    let evil_rendered = Renderer::with_options(&render_opts)
        .render(evil_src)
        .unwrap();
    let evil_opts =
        StandaloneOptions::from_metadata(evil_rendered.document.metadata.as_ref().unwrap());
    assert!(evil_opts.font_family.is_none());
    assert!(evil_opts.east_asian_font.is_none());
    assert!(evil_opts.font_size.is_none());
    assert!(evil_opts.line_height.is_none());
    assert!(evil_opts.indent_paragraphs.is_none());
    assert!(evil_opts.hanging_indent.is_none());
    assert!(evil_opts.design_system.is_none());
    assert!(evil_opts.page_grid.is_none());
    let evil_html = evil_rendered.standalone_html(&evil_opts);
    let lower = evil_html.to_ascii_lowercase();
    assert_eq!(lower.matches("</style").count(), 1, "{evil_html}");
    let after_style = lower.split_once("</style>").unwrap().1;
    assert!(!after_style.contains("<script"), "{evil_html}");
}
