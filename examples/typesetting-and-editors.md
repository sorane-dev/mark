---
title: "soraneMark 組版・エディタ連携ショーケース"
subtitle: "Vivliostyle / CSS Paged Media・Pure-Rust Typst・エディタ同期の実サンプル"
author: "soraneMark Contributors"
date: "2026-12-18"
lang: ja
description: "インライン脚注、DPUB-ARIA セクション化、改ページ・名前付きページ、日本語組版、Typst 出力、エディタ同期対応を確認できる単一ソース実サンプル。"
---

# soraneMark 組版・エディタ連携ショーケース

:::toc

## 1. 組版とエディタ連携のパイプライン

soraneMark は単一の Markdown 原稿から、エディタ支援（`data-source-line` / `sorane-lsp` / `sorane-preview --editor-sync`）、CSS Paged Media（Vivliostyle 向け Web Publication バンドル）、および外部バイナリ不要の Typst（`.typ`）ソース出力を生成できます。全体の構成は @fig:pipeline に示します。

```mermaid alt="単一原稿からエディタプレビュー・Vivliostyle HTML・Typst ソースへ変換するパイプライン図"
flowchart LR
  Src["Markdown 原稿"] --> IR["soraneMark 統合 IR"]
  IR --> Edit["エディタ同期 / LSP"]
  IR --> Viv["Vivliostyle HTML + CSS"]
  IR --> Typ["Pure-Rust Typst (.typ)"]
```

**図 1**: soraneMark の単一ソース出力パイプライン {#fig:pipeline}

## 2. 日本語組版・相互参照・インライン脚注

縦書き・横書きを問わず、ルビ（{漢字|かんじ}）、[傍点]{.em}、および縦中横（[2026]{.tcy}）を組み込めます。`--inline-footnotes`（または `footnotes = "inline-paged"`）を有効にすると、通常の脚注[^single]だけでなく複数段落の脚注[^multi]も参照位置に `<span class="footnote" role="doc-footnote">` として展開され、Typst 出力では `#footnote[...]` に変換されます。

主な出力モードの比較は @tbl:modes のとおりです。

| 出力モード | 主なオプション | 想定用途 |
| --- | --- | --- |
| スタンドアロン Paged Media HTML | `--standalone --page-size B5 --spread --inline-footnotes --sectionize --title-page` | ブラウザ印刷・Vivliostyle 単体組版 |
| Vivliostyle 書籍バンドル | `--vivliostyle --out-dir dist/` | 複数章の Web Publication / PDF 化 |
| Pure-Rust Typst エクスポート | `--typst --typst-paper jis-b5` | Typst CLI での組版・二次編集 |
| エディタ同期プレビュー | `sorane-preview --editor-sync --workspace DIR` | Zed / VS Code との双方向連携 |

**表 1**: 組版・エディタ連携モードの比較 {#tbl:modes}

:::note
デフォルトの `RenderOptions::default()` および `StandaloneOptions::default()` では従来の HTML 出力を維持しており、組版向けの拡張はすべてオプトインです。
:::

改ページの挙動は次節（@sec:landscape）で確認できます。

:::pagebreak

### 2.1 手動改ページとコマンド例

`:::pagebreak` は自動改ページ、`:::pagebreak right`（または `recto`）は右ページ送り、`:::pagebreak left`（または `verso`）は左ページ送りを指定します。

```sh
# スタンドアロン Paged Media HTML 出力
sorane-render --standalone --title-page --inline-footnotes --sectionize \
  --page-size B5 --spread --target-counter-pages --css-layer \
  examples/typesetting-and-editors.md > typesetting-showcase.html

# Pure-Rust Typst ソース出力
sorane-render --typst --typst-paper jis-b5 \
  examples/typesetting-and-editors.md > typesetting-showcase.typ
```

:::pagebreak right

## 3. 名前付きページ（横向きページ・奥付） {#sec:landscape}

`:::page landscape` を使うと、横幅の広い比較表を横向きページ（`@page landscape`）に分離できます。

:::page landscape
| 項目 | HTML 既定モード | Vivliostyle / Paged Media | Pure-Rust Typst | エディタ同期 |
| --- | --- | --- | --- | --- |
| 脚注表現 | 末尾 `footnote-definition` | インライン `span.footnote` | `#footnote[...]` | 行番号マッピング対応 |
| 見出し階層 | フラットな `<h1>`〜`<h6>` | `<section class="levelN">` + DPUB-ARIA | `=` 階層 + `<label>` | Semantic Tokens / Outline |
| 改ページ指定 | `<hr class="sorane-pagebreak">` | `break-before: page/left/right` | `#pagebreak()` | 補完・ホバー対応 |
| 相互参照 | アンカーリンク | `.sorane-xref` + `target-counter()` | `@label` | 定義ジャンプ・参照数 Lens |
| スタイル分離 | インライン埋め込み CSS | 共有 `@layer sorane-base` | プリアンブル `#set` / `#let` | JSON Schema 検証 |
:::

:::page colophon
**奥付（サンプル）**

- 書名: soraneMark 組版・エディタ連携ショーケース
- 発行日: 2026-12-18
- 作成: soraneMark Contributors
- ライセンス: MIT OR Apache-2.0
:::

[^single]: 単一段落の脚注は、そのまま本文参照位置にインライン展開されます。

[^multi]: 複数段落から構成される脚注の 1 段落目です。

    2 段落目には **強調** や `インラインコード` などの装飾も保持されます。
