// SPDX-License-Identifier: MIT OR Apache-2.0

//! SemVer v1.0 public API contract test for `sorane-mark`.
//!
//! Guards against accidental breaking renames, trait regressions (`Send + Sync`),
//! `#[non_exhaustive]` regressions, or JSON/schema contract breaks.

#[cfg(feature = "spec-core")]
use std::collections::BTreeMap;

use sorane_mark::{
    Audience, BASE_CSS, ChangeKind, CriticChangeKind, CriticMarkup, CvssSeverity, CvssVersion,
    DiagnosticKind, DiffSeverity, Document, DocumentAnalysis, DocumentBlock, DocumentInline,
    DocumentIr, EditionContainerMode, ExtractedSpecsDocument, FenceBlock, FenceBlockDocument,
    FenceCapabilities, FenceCellTone, FenceDocumentMode, FenceInline, FenceOutputKind,
    FenceTableAlign, FootnoteMode, HeadingIds, LabelKind, LinkKind, LintError, LintOptions,
    LintProfile, LintReport, LintSeverity, ManualProfile, Metadata, MetadataError, MetadataFormat,
    PreviewFormat, ProjectConfig, RenderOptions, RenderedDocument, Renderer, RuleLevel,
    SPEC_DIFF_SCHEMA_VERSION, SPEC_GRAPH_SCHEMA_VERSION, SPEC_SUITE_SCHEMA_VERSION,
    SPECS_SCHEMA_VERSION, SchemaTarget, SheetImage, SlideDeckIr, SlideLayoutKind, SlideVisualBlock,
    SourceBlockKind, SpecDiffReport, SpecGraph, SpecSuiteAttachment, SpecSuiteChapterSpec,
    SpecSuiteComponent, SpecSuiteManifest, StandaloneOptions, StructuredPreview, Theme,
    ThemeStylesheet, ThemeTokenSource, ThemedDocument, WritingMode, analyze, build_spec_graph,
    calculate_cvss, chunk, diff_specs, export_ai_markdown, export_typst, extract_specs,
    fence_capabilities, fix_lint, generate_llms_txt, is_registered_fence_language, json_schema,
    lint, lint_workspace, parse_document, parse_metadata, parse_slide_deck, preview, render,
    render_fence, render_fence_blocks, render_fence_svg, render_standalone, render_with_theme,
    render_with_theme_pair, source_map, split_slides,
    typesetting::{Font as TypesetFont, Profile as TypesetProfile},
};

#[cfg(feature = "spec-core")]
use sorane_mark::{
    DECISION_VERIFY_SCHEMA_VERSION, DecisionVerificationReport, LawXmlFormat, ReferenceStatus,
    check_traceability, export_law_xml, verify_decision_tables,
};

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn core_types_are_send_and_sync() {
    assert_send_sync::<Renderer<'static>>();
    assert_send_sync::<RenderOptions>();
    assert_send_sync::<Document>();
    assert_send_sync::<ThemedDocument>();
    assert_send_sync::<RenderedDocument>();
    assert_send_sync::<Theme>();
    assert_send_sync::<ThemeStylesheet>();
    assert_send_sync::<Metadata>();
    assert_send_sync::<MetadataError>();
    assert_send_sync::<DocumentAnalysis>();
    assert_send_sync::<DocumentIr>();
    assert_send_sync::<SlideDeckIr>();
    assert_send_sync::<LintReport>();
    assert_send_sync::<LintOptions>();
    assert_send_sync::<LintError>();
    assert_send_sync::<ProjectConfig>();
    assert_send_sync::<SpecSuiteManifest>();
    assert_send_sync::<SpecSuiteAttachment>();
    assert_send_sync::<SpecSuiteComponent>();
    assert_send_sync::<SpecSuiteChapterSpec>();
    assert_send_sync::<FenceCapabilities>();
    assert_send_sync::<FenceBlockDocument>();
    assert_send_sync::<ExtractedSpecsDocument>();
    assert_send_sync::<SpecGraph>();
    assert_send_sync::<SpecDiffReport>();
    assert_send_sync::<StructuredPreview>();
    #[cfg(feature = "spec-core")]
    assert_send_sync::<DecisionVerificationReport>();
}

