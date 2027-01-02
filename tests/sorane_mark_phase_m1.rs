// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use sorane_mark::{
    CriticMarkup, DocumentBlock, DocumentInline, FenceBlock, FenceBlockDocument, FenceCapabilities,
    FenceCellTone, FenceContext, FenceDocumentMode, FenceError, FenceInline, FenceOutputKind,
    FenceRenderer, FenceTableAlign, FenceTableCell, GlossaryTerm, NoteLink, RenderExtensions,
    RenderOptions, analyze, fence_capabilities, parse_document, parse_document_with_extensions,
    render,
};

#[test]
fn fence_capabilities_report_source_code_mode_for_excluded_languages() {
    for info in [
        "prompt",
        "vtt preview",
        "webvtt preview",
        "srt preview",
        "typst preview",
        "arazzo preview layout=source",
    ] {
        let caps = fence_capabilities(info).unwrap_or_else(|| panic!("missing caps for {info}"));
        assert_eq!(
            caps.preferred_document_mode,
            FenceDocumentMode::SourceCode,
            "expected SourceCode mode for {info}"
        );
        assert!(!caps.is_extension);
    }

    let csv_caps = fence_capabilities("csv preview").expect("csv preview caps");
    assert_eq!(
        csv_caps.preferred_document_mode,
        FenceDocumentMode::StructuredBlocks
    );

    if cfg!(feature = "diagrams") {
        let mermaid = fence_capabilities("mermaid").expect("mermaid caps");
        assert_eq!(mermaid.preferred_document_mode, FenceDocumentMode::Visual);
        assert!(mermaid.produces_svg);
    }

    let arazzo = fence_capabilities("arazzo preview layout=diagram").expect("arazzo diagram");
    assert!(arazzo.supports_layout_attr);
    assert!(arazzo.supports_table_attr);
}

