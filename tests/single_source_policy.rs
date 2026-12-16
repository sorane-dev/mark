use std::{
    collections::BTreeMap,
    fs,
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::json;
use sorane_mark::{
    ChunkOptions, HeadingIds, LintOptions, RenderOptions, chunk, format_policies_plain_text, lint,
    parse_policy_fence, render, resolve_markdown,
};

fn render_bin() -> &'static str {
    env!("CARGO_BIN_EXE_sorane-render")
}

#[test]
fn targets_select_only_exclude_slide_only_handout_and_speaker_notes() {
    let source = concat!(
        "---\n",
        "title: 重点計画テスト\n",
        "vars:\n",
        "  portal_users: \"8,500万人\"\n",
        "---\n\n",
        "共通本文（利用登録: {{vars.portal_users}}、ファクト: {{vars.shared_metric}}）。\n\n",
        ":::only[doc, full]\n",
        "本編だけの詳細説明。\n",
        ":::\n\n",
        ":::slide-only\n",
        "概要紙スライド用の簡潔な箇条書き。\n",
        ":::\n\n",
        ":::exclude[rag]\n",
        "RAGコーパスから除外する装飾ガイド。\n",
        ":::\n\n",
        ":::handout\n",
        "配布資料向けの補足。\n",
        ":::\n\n",
        ":::notes\n",
        "登壇者向けスピーカーノート。\n",
        ":::\n",
    );

    let mut host_vars = BTreeMap::new();
    host_vars.insert("shared_metric".into(), json!("▲25%"));
    host_vars.insert("portal_users".into(), json!("旧値"));

    // 1. Doc target: keeps doc + handout + common, omits slide-only + notes, keeps exclude[rag]
    let doc_opts = RenderOptions {
        targets: vec!["doc".into()],
        vars: host_vars.clone(),
        ..RenderOptions::default()
    };
    let doc_md = resolve_markdown(source, &doc_opts, &Default::default()).unwrap();
    assert!(doc_md.contains("8,500万人"));
    assert!(doc_md.contains("▲25%"));
    assert!(!doc_md.contains("旧値"));
    assert!(doc_md.contains("本編だけの詳細説明。"));
    assert!(doc_md.contains("配布資料向けの補足。"));
    assert!(doc_md.contains("RAGコーパスから除外する装飾ガイド。"));
    assert!(!doc_md.contains("概要紙スライド用の簡潔な箇条書き。"));
    assert!(!doc_md.contains("登壇者向けスピーカーノート。"));

    // 2. Slides target with preserve_speaker_notes: keeps slide-only & :::notes, omits doc & handout
    let slide_opts = RenderOptions {
        targets: vec!["slides".into()],
        preserve_speaker_notes: true,
        vars: host_vars.clone(),
        ..RenderOptions::default()
    };
    let slide_md = resolve_markdown(source, &slide_opts, &Default::default()).unwrap();
    assert!(slide_md.contains("概要紙スライド用の簡潔な箇条書き。"));
    assert!(slide_md.contains(":::notes\n登壇者向けスピーカーノート。\n:::"));
    assert!(!slide_md.contains("本編だけの詳細説明。"));
    assert!(!slide_md.contains("配布資料向けの補足。"));

    // 3. RAG target: omits exclude[rag], only[doc], slide-only, notes
    let rag_opts = RenderOptions {
        targets: vec!["rag".into()],
        vars: host_vars,
        ..RenderOptions::default()
    };
    let rag_md = resolve_markdown(source, &rag_opts, &Default::default()).unwrap();
    assert!(rag_md.contains("共通本文"));
    assert!(!rag_md.contains("RAGコーパスから除外する装飾ガイド。"));
    assert!(!rag_md.contains("本編だけの詳細説明。"));
}