#[test]
fn core_entry_points_and_schema_versions_remain_stable() {
    assert!(!BASE_CSS.is_empty());
    assert_eq!(SPECS_SCHEMA_VERSION, "sorane-mark/specs/v1");
    assert_eq!(SPEC_DIFF_SCHEMA_VERSION, "sorane-mark/spec-diff/v1");
    assert_eq!(SPEC_GRAPH_SCHEMA_VERSION, "sorane-mark/spec-graph/v1");
    assert_eq!(SPEC_SUITE_SCHEMA_VERSION, "sorane-mark/spec-suite/v1");
    #[cfg(feature = "spec-core")]
    assert_eq!(
        DECISION_VERIFY_SCHEMA_VERSION,
        "sorane-mark/decision-verify/v1"
    );

    let md = "---\ntitle: v1 Contract\n---\n\n# Overview\n\nHello **soraneMark**.\n";
    let opts = RenderOptions::default();

    let meta =
        parse_metadata("title: v1 Contract\n", MetadataFormat::Yaml).expect("parse_metadata");
    assert_eq!(meta.format, MetadataFormat::Yaml);

    let doc = render(md, &opts).expect("render");
    assert!(doc.html.contains("Hello"));

    let light = Theme::light();
    let dark = Theme::dark();
    let themed = render_with_theme(md, &opts, &light).expect("render_with_theme");
    assert!(!themed.stylesheet.css.is_empty());

    let dual = render_with_theme_pair(md, &opts, &light, &dark).expect("render_with_theme_pair");
    assert!(!dual.stylesheet.css.is_empty());

    let rendered = Renderer::with_options(&opts)
        .theme(&light)
        .render(md)
        .expect("Renderer::render");
    assert!(rendered.stylesheet.is_some());

    let standalone =
        render_standalone(md, &opts, Some(&light), &StandaloneOptions::default()).expect("html");
    assert!(standalone.starts_with("<!DOCTYPE html>"));

    let analysis = analyze(md, &opts).expect("analyze");
    assert_eq!(analysis.headings.len(), 1);
    let _sm = source_map(md, &opts).expect("source_map");

    let lint_rep = lint(md, &opts, &LintOptions::default()).expect("lint");
    assert_eq!(lint_rep.summary.errors, 0);
    let _ws_rep =
        lint_workspace(&[("index.md", md)], &opts, &LintOptions::default()).expect("workspace");
    let _fix = fix_lint(md, &opts, &LintOptions::default()).expect("fix_lint");

    let ir = parse_document(md, &opts).expect("parse_document");
    assert!(!ir.blocks.is_empty());

    let deck =
        parse_slide_deck("# Slide 1\n\n---\n\n# Slide 2\n", &opts).expect("parse_slide_deck");
    assert_eq!(deck.slides.len(), 2);
    let slides = split_slides("# Slide 1\n\n---\n\n# Slide 2\n", &[]);
    assert_eq!(slides.len(), 2);

    let chunks = chunk(md, &opts, &Default::default()).expect("chunk");
    assert!(!chunks.chunks.is_empty());

    let ai = export_ai_markdown(md, &opts, &Default::default()).expect("export_ai_markdown");
    assert!(ai.markdown.contains("Overview"));
    let llms = generate_llms_txt(&[], &Default::default());
    assert!(!llms.is_empty());

    let typst = export_typst(md, &opts, &Default::default()).expect("export_typst");
    assert!(typst.contains("Overview"));

    assert!(is_registered_fence_language("qr"));
    let caps = fence_capabilities("qr").expect("qr capabilities");
    assert_eq!(caps.canonical, "qr");
    let qr_html = render_fence("https://sorane.dev", "qr")
        .expect("qr recognized")
        .expect("render_fence");
    assert!(qr_html.contains("data:image/svg+xml"));
    let qr_svg = render_fence_svg("https://sorane.dev", "qr")
        .expect("qr svg recognized")
        .expect("render_fence_svg");
    assert!(qr_svg.svg.contains("<svg"));
    let qr_blocks = render_fence_blocks("https://sorane.dev", "qr")
        .expect("qr blocks recognized")
        .expect("render_fence_blocks");
    assert!(!qr_blocks.blocks.is_empty());

    let prev = preview("{\"ok\":true}", PreviewFormat::Json).expect("preview");
    assert!(!prev.html.is_empty());

    let specs = extract_specs(md, &opts).expect("extract_specs");
    assert!(specs.specs.is_empty());
    let graph = build_spec_graph(&[("doc.md", md)], &opts).expect("build_spec_graph");
    assert!(graph.nodes.is_empty());
    let diff = diff_specs(md, md, &opts).expect("diff_specs");
    assert_eq!(
        diff.summary.added + diff.summary.removed + diff.summary.modified,
        0
    );

    let cvss = calculate_cvss("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H").expect("cvss");
    assert_eq!(cvss.severity, CvssSeverity::Critical);

    #[cfg(feature = "spec-core")]
    {
        let _dt = verify_decision_tables(md, &opts).expect("verify_decision_tables");
        let trace_yaml = "requirements:\n  - id: REQ-1\n    title: Sample\n";
        let _tr =
            check_traceability(trace_yaml, &BTreeMap::new(), &opts).expect("check_traceability");
        let _law = export_law_xml(
            "title: Test Law\narticles:\n  - number: \"1\"\n    paragraphs:\n      - text: Test.\n",
            LawXmlFormat::EGov,
        )
        .expect("export_law_xml");
    }

    for target in [
        SchemaTarget::ProjectConfig,
        SchemaTarget::RenderOptions,
        SchemaTarget::LintOptions,
        SchemaTarget::SpecSuite,
    ] {
        let schema = json_schema(target);
        assert_eq!(
            schema["$schema"],
            "https://json-schema.org/draft/2020-12/schema"
        );
    }
}