#[test]
fn custom_extension_capabilities_and_render_blocks_round_trip() {
    struct CustomSpecRenderer;

    impl FenceRenderer for CustomSpecRenderer {
        fn capabilities(&self, info: &str) -> Option<FenceCapabilities> {
            let lang = info.split_whitespace().next()?;
            if lang == "custom-ir" {
                let mut caps =
                    FenceCapabilities::extension("custom-ir", FenceOutputKind::StructuredBlocks);
                caps.supports_layout_attr = true;
                Some(caps)
            } else if lang == "rich-html" {
                Some(FenceCapabilities::extension(
                    "rich-html",
                    FenceOutputKind::StructuredBlocks,
                ))
            } else {
                None
            }
        }

        fn render_blocks(
            &mut self,
            ctx: &FenceContext<'_>,
        ) -> Option<Result<FenceBlockDocument, FenceError>> {
            if ctx.language != "custom-ir" {
                return None;
            }
            let mut status = FenceTableCell::plain("PASS", false);
            status.role = Some("status".to_owned());
            status.tone = FenceCellTone::Success;
            status.align = Some(FenceTableAlign::Center);
            status.width_hint = Some("20%".to_owned());
            Some(Ok(FenceBlockDocument {
                canonical: "custom-ir".to_owned(),
                output_kind: FenceOutputKind::StructuredBlocks,
                blocks: vec![FenceBlock::Table {
                    caption: Some("Direct IR".to_owned()),
                    headers: vec![
                        FenceTableCell::plain("Item", true),
                        FenceTableCell::plain("Status", true),
                    ],
                    rows: vec![vec![FenceTableCell::plain("Check A", false), status]],
                }],
            }))
        }

        fn render_fence(&mut self, ctx: &FenceContext<'_>) -> Option<Result<String, FenceError>> {
            if ctx.language != "rich-html" {
                return None;
            }
            Some(Ok(concat!(
                "<table><thead><tr>",
                "<th align=\"left\" width=\"30%\">項目</th>",
                "<th style=\"text-align: right\">内容</th>",
                "</tr></thead><tbody><tr>",
                "<td class=\"badge severity-high\" data-severity=\"high\">高リスク</td>",
                "<td><ruby>漢<rt>かん</rt></ruby> <u>下線</u> x<sup>2</sup> H<sub>2</sub>O ",
                "<span id=\"anc-1\">標</span> <span data-tex=\"E=mc^2\">E=mc^2</span></td>",
                "</tr></tbody></table>"
            )
            .to_owned()))
        }
    }

    let mut ext = RenderExtensions::new().before_builtin(CustomSpecRenderer);

    let custom_caps = ext.fence_capabilities("custom-ir").expect("custom-ir caps");
    assert!(custom_caps.is_extension);
    assert!(custom_caps.supports_layout_attr);
    assert_eq!(
        custom_caps.preferred_document_mode,
        FenceDocumentMode::StructuredBlocks
    );

    let direct = ext
        .render_fence_blocks("payload", "custom-ir", None)
        .expect("custom-ir handled")
        .expect("custom-ir ok");
    match &direct.blocks[0] {
        FenceBlock::Table { rows, .. } => {
            assert_eq!(rows[0][1].role.as_deref(), Some("status"));
            assert_eq!(rows[0][1].tone, FenceCellTone::Success);
            assert_eq!(rows[0][1].align, Some(FenceTableAlign::Center));
            assert_eq!(rows[0][1].width_hint.as_deref(), Some("20%"));
        }
        other => panic!("expected Table, got {other:?}"),
    }

    // Fallback from render_blocks() -> render_fence() + enriched HTML block extraction.
    let scraped = ext
        .render_fence_blocks("ignored", "rich-html", None)
        .expect("rich-html handled")
        .expect("rich-html ok");
    match &scraped.blocks[0] {
        FenceBlock::Table { headers, rows, .. } => {
            assert_eq!(headers[0].align, Some(FenceTableAlign::Left));
            assert_eq!(headers[0].width_hint.as_deref(), Some("30%"));
            assert_eq!(headers[1].align, Some(FenceTableAlign::Right));
            assert_eq!(rows[0][0].role.as_deref(), Some("severity"));
            assert_eq!(rows[0][0].tone, FenceCellTone::Danger);

            let inlines = &rows[0][1].inlines;
            assert!(inlines.iter().any(
                |i| matches!(i, FenceInline::Ruby { base, ruby } if base == "漢" && ruby == "かん")
            ));
            assert!(
                inlines
                    .iter()
                    .any(|i| matches!(i, FenceInline::Underline { .. }))
            );
            assert!(
                inlines
                    .iter()
                    .any(|i| matches!(i, FenceInline::Superscript { .. }))
            );
            assert!(
                inlines
                    .iter()
                    .any(|i| matches!(i, FenceInline::Subscript { .. }))
            );
            assert!(
                inlines
                    .iter()
                    .any(|i| matches!(i, FenceInline::Anchor { id, .. } if id == "anc-1"))
            );
            assert!(inlines.iter().any(
                |i| matches!(i, FenceInline::Math { tex, display: false } if tex == "E=mc^2")
            ));
        }
        other => panic!("expected Table, got {other:?}"),
    }

    let md = "# Doc\n\n```custom-ir\nbody\n```\n";
    let ir = parse_document_with_extensions(md, &RenderOptions::default(), &mut ext)
        .expect("parse_document_with_extensions ok");
    assert!(ir.blocks.iter().any(|b| matches!(
        b,
        DocumentBlock::CodeFence {
            language,
            capabilities: Some(caps),
            rendered_blocks: Some(rb),
            ..
        } if language == "custom-ir" && caps.is_extension && !rb.blocks.is_empty()
    )));
}

#[cfg(feature = "diagrams")]
#[test]
fn chart_fence_produces_structured_chart_spec_with_fallback_svg() {
    use sorane_mark::{Theme, parse_chart_spec, render_fence_blocks};

    let yaml = concat!(
        "type: bar\n",
        "title: Quarterly Revenue\n",
        "x_title: Quarter\n",
        "y_title: JPY\n",
        "unit: 億円\n",
        "categories: [Q1, Q2, Q3]\n",
        "series:\n",
        "  - name: FY2026\n",
        "    values: [12, 18.5, 21]\n",
    );
    let theme = Theme::light();
    let spec = parse_chart_spec(yaml, "", Some(&theme)).expect("parse_chart_spec ok");
    assert_eq!(spec.kind, "bar");
    assert_eq!(spec.title.as_deref(), Some("Quarterly Revenue"));
    assert_eq!(spec.unit.as_deref(), Some("億円"));
    assert_eq!(spec.categories, vec!["Q1", "Q2", "Q3"]);
    assert_eq!(spec.series.len(), 1);
    assert_eq!(spec.series[0].name, "FY2026");
    assert_eq!(
        spec.series[0].values,
        vec![Some(12.0), Some(18.5), Some(21.0)]
    );
    assert!(!spec.palette.is_empty());

    let doc = render_fence_blocks(yaml, "chart")
        .expect("chart recognized")
        .expect("chart renders");
    assert_eq!(doc.canonical, "chart");
    assert!(matches!(
        doc.blocks.as_slice(),
        [FenceBlock::Chart(c)] if c.title.as_deref() == Some("Quarterly Revenue")
            && c.fallback_svg.as_deref().is_some_and(|s| s.contains("<svg"))
    ));

    let csv = "Series,Q1,Q2\nRevenue,10,15\n";
    let csv_spec = parse_chart_spec(csv, "type=line title=\"CSV Line\"", None).expect("csv chart");
    assert_eq!(csv_spec.kind, "line");
    assert_eq!(csv_spec.title.as_deref(), Some("CSV Line"));
    assert_eq!(csv_spec.categories, vec!["Q1", "Q2"]);
    assert_eq!(csv_spec.series[0].name, "Revenue");
    assert_eq!(csv_spec.series[0].values, vec![Some(10.0), Some(15.0)]);
}

