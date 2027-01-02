// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use sorane_mark::{
    InputDialect, NoteLink, RenderOptions, render, translate_dialect,
    translate_dialect_with_options,
};

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sorane-mark-v2-{label}-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn canonical_v2_rejects_retired_dialects_as_literal_text() {
    let retired = concat!(
        "[TOC]\n\n",
        "[[bibliography]]\n\n",
        "{{bibliography}}\n\n",
        "漢字《かんじ》 ｜親文字《おや》 《《強調》》\n\n",
        "> [!NOTE] 古いアラート\n> 本文。\n\n",
        ":::message\nZenn メッセージ。\n:::\n\n",
        ":::{note} MyST 形式\n本文。\n:::\n\n",
        "```{figure} fig.png\n:alt: 旧図\n```\n\n",
        "```{math}\nx^2\n```\n\n",
        "(old_lbl)=\n## 見出し\n\n",
        "{ref}`参照 <old_lbl>`\n\n",
        "[[Note]] ![[img.png]]\n\n",
        "![alt](chart.png) {#fig:spaced}\n",
    );

    let doc = render(retired, &RenderOptions::default()).unwrap();
    let html = &doc.html;

    for literal in [
        "[TOC]",
        "[[bibliography]]",
        "{{bibliography}}",
        "漢字《かんじ》",
        "｜親文字《おや》",
        "《《強調》》",
        "[!NOTE]",
        ":::message",
        ":::{note}",
        "(old_lbl)=",
        "{ref}<code>参照 &lt;old_lbl&gt;</code>",
        "[[Note]]",
        "![[img.png]]",
        "{#fig:spaced}",
    ] {
        assert!(
            html.contains(literal),
            "expected literal {literal:?}\n{html}"
        );
    }

    for forbidden in [
        r#"class="table-of-contents""#,
        "<ruby>",
        r#"class="sorane-emphasis""#,
        "<aside",
        "<details",
        "<figure",
        r#"id="old_lbl""#,
        r#"id="fig:spaced""#,
    ] {
        assert!(
            !html.contains(forbidden),
            "retired syntax unexpectedly parsed ({forbidden:?})\n{html}"
        );
    }
}

#[test]
fn canonical_v2_supports_all_official_constructs() {
    let mut opts = RenderOptions::default();
    opts.glossary.insert(
        "spec".into(),
        sorane_mark::GlossaryTerm {
            title: "仕様書".into(),
            href: "/glossary#spec".into(),
            description: Some("公式仕様".into()),
        },
    );
    let source = concat!(
        "---\n",
        "x-ibis-blocks:\n",
        "  tip:\n",
        "    title: 運用のヒント\n",
        "    tone: important\n",
        "---\n\n",
        ":::toc depth=2\n\n",
        "# 第1章 {#ch-intro}\n\n",
        "{東京|とう|きょう}と[重要語]{.em}、[[term:spec]]、[[req:REQ-01]]、[@knuth1984]。\n\n",
        "![概念図](diagram.png){#fig:arch}\n\n",
        "図 @fig:arch を参照。\n\n",
        ":::note[補足 **強調**]\n本文。\n:::\n\n",
        ":::tip\nヒント本文。\n:::\n\n",
        ":::important\n重要。\n:::\n\n",
        ":::warning\n警告。\n:::\n\n",
        ":::caution\n危険。\n:::\n\n",
        ":::details-[折りたたみ]\n詳細。\n:::\n\n",
        ":::figure plot.png\n:alt: グラフ\n:label: fig_plot\n\nキャプション。\n:::\n\n",
        ":::math\n:label: eq_main\n\na^2 + b^2 = c^2\n:::\n\n",
        "```csl-json\n",
        r#"[{"id":"knuth1984","type":"book","title":"The TeXbook"}]"#,
        "\n```\n\n",
        ":::bibliography\n",
    );
    let doc = render(source, &opts).unwrap();
    let html = &doc.html;
    for expected in [
        r#"class="table-of-contents""#,
        r#"id="ch-intro""#,
        "<ruby>東京",
        r#"class="sorane-emphasis">重要語</span>"#,
        r#"data-sorane-term="spec""#,
        "REQ-01",
        r#"id="fig:arch""#,
        r##"<a href="#fig:arch""##,
        r#"<p class="callout-title">補足 <strong>強調</strong></p>"#,
        r#"class="callout callout-important" data-callout="tip""#,
        r#"<p class="callout-title">運用のヒント</p>"#,
        r#"class="callout callout-important" data-callout="important""#,
        r#"class="callout callout-warning" data-callout="warning""#,
        r#"class="callout callout-caution" data-callout="caution""#,
        r#"<details class="callout callout-note" data-callout="details">"#,
        r#"<summary>折りたたみ</summary>"#,
        r#"<figure id="fig_plot""#,
        r#"id="eq_main"><math display="block">"#,
    ] {
        assert!(html.contains(expected), "missing {expected:?}\n{html}");
    }
    if cfg!(feature = "references") {
        assert!(html.contains("The TeXbook"), "missing bibliography\n{html}");
    }
}