#[test]
fn non_exhaustive_and_fixed_domain_enums_match_contract() {
    // Extensible enums: must allow wildcard matching in downstream crates.
    assert_eq!(
        match HeadingIds::Sites {
            HeadingIds::Sites => "sites",
            _ => "other",
        },
        "sites"
    );
    assert_eq!(
        match FootnoteMode::Endnotes {
            FootnoteMode::Endnotes => "endnotes",
            _ => "other",
        },
        "endnotes"
    );
    assert_eq!(
        match DiagnosticKind::InvalidFence {
            DiagnosticKind::InvalidFence => "invalid",
            _ => "other",
        },
        "invalid"
    );
    assert_eq!(
        match Audience::External {
            Audience::External => "external",
            _ => "other",
        },
        "external"
    );
    assert_eq!(
        match ManualProfile::Student {
            ManualProfile::Student => "student",
            _ => "other",
        },
        "student"
    );
    assert_eq!(
        match EditionContainerMode::Unwrap {
            EditionContainerMode::Unwrap => "unwrap",
            _ => "other",
        },
        "unwrap"
    );
    assert_eq!(
        match FenceCellTone::Info {
            FenceCellTone::Info => "info",
            _ => "other",
        },
        "info"
    );
    assert_eq!(
        match (FenceInline::Text { text: "x".into() }) {
            FenceInline::Text { .. } => "text",
            _ => "other",
        },
        "text"
    );
    assert_eq!(
        match (FenceBlock::Heading {
            level: 1,
            text: String::new(),
        }) {
            FenceBlock::Heading { .. } => "heading",
            _ => "other",
        },
        "heading"
    );
    assert_eq!(
        match (DocumentInline::Text { text: "x".into() }) {
            DocumentInline::Text { .. } => "text",
            _ => "other",
        },
        "text"
    );
    let ir = parse_document("# H\n", &RenderOptions::default()).expect("parse_document");
    assert_eq!(
        match &ir.blocks[0] {
            DocumentBlock::Heading { .. } => "heading",
            _ => "other",
        },
        "heading"
    );
    assert_eq!(
        match SchemaTarget::ProjectConfig {
            SchemaTarget::ProjectConfig => "config",
            _ => "other",
        },
        "config"
    );
    assert_eq!(
        match LintProfile::GovAccessible {
            LintProfile::GovAccessible => "gov",
            _ => "other",
        },
        "gov"
    );
    assert_eq!(
        match (
            LabelKind::Heading,
            LinkKind::Markdown,
            SourceBlockKind::Paragraph
        ) {
            (LabelKind::Heading, LinkKind::Markdown, SourceBlockKind::Paragraph) => "ok",
            _ => "other",
        },
        "ok"
    );
    assert_eq!(
        match CvssVersion::V3_1 {
            CvssVersion::V3_1 => "3.1",
            _ => "other",
        },
        "3.1"
    );
    assert_eq!(
        match (FenceOutputKind::Svg, FenceDocumentMode::Visual) {
            (FenceOutputKind::Svg, FenceDocumentMode::Visual) => "ok",
            _ => "other",
        },
        "ok"
    );
    assert_eq!(
        match (
            PreviewFormat::Json,
            MetadataFormat::Yaml,
            WritingMode::Horizontal
        ) {
            (PreviewFormat::Json, MetadataFormat::Yaml, WritingMode::Horizontal) => "ok",
            _ => "other",
        },
        "ok"
    );
    assert_eq!(
        match (
            SlideLayoutKind::Title,
            SlideVisualBlock::Cards {
                columns: None,
                items: Vec::new(),
            }
        ) {
            (SlideLayoutKind::Title, SlideVisualBlock::Cards { .. }) => "ok",
            _ => "other",
        },
        "ok"
    );
    assert_eq!(
        match (TypesetProfile::JpGeneral, TypesetFont::Mincho) {
            (TypesetProfile::JpGeneral, TypesetFont::Mincho) => "ok",
            _ => "other",
        },
        "ok"
    );
    assert_eq!(
        match SheetImage::Path("x".into()) {
            SheetImage::Path(_) => "path",
            _ => "other",
        },
        "path"
    );
    let token_src = ThemeTokenSource::Css("");
    assert_eq!(
        match token_src {
            ThemeTokenSource::Css(_) => "css",
            _ => "other",
        },
        "css"
    );
    #[cfg(feature = "spec-core")]
    assert_eq!(
        match (LawXmlFormat::EGov, ReferenceStatus::Found) {
            (LawXmlFormat::EGov, ReferenceStatus::Found) => "ok",
            _ => "other",
        },
        "ok"
    );

    // Fixed-domain enums: remain exhaustively matchable without a wildcard arm.
    assert!(match FenceTableAlign::Left {
        FenceTableAlign::Left | FenceTableAlign::Center | FenceTableAlign::Right => true,
    });
    assert!(match LintSeverity::Info {
        LintSeverity::Info | LintSeverity::Warning | LintSeverity::Error => true,
    });
    assert!(match RuleLevel::Off {
        RuleLevel::Off | RuleLevel::Info | RuleLevel::Warning | RuleLevel::Error => true,
    });
    assert!(match CvssSeverity::None {
        CvssSeverity::None
        | CvssSeverity::Low
        | CvssSeverity::Medium
        | CvssSeverity::High
        | CvssSeverity::Critical => true,
    });
    assert!(match DiffSeverity::NonBreaking {
        DiffSeverity::NonBreaking | DiffSeverity::Behavioral | DiffSeverity::Breaking => true,
    });
    assert!(match ChangeKind::Added {
        ChangeKind::Added | ChangeKind::Removed | ChangeKind::Modified => true,
    });
    assert!(match CriticMarkup::Accept {
        CriticMarkup::Accept
        | CriticMarkup::Reject
        | CriticMarkup::Review
        | CriticMarkup::Preserve => true,
    });
    assert!(match CriticChangeKind::Insertion {
        CriticChangeKind::Insertion
        | CriticChangeKind::Deletion
        | CriticChangeKind::Substitution
        | CriticChangeKind::Highlight
        | CriticChangeKind::Comment => true,
    });
}