#[test]
fn parse_document_preserves_full_ir_and_matches_render_and_analyze() {
    let source = concat!(
        "---\n",
        "title: 設計書\n",
        "custom_meta: keep-me\n",
        "lang: ja\n",
        "vars:\n",
        "  product: soraneDocs\n",
        "---\n",
        "# 概要 {#intro_lbl}\n\n",
        "## 詳細 {#sec:detail}\n\n",
        "対象製品は {{product}} です。{漢字|かんじ}と{漢|かん}、++下線++、==強調==、x^2^、H~2~O、$E=mc^2$。\n\n",
        "参照: @sec:detail @tbl:spec [[term:ooxml]] [ガイド](/guide) [@smith2024] [^n1]\n\n",
        "編集: {++追加++} {--削除--} {~~旧~>新~~} {>>確認メモ<<}\n\n",
        ":::warning+[注意事項]\n",
        "重要な本文です。\n",
        ":::\n\n",
        ":::note\n",
        "補足情報です。\n",
        ":::\n\n",
        "| 見出しA | 見出しB |\n",
        "| :--- | ---: |\n",
        "| <!-- colspan:2 -->結合セル | |\n",
        "| <!-- vmerge:start -->縦結合 | 右1 |\n",
        "| <!-- vmerge:continue --> | <!-- nested-table: \\| N1 \\| N2 \\|<br>\\| --- \\| --- \\|<br>\\| v1 \\| v2 \\| --> |\n\n",
        "表の説明 {#tbl:spec}\n\n",
        "$$\n",
        "a^2 + b^2 = c^2\n",
        "$$\n\n",
        "```bib\n",
        "@article{smith2024,\n",
        "  author = {Smith, Alice},\n",
        "  title = {Structured IR},\n",
        "  year = {2024}\n",
        "}\n",
        "```\n\n",
        "[^n1]: 脚注の本文です。\n",
    );

    let mut glossary = BTreeMap::new();
    glossary.insert(
        "ooxml".to_owned(),
        GlossaryTerm {
            title: "Office Open XML".to_owned(),
            href: "/glossary/ooxml".to_owned(),
            description: Some("文書形式標準".to_owned()),
        },
    );
    let mut note_links = BTreeMap::new();
    note_links.insert(
        "Guide".to_owned(),
        NoteLink {
            href: "/guide".to_owned(),
            headings: BTreeMap::new(),
        },
    );

    let opts = RenderOptions {
        critic_markup: CriticMarkup::Review,
        glossary,
        note_links,
        ..Default::default()
    };

    let ir = parse_document(source, &opts).expect("parse_document ok");
    let rendered = render(source, &opts).expect("render ok");
    let analyzed = analyze(source, &opts).expect("analyze ok");

    assert!(!ir.review_source_fallback);
    // Front matter & unknown key preservation + expanded vars
    let meta = ir.metadata.as_ref().expect("metadata present");
    assert_eq!(
        meta.values.get("custom_meta").and_then(|v| v.as_str()),
        Some("keep-me")
    );
    assert_eq!(
        ir.expanded_vars.get("product").and_then(|v| v.as_str()),
        Some("soraneDocs")
    );

    // Headings match render() and analyze() identically
    let ir_ids: Vec<&str> = ir.headings.iter().map(|h| h.id.as_str()).collect();
    let r_ids: Vec<&str> = rendered.headings.iter().map(|h| h.id.as_str()).collect();
    let a_ids: Vec<&str> = analyzed.headings.iter().map(|h| h.id.as_str()).collect();
    assert_eq!(ir_ids, r_ids);
    assert_eq!(&ir_ids[..a_ids.len()], a_ids.as_slice());

    // Valid ByteRange offsets pointing into original source (synthetic auto-references heading is zero-length)
    for h in &ir.headings {
        assert!(h.span.start <= h.span.end && h.span.end <= source.len());
        if h.span.start < h.span.end {
            let slice = &source[h.span.start..h.span.end];
            assert!(slice.contains('#'), "unexpected heading slice: {slice:?}");
        }
    }

    // Inline rich elements
    let all_inlines: Vec<&DocumentInline> = ir
        .blocks
        .iter()
        .filter_map(|b| match b {
            DocumentBlock::Paragraph { inlines, .. } => Some(inlines.as_slice()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::Text { text } if text.contains("soraneDocs")))
    );
    assert!(all_inlines.iter().any(
        |i| matches!(i, DocumentInline::Ruby { base, ruby } if base == "漢字" && ruby == "かんじ")
    ));
    assert!(all_inlines.iter().any(
        |i| matches!(i, DocumentInline::Ruby { base, ruby } if base == "漢" && ruby == "かん")
    ));
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::Underline { .. }))
    );
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::Highlight { .. }))
    );
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::Superscript { .. }))
    );
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::Subscript { .. }))
    );
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::Math { tex, display: false } if tex == "E=mc^2"))
    );
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::CrossRef { target_id, resolved: true, .. } if target_id == "sec:detail"))
    );
    assert!(all_inlines.iter().any(
        |i| matches!(i, DocumentInline::TermRef { id, definition: Some(_), .. } if id == "ooxml")
    ));
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::Link { href, .. } if href == "/guide"))
    );
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::Citation { keys, .. } if keys == &vec!["smith2024".to_owned()]))
    );
    assert!(all_inlines.iter().any(
        |i| matches!(i, DocumentInline::FootnoteRef { label, number: Some(1), .. } if label == "n1")
    ));
    // CriticMarkup review annotations preserve inserted, deleted, substituted, and comment text
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::CriticIns { children } if matches!(children.as_slice(), [DocumentInline::Text { text }] if text == "追加")))
    );
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::CriticDel { children } if matches!(children.as_slice(), [DocumentInline::Text { text }] if text == "削除")))
    );
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::CriticDel { children } if matches!(children.as_slice(), [DocumentInline::Text { text }] if text == "旧")))
    );
    assert!(
        all_inlines
            .iter()
            .any(|i| matches!(i, DocumentInline::CriticIns { children } if matches!(children.as_slice(), [DocumentInline::Text { text }] if text == "新")))
    );
    assert!(
        all_inlines.iter().any(
            |i| matches!(i, DocumentInline::CriticComment { text } if text.contains("確認メモ"))
        )
    );

    // Callouts (both > [!warning]+ and :::info normalized to callout)
    let callouts: Vec<&DocumentBlock> = ir
        .blocks
        .iter()
        .filter(|b| matches!(b, DocumentBlock::Callout { .. }))
        .collect();
    assert!(
        callouts.len() >= 2,
        "expected >=2 callouts, got {callouts:?}"
    );

    // Merged-cell table with nested table
    let table = ir
        .blocks
        .iter()
        .find(|b| matches!(b, DocumentBlock::Table { .. }))
        .expect("table block present");
    if let DocumentBlock::Table {
        alignments, rows, ..
    } = table
    {
        assert_eq!(
            alignments,
            &vec![Some(FenceTableAlign::Left), Some(FenceTableAlign::Right)]
        );
        assert_eq!(rows[0].cells[0].colspan, 2);
        assert_eq!(rows[1].cells[0].rowspan, 2);
        assert!(rows[2].cells[0].nested_table.is_some());
    }

    // Display math block
    assert!(ir.blocks.iter().any(|b| matches!(
        b,
        DocumentBlock::MathBlock { tex, .. } if tex.contains("a^2 + b^2 = c^2")
    )));

    // Footnote definitions, crossrefs, critic_changes
    assert_eq!(ir.footnotes.len(), 1);
    assert_eq!(ir.footnotes[0].number, Some(1));
    assert!(ir.crossrefs.contains_key("sec:detail"));
    assert!(ir.crossrefs.contains_key("tbl:spec"));
    assert!(!ir.critic_changes.is_empty());
}

