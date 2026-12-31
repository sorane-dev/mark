// SPDX-License-Identifier: MIT OR Apache-2.0

use std::io::Write;
use std::process::{Command, Stdio};

use sorane_mark::{RenderOptions, SlideDeckHtmlOptions, parse_slide_deck, render_slide_deck_html};

const SAMPLE_DECK: &str = r#"---
title: 2026年 デジタル重点計画
subtitle: 2026年7月21日閣議決定・概要版
lang: ja-JP
marp: true
theme: dads
paginate: true
footer: "テストフッター"
---

<!-- _layout: cover -->

# 2026年 デジタル重点計画

一人ひとりが、必要なサービスを選べる社会へ

[公表ページ](https://www.example.go.jp/)

---

<!-- _layout: layers -->

# 計画の全体像

### 4本柱

国の行政基盤、自治体の基盤、暮らし、経済成長。

### 横断施策

サイバー対策、人材、利用しやすさ、推進体制。

---

<!-- _layout: visual-top -->
<!-- _chart: column "生産年齢人口の見通し（万人）" -->

# 計画を更新する背景

| 年 | 生産年齢人口（万人） |
| --- | ---: |
| 2025年 | 7400 |
| 2050年 | 5500 |

- 生産年齢人口は約7,400万人から約5,500万人へ減少。

---

<!-- _layout: matrix -->

# 4本柱

### 国の行政基盤

政府クラウドとAI。

### 自治体の基盤

標準化とデータ連携。

### 暮らし

オンライン手続。

### 経済成長

計算基盤投資。

---

<!-- _layout: timeline -->

# 工程

### 現状

約7割移行。

### 短期

窓口一体化。

### 中期

AI支援。

### 2030年代半ば

自律支援社会。

---

<!-- _layout: cards -->

# 暮らしと事業者

### 約8,500万人

マイナポータル登録者。

### 約3分の1

ＧビズID取得率。

### 医療・教育・防災

標準化を推進。

---

<!-- _layout: compare -->

# 基盤と環境

### 基盤

- 政府評価
- 計算投資

### 環境

- 供給力強化
- DFFT推進

---

<!-- _layout: visual-top -->
<!-- _chart: column "不動産データの政策効果見込み（5年間で計408.7億円）" -->

# ベース・レジストリ

| 用途 | 効果見込み（億円） |
| --- | ---: |
| 添付書面の省略 | 46.6 |
| 登記情報の確認 | 302.7 |
| 地図・図面の確認 | 59.4 |

- **法人**　事前表示。
"#;

fn assert_strict_csp(html: &str) {
    let lower = html.to_ascii_lowercase();
    assert!(!lower.contains("<style"), "HTML must not contain <style>");
    assert!(
        !lower.contains(" style="),
        "HTML must not contain inline style="
    );
    assert!(
        !lower.contains(" onclick="),
        "HTML must not contain onclick="
    );
    assert!(!lower.contains(" onload="), "HTML must not contain onload=");
    // Every <script> tag must have a src attribute (no executable inline script).
    for part in lower.split("<script").skip(1) {
        let end = part.find('>').expect("closing > for script tag");
        let attrs = &part[..end];
        assert!(
            attrs.contains("src="),
            "inline <script> without src= found: {attrs}"
        );
    }
}

#[test]
fn parses_marp_layout_and_chart_directives_without_leaking_notes() {
    let deck = parse_slide_deck(SAMPLE_DECK, &RenderOptions::default()).expect("parse deck");
    assert_eq!(deck.slides.len(), 8);
    assert_eq!(
        deck.slides[0]
            .directives
            .extra
            .get("layout")
            .map(String::as_str),
        Some("cover")
    );
    assert_eq!(
        deck.slides[2]
            .directives
            .extra
            .get("layout")
            .map(String::as_str),
        Some("visual-top")
    );
    assert_eq!(
        deck.slides[2]
            .directives
            .extra
            .get("chart")
            .map(String::as_str),
        Some("column \"生産年齢人口の見通し（万人）\"")
    );
    assert!(deck.slides[0].speaker_notes.is_empty());
    assert!(deck.slides[2].speaker_notes.is_empty());
}

#[test]
fn renders_strict_csp_html_deck_with_charts_and_all_layouts() {
    let opts = SlideDeckHtmlOptions {
        brand: Some("デジタル庁".to_owned()),
        home_href: Some("../index.html".to_owned()),
        document_href: Some("../plan.html".to_owned()),
        edit_href: Some("https://docs.sorane.dev/editor?open=test".to_owned()),
        extra_stylesheets: vec!["../media/dads/fonts/noto-sans-jp/index.css".to_owned()],
        ..SlideDeckHtmlOptions::default()
    };
    let rendered = render_slide_deck_html(SAMPLE_DECK, &RenderOptions::default(), &opts, None)
        .expect("render");
    assert_eq!(rendered.slide_count, 8);
    assert_strict_csp(&rendered.html);
    assert!(rendered.html.contains("data-layout=\"cover\""));
    assert!(rendered.html.contains("data-layout=\"layers\""));
    assert!(rendered.html.contains("data-layout=\"visual-top\""));
    assert!(rendered.html.contains("data-layout=\"matrix\""));
    assert!(rendered.html.contains("data-layout=\"timeline\""));
    assert!(rendered.html.contains("data-layout=\"cards\""));
    assert!(rendered.html.contains("data-layout=\"compare\""));
    assert!(rendered.html.contains("theme-dads"));
    assert!(
        rendered
            .html
            .contains("href=\"https://www.example.go.jp/\"")
    );
    assert!(rendered.html.contains("href=\"../index.html\""));
    assert!(rendered.html.contains("href=\"../plan.html\""));
    assert!(
        rendered
            .html
            .contains("href=\"../media/dads/fonts/noto-sans-jp/index.css\"")
    );
    #[cfg(feature = "diagrams")]
    {
        assert_eq!(
            rendered.html.matches("data:image/svg+xml;base64,").count(),
            2
        );
        assert!(
            !rendered.html.contains("<td>7400</td>"),
            "consumed chart table should not duplicate"
        );
    }
    #[cfg(not(feature = "diagrams"))]
    assert_eq!(
        rendered.html.matches("data:image/svg+xml;base64,").count(),
        0
    );
    assert!(rendered.css.contains("@media print"));
    assert!(rendered.js.contains("btn-print"));
}

#[test]
fn cli_slides_json_emits_valid_bundle() {
    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let mut child = Command::new(bin)
        .args([
            "--no-config",
            "--slides-json",
            "--slides-brand",
            "TestBrand",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn sorane-render");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(SAMPLE_DECK.as_bytes())
        .unwrap();
    let output = child.wait_with_output().expect("wait sorane-render");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let val: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(val["slide_count"], 8);
    let html = val["html"].as_str().expect("html string");
    assert_strict_csp(html);
    assert!(html.contains("TestBrand"));
    #[cfg(feature = "diagrams")]
    assert_eq!(html.matches("data:image/svg+xml;base64,").count(), 2);
    #[cfg(not(feature = "diagrams"))]
    assert_eq!(html.matches("data:image/svg+xml;base64,").count(), 0);
}