#[test]
fn dialect_translator_is_idempotent_and_preserves_protected_regions() {
    let input = concat!(
        "---\n",
        "title: 漢字《かんじ》\n",
        "note: '[TOC] [[Keep]]'\n",
        "---\n\n",
        "[TOC depth=3]\n\n",
        "[[bibliography]]\n\n",
        "漢字《かんじ》と｜東京《とうきょう》と《《重要》》。\n\n",
        "コード `漢字《かんじ》 [[Note]] {ref}`a` [TOC]` と数式 $\\text{漢《x》}$ は不変。\n\n",
        "Typed refs [[term:api]] と [[req:REQ-1]] は不変。\n\n",
        "```markdown\n",
        "漢字《かんじ》\n",
        "> [!NOTE] literal\n",
        "[[NotALink]]\n",
        "```\n\n",
        ":::message alert\n危険な操作。\n:::\n\n",
        "> [!TIP]+ 豆知識\n> 内容。\n\n",
        "(sec_a)=\n## 見出し\n\n",
        "参照 {ref}`A <sec_a>` と [[Other#Intro|他]]。\n\n",
        "![[pic.png|300x200]]\n",
    );

    let first = translate_dialect(input, InputDialect::Auto);
    assert!(first.changed);
    assert!(!first.applied.is_empty());

    // Protected regions stay verbatim.
    assert!(first.text.contains("title: 漢字《かんじ》"));
    assert!(first.text.contains("note: '[TOC] [[Keep]]'"));
    assert!(
        first
            .text
            .contains("`漢字《かんじ》 [[Note]] {ref}`a` [TOC]`")
    );
    assert!(first.text.contains("$\\text{漢《x》}$"));
    assert!(first.text.contains("[[term:api]]"));
    assert!(first.text.contains("[[req:REQ-1]]"));
    assert!(
        first
            .text
            .contains("```markdown\n漢字《かんじ》\n> [!NOTE] literal\n[[NotALink]]\n```")
    );

    // Expected canonical conversions.
    assert!(first.text.contains(":::toc depth=3"));
    assert!(first.text.contains(":::bibliography"));
    assert!(first.text.contains("{漢字|かんじ}"));
    assert!(first.text.contains("{東京|とうきょう}"));
    assert!(first.text.contains("[重要]{.em}"));
    assert!(first.text.contains(":::caution\n危険な操作。\n:::"));
    assert!(first.text.contains(":::tip+[豆知識]\n内容。\n:::"));
    assert!(first.text.contains("## 見出し {#sec_a}"));
    assert!(first.text.contains("[A](#sec_a)"));
    assert!(first.text.contains("[他](Other.md#intro)"));
    assert!(first.text.contains("![](pic.png)"));

    // Idempotence: translating already-canonical output is a no-op.
    let second = translate_dialect(&first.text, InputDialect::Auto);
    assert!(!second.changed, "not idempotent:\n{}", second.text);
    assert_eq!(second.text, first.text);
}