#[test]
fn parse_document_v11_spec_authoring_parity() {
    let md = r#"---
title: Spec IR v1.1
---

:::normative [Wire Format]
See @algo:verify and @ex:hello for [Canonical XML]{.index sub="c14n" sort="canonical-xml"}[inline sidenote]{.sidenote}.
:::

:::informative
Non-normative context.
:::

:::algorithm{id=algo:verify title="Verify" inputs="msg, sig" outputs="bool" invariants="constant-time"}
1. Check length.
:::

:::example{id=ex:hello title="Hello"}
Example body.
:::

:::issue{id=ISSUE-2 status=open owner=bob title="Clarify"}
Open question.
:::

:::sidenote [Side]
Block sidenote body.
:::

:::list-of-requirements [Req Index]
:::index
"#;

    let ir = parse_document(md, &RenderOptions::default()).expect("parse_document v1.1");

    // Structured containers with full metadata attributes
    let find_container = |kind: &str| {
        ir.blocks.iter().find_map(|b| match b {
            DocumentBlock::Container {
                kind: k,
                attrs,
                blocks,
                ..
            } if k == kind => Some((attrs, blocks)),
            _ => None,
        })
    };

    let (norm_attrs, norm_blocks) = find_container("normative").expect("normative container");
    assert_eq!(
        norm_attrs.get("normativity").map(String::as_str),
        Some("normative")
    );
    assert_eq!(
        norm_attrs.get("title").map(String::as_str),
        Some("Wire Format")
    );

    // Inline IndexTerm, Sidenote, and v1.1.0 CrossRefs inside normative paragraph
    let norm_inlines: Vec<&DocumentInline> = norm_blocks
        .iter()
        .filter_map(|b| match b {
            DocumentBlock::Paragraph { inlines, .. } => Some(inlines.as_slice()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(norm_inlines.iter().any(|i| matches!(
        i,
        DocumentInline::IndexTerm {
            text,
            term,
            sub: Some(sub),
            sort: Some(sort),
        } if text == "Canonical XML" && term == "Canonical XML" && sub == "c14n" && sort == "canonical-xml"
    )));
    assert!(norm_inlines.iter().any(|i| matches!(
        i,
        DocumentInline::Sidenote { text } if text == "inline sidenote"
    )));
    assert!(norm_inlines.iter().any(|i| matches!(
        i,
        DocumentInline::CrossRef { target_id, resolved: true, .. } if target_id == "algo:verify"
    )));
    assert!(norm_inlines.iter().any(|i| matches!(
        i,
        DocumentInline::CrossRef { target_id, resolved: true, .. } if target_id == "ex:hello"
    )));

    assert!(find_container("informative").is_some());

    let (algo_attrs, _) = find_container("algorithm").expect("algorithm container");
    assert_eq!(
        algo_attrs.get("id").map(String::as_str),
        Some("algo:verify")
    );
    assert_eq!(
        algo_attrs.get("inputs").map(String::as_str),
        Some("msg, sig")
    );
    assert_eq!(algo_attrs.get("outputs").map(String::as_str), Some("bool"));
    assert_eq!(
        algo_attrs.get("invariants").map(String::as_str),
        Some("constant-time")
    );

    let (ex_attrs, _) = find_container("example").expect("example container");
    assert_eq!(ex_attrs.get("id").map(String::as_str), Some("ex:hello"));

    let (issue_attrs, _) = find_container("issue").expect("issue container");
    assert_eq!(issue_attrs.get("status").map(String::as_str), Some("open"));
    assert_eq!(issue_attrs.get("owner").map(String::as_str), Some("bob"));

    let (sn_attrs, _) = find_container("sidenote").expect("sidenote container");
    assert_eq!(sn_attrs.get("title").map(String::as_str), Some("Side"));

    // AutoList blocks
    assert!(ir.blocks.iter().any(|b| matches!(
        b,
        DocumentBlock::AutoList { kind, title: Some(t), .. }
            if kind == "requirements" && t == "Req Index"
    )));
    assert!(ir.blocks.iter().any(|b| matches!(
        b,
        DocumentBlock::AutoList { kind, title: None, .. } if kind == "index"
    )));

    // Crossref table includes algorithm and example
    assert!(ir.crossrefs.contains_key("algo:verify"));
    assert!(ir.crossrefs.contains_key("ex:hello"));
}