#[test]
fn pure_includes_expand_strip_frontmatter_and_guard_cycles() {
    let root = concat!(
        "---\n",
        "title: 統合文書\n",
        "target: doc\n",
        "---\n\n",
        "# 第1章\n\n",
        "::: include chapters/01.md\n\n",
        "未解決: ::: include chapters/missing.md\n",
    );
    let mut includes = BTreeMap::new();
    includes.insert(
        "chapters/01.md".into(),
        "---\ntitle: 子章\n---\n\n子章の本文。{{include:chapters/sub.md}}\n\n:::only[slides]\n非表示\n:::\n"
            .into(),
    );
    includes.insert("chapters/sub.md".into(), "孫フラグメント。".into());

    let opts = RenderOptions {
        includes,
        ..RenderOptions::default()
    };
    let resolved = resolve_markdown(root, &opts, &Default::default()).unwrap();
    assert!(resolved.contains("子章の本文。孫フラグメント。"));
    assert!(!resolved.contains("title: 子章"));
    assert!(!resolved.contains("非表示"));

    // Unresolved include triggers lint warning when literal include remains
    let report = lint(
        "---\ntitle: Test\n---\n\n::: include missing.md\n",
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert!(
        report.issues.iter().any(|i| i.rule == "unresolved-include"),
        "{:?}",
        report.issues
    );

    // Cyclic includes return MetadataError
    let mut cyc = BTreeMap::new();
    cyc.insert("a.md".into(), "::: include b.md\n".into());
    cyc.insert("b.md".into(), "::: include a.md\n".into());
    let err = resolve_markdown(
        "::: include a.md\n",
        &RenderOptions {
            includes: cyc,
            ..RenderOptions::default()
        },
        &Default::default(),
    )
    .unwrap_err();
    assert!(err.message.contains("cyclic include"), "{err}");
}

#[test]
fn policy_catalog_renders_resolves_crossrefs_and_lints_duplicates_and_missing() {
    let source = concat!(
        "---\n",
        "title: 重点計画\n",
        "lang: ja\n",
        "---\n\n",
        "# 第1 施策\n\n",
        "詳細は @policy:1-27 を参照。\n\n",
        "```policy-refs\n",
        "- 1-27\n",
        "```\n\n",
        "```policy-list\n",
        "- id: 1-27\n",
        "  title: マイナンバーカードと在留カードとの一体化\n",
        "  pillar: 国のAX/DX基盤\n",
        "  overview:\n",
        "    - 窓口負担の軽減と利便性向上を図る。\n",
        "  goals:\n",
        "    - 令和8年度中に順次運用を開始する。\n",
        "  lead_ministry: デジタル庁\n",
        "  related_ministries: [法務省, 出入国在留管理庁]\n",
        "  deadline: 令和8年度\n",
        "- id: 1-31\n",
        "  title: Visit Japan Web の安定運用\n",
        "  overview: 入国手続のオンライン化を維持する。\n",
        "  lead_ministry: デジタル庁\n",
        "  related_ministries: —\n",
        "```\n",
    );

    let doc = render(
        source,
        &RenderOptions {
            heading_ids: HeadingIds::Docs,
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("id=\"policy-1-27\""));
    assert!(doc.html.contains("href=\"#policy-1-27\""));
    assert!(
        doc.html
            .contains("1-27 マイナンバーカードと在留カードとの一体化")
    );
    assert!(
        doc.html
            .contains("1-27\u{3000}マイナンバーカードと在留カードとの一体化")
    );
    assert!(doc.html.contains("data-columns=\"2\""));

    let items =
        parse_policy_fence("id: 1-1\ntitle: GSS移行\noverview: 統合\nlead_ministry: デジタル庁\n")
            .unwrap();
    let plain = format_policies_plain_text(&items);
    assert!(plain.contains("施策 1-1: GSS移行"));
    assert!(plain.contains("【主担当府省庁】デジタル庁"));

    let clean_lint = lint(source, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(!clean_lint.has_errors(), "{:?}", clean_lint.issues);

    // Duplicate ID and unresolved policy reference should fail lint
    let bad = concat!(
        "参照 @policy:9-99。\n\n",
        "```policy-refs\n",
        "- 9-98\n",
        "```\n\n",
        "```policy-list\n",
        "- id: 1-1\n",
        "  title: A\n",
        "- id: 1-1\n",
        "  title: B\n",
        "```\n",
    );
    let bad_lint = lint(bad, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(
        bad_lint
            .issues
            .iter()
            .any(|i| i.rule == "duplicate-policy-id")
    );
    assert_eq!(
        bad_lint
            .issues
            .iter()
            .filter(|i| i.rule == "unresolved-policy-ref")
            .count(),
        2
    );
}

#[test]
fn rag_chunking_attaches_footnotes_splits_sentences_repeats_headers_and_emits_metadata() {
    let source = concat!(
        "---\n",
        "title: 令和8年重点計画\n",
        "doc_part: 本編\n",
        "fiscal_year: R8\n",
        "---\n\n",
        "# 第1 自治体のAX基盤\n\n",
        "自治体においてAX[^1]と特定移行支援システム[^2]の整備を進める。第1文が終わりました。第2文も十分な長さを持っており日本語の句点で分割されるべきです。第3文も続きます。\n\n",
        "参照は @policy:2-1 である。\n\n",
        "| 項目 | 指標 | 目標 |\n",
        "| --- | --- | --- |\n",
        "| 移行率A | 70% | 令和8年度末までに対応を完了させる予定である |\n",
        "| 移行率B | 85% | 令和9年度末までに対応を完了させる予定である |\n",
        "| 移行率C | 99% | 令和10年度末までに対応を完了させる予定である |\n\n",
        "```policy\n",
        "id: 2-1\n",
        "title: 地方公共団体情報システムの統一・標準化\n",
        "pillar: 自治体のAX/DX基盤\n",
        "lead_ministry: デジタル庁\n",
        "related_ministries: [総務省]\n",
        "deadline: 令和8年度末\n",
        "tags: [ガバクラ, 標準化]\n",
        "overview:\n",
        "  - 標準準拠システムへの円滑な移行を支援する。\n",
        "```\n\n",
        "```roadmap\n",
        "periods: [R8, R9, R10]\n",
        "lanes:\n",
        "  - label: 移行\n",
        "    items:\n",
        "      - { label: 特定移行対応, start: 1, span: 2 }\n",
        "```\n\n",
        "[^1]: あらゆる組織でAIを前提として業務を見直すこと。\n",
        "[^2]: 期限内に移行困難な基幹業務システム。\n",
    );

    let out = chunk(
        source,
        &RenderOptions {
            heading_ids: HeadingIds::Docs,
            ..RenderOptions::default()
        },
        &ChunkOptions {
            max_chars: Some(95),
            max_heading_level: 3,
            include_code_in_text: true,
            overlap_chars: 20,
            attach_referenced_footnotes: true,
            repeat_table_headers: true,
            expand_structured_fences: true,
            doc_id: Some("honbun.md".into()),
        },
    )
    .unwrap();

    assert!(out.chunks.len() >= 4, "{:#?}", out.chunks);
    let first = out
        .chunks
        .iter()
        .find(|c| c.text.contains("自治体において"))
        .expect("intro chunk");
    assert_eq!(first.doc_id.as_deref(), Some("honbun.md"));
    assert_eq!(first.footnotes.len(), 2, "{first:#?}");
    assert!(first.text.contains("[脚注]"));
    assert!(first.text.contains("AIを前提として業務を見直すこと"));
    assert!(first.text.contains("期限内に移行困難な基幹業務システム"));
    assert_eq!(first.metadata.get("doc_part"), Some(&json!("本編")));

    // Check Japanese sentence boundary split (no mid-sentence split inside first chunk's primary body)
    let primary_before_notes = first.text.split("\n\n[脚注]").next().unwrap();
    assert!(
        primary_before_notes.ends_with('。'),
        "expected sentence boundary end: {primary_before_notes:?}"
    );

    // Check repeated table header in split table chunks
    let table_chunks: Vec<_> = out
        .chunks
        .iter()
        .filter(|c| c.markdown.contains("移行率"))
        .collect();
    assert!(table_chunks.len() >= 2, "{table_chunks:#?}");
    for tc in &table_chunks {
        assert!(tc.text.contains("項目 指標 目標"), "{tc:#?}");
    }

    // Check expanded policy & roadmap fences + structured metadata
    let policy_chunk = out
        .chunks
        .iter()
        .find(|c| c.metadata.contains_key("policy_ids"))
        .expect("policy chunk");
    assert_eq!(policy_chunk.metadata["policy_ids"], json!(["2-1"]));
    assert_eq!(
        policy_chunk.metadata["lead_ministries"],
        json!(["デジタル庁"])
    );
    assert_eq!(policy_chunk.metadata["deadlines"], json!(["令和8年度末"]));
    assert!(
        policy_chunk
            .text
            .contains("施策 2-1: 地方公共団体情報システムの統一・標準化")
    );

    let roadmap_chunk = out
        .chunks
        .iter()
        .find(|c| c.text.contains("[工程表]"))
        .expect("roadmap chunk");
    assert!(roadmap_chunk.text.contains("特定移行対応（R8〜R9）"));
}

#[test]
fn cli_supports_target_vars_include_dir_and_chunks_jsonl() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("sorane_mark_cli_{unique}"));
    let inc_dir = dir.join("chapters");
    fs::create_dir_all(&inc_dir).unwrap();

    fs::write(dir.join("facts.yaml"), "users: \"8,500万人\"\n").unwrap();
    fs::write(
        inc_dir.join("sec1.md"),
        "本文利用登録: {{vars.users}}[^fn1]。\n\n[^fn1]: マイナポータル登録者数。\n",
    )
    .unwrap();
    let main_md = dir.join("main.md");
    fs::write(
        &main_md,
        "---\ntitle: CLI検証\n---\n\n# 章1\n\n:::only[doc]\n::: include chapters/sec1.md\n:::\n\n:::only[slides]\nスライド用\n:::\n",
    )
    .unwrap();

    let output = Command::new(render_bin())
        .arg("--chunks-jsonl")
        .arg("--target")
        .arg("doc")
        .arg("--vars")
        .arg(dir.join("facts.yaml"))
        .arg("--include-dir")
        .arg(&dir)
        .arg("--attach-footnotes")
        .arg("--expand-fences")
        .arg("--chunk-overlap")
        .arg("10")
        .arg(&main_md)
        .output()
        .unwrap();

    let _ = fs::remove_dir_all(&dir);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<_> = stdout.lines().collect();
    assert!(!lines.is_empty());
    let parsed: serde_json::Value = serde_json::from_str(lines[0]).unwrap();
    let text = parsed["text"].as_str().unwrap();
    assert!(text.contains("8,500万人"), "{text}");
    assert!(text.contains("マイナポータル登録者数"), "{text}");
    assert!(!stdout.contains("スライド用"), "{stdout}");
}

#[test]
fn toc_depth_and_section_directive_work_with_editions() {
    let source = concat!(
        "::: toc depth=2\n\n",
        "# 章1\n\n",
        "## 節1\n\n",
        "### 項1\n\n",
        ":::only[doc]\n",
        "::: section break=next-page orientation=landscape columns=2 page_number=1\n",
        "横2段組。\n",
        ":::\n",
    );
    let doc = render(
        source,
        &RenderOptions {
            targets: vec!["doc".into()],
            ..RenderOptions::default()
        },
    )
    .unwrap();
    assert!(doc.html.contains("toc-level-1"));
    assert!(doc.html.contains("toc-level-2"));
    assert!(!doc.html.contains("toc-level-3"));
    let md = resolve_markdown(
        source,
        &RenderOptions {
            targets: vec!["doc".into()],
            ..RenderOptions::default()
        },
        &Default::default(),
    )
    .unwrap();
    assert!(
        md.contains("::: section break=next-page orientation=landscape columns=2 page_number=1")
    );
}

#[test]
fn sheet_fence_renders_html_and_expands_into_rag_chunks() {
    let source = concat!(
        "# 概要シート\n\n",
        "```sheet\n",
        "legend_frame: 重点計画（全体像）\n",
        "banner:\n",
        "  text: デジタル社会の実現に向けて\n",
        "  sub: 官民協働で推進\n",
        "rows:\n",
        "  - arrow_between: true\n",
        "    cols:\n",
        "      - title: 国民向けサービス\n",
        "        badge: Pillar 1\n",
        "        items:\n",
        "          - マイナンバーカード利活用拡大\n",
        "      - title: 行政システム\n",
        "        badge: Pillar 2\n",
        "        items:\n",
        "          - ガバメントクラウド移行\n",
        "notes:\n",
        "  - ※ 令和8年度末までに対応。\n",
        "```\n",
    );
    let doc = render(source, &RenderOptions::default()).unwrap();
    assert!(doc.html.contains("sorane-sheet"), "{}", doc.html);
    assert!(doc.html.contains("重点計画（全体像）"), "{}", doc.html);
    assert!(
        doc.html.contains("デジタル社会の実現に向けて"),
        "{}",
        doc.html
    );

    let out = chunk(
        source,
        &RenderOptions::default(),
        &ChunkOptions {
            expand_structured_fences: true,
            ..ChunkOptions::default()
        },
    )
    .unwrap();
    let joined: String = out.chunks.iter().map(|c| c.text.as_str()).collect();
    assert!(joined.contains("[概要シート]"), "{joined}");
    assert!(joined.contains("ガバメントクラウド移行"), "{joined}");
    assert!(joined.contains("令和8年度末までに対応"), "{joined}");
}