#[test]
fn dialect_translator_with_options_and_front_matter_opt_in() {
    let mut opts = RenderOptions {
        dialect: InputDialect::Obsidian,
        ..RenderOptions::default()
    };
    opts.note_links.insert(
        "Docs/Guide".into(),
        NoteLink {
            href: "/guide#stale".into(),
            headings: BTreeMap::from([("Install".into(), "install-step".into())]),
        },
    );
    opts.image_links
        .insert("hero.png".into(), "/assets/hero.png".into());
    opts.image_links
        .insert("evil.png".into(), "javascript:alert(1)".into());

    let translated = translate_dialect_with_options(
        "[[docs/guide.MD#install|Setup]] ![[hero.png|64]] ![[evil.png]]",
        InputDialect::Obsidian,
        Some(&opts),
    );
    assert!(translated.changed);
    assert!(
        translated.text.contains("[Setup](/guide#install-step)"),
        "{}",
        translated.text
    );
    assert!(
        translated.text.contains("![](/assets/hero.png)"),
        "{}",
        translated.text
    );
    // Unsafe image URLs remain untranslated and inert.
    assert!(
        translated.text.contains("![[evil.png]]"),
        "{}",
        translated.text
    );
    assert!(
        !translated.text.contains("javascript:"),
        "{}",
        translated.text
    );

    // Front matter `dialect: auto` opts in without changing caller RenderOptions.
    let fm_doc = render(
        "---\ndialect: auto\n---\n\n漢字《かんじ》\n\n:::info\nメモ\n:::\n",
        &RenderOptions::default(),
    )
    .unwrap();
    assert!(fm_doc.html.contains("<ruby>漢字<rt>かんじ</rt></ruby>"));
    assert!(fm_doc.html.contains(r#"data-callout="note""#));
}

#[test]
fn cli_migrate_and_dialect_flag_work_end_to_end() {
    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let legacy = "[TOC]\n\n漢字《かんじ》\n\n:::danger\n注意\n:::\n";

    // 1) Stdin migrate
    let mut child = Command::new(bin)
        .args(["migrate", "--from", "auto"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(legacy.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let migrated = String::from_utf8(out.stdout).unwrap();
    assert!(migrated.contains(":::toc"));
    assert!(migrated.contains("{漢字|かんじ}"));
    assert!(migrated.contains(":::caution"));

    // 2) File --check (exit 1 before, exit 0 after --in-place)
    let dir = unique_temp_dir("cli-migrate");
    let file = dir.join("doc.md");
    std::fs::write(&file, legacy).unwrap();

    let check_before = Command::new(bin)
        .args(["migrate", "--from", "auto", "--check"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(!check_before.status.success());

    let in_place = Command::new(bin)
        .args(["migrate", "--from", "auto", "--in-place"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        in_place.status.success(),
        "{}",
        String::from_utf8_lossy(&in_place.stderr)
    );

    let check_after = Command::new(bin)
        .args(["migrate", "--from", "auto", "--check"])
        .arg(&file)
        .output()
        .unwrap();
    assert!(
        check_after.status.success(),
        "{}",
        String::from_utf8_lossy(&check_after.stderr)
    );

    // 3) Render with --dialect auto
    let mut render_child = Command::new(bin)
        .args(["--dialect", "auto"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    render_child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(legacy.as_bytes())
        .unwrap();
    let rendered = render_child.wait_with_output().unwrap();
    assert!(
        rendered.status.success(),
        "{}",
        String::from_utf8_lossy(&rendered.stderr)
    );
    let html = String::from_utf8(rendered.stdout).unwrap();
    assert!(html.contains("<ruby>漢字<rt>かんじ</rt></ruby>"));
    assert!(html.contains(r#"class="callout callout-caution""#));

    let _ = std::fs::remove_dir_all(&dir);
}
