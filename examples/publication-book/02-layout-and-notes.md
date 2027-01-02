---
title: "第2章 ページレイアウトと脚注組版"
lang: ja
---

# 第2章 ページレイアウトと脚注組版

Vivliostyle 向けバンドル出力では、`sorane-mark.css` が `@layer sorane-base` 内に共有 CSS をまとめ、各章 HTML は `<link rel="stylesheet" href="sorane-mark.css">` で参照します。そのため、後段のテーマ CSS から詳細度競合なしに上書きできます。

## 2.1 日本語表現とインライン脚注

技術書でもルビ（{組版|くみはん}）や[傍点]{.em}を自然に記述できます。`inline_footnotes = true` の場合、脚注[^paged]は CSS Paged Media の `float: footnote` に適合した `<span class="footnote" role="doc-footnote">` として展開されます。

:::tip
見開き印刷（`spread = true`）を有効にすると、`@page :left` と `@page :right` の柱・ノンブル配置が自動で切り替わります。
:::

:::pagebreak right

## 2.2 横向きページによる比較表

幅広の一覧表は `:::page landscape` で囲み、独立した横向きページへ配置できます。

:::page landscape
| 生成物 | ファイル名 | 役割 |
| --- | --- | --- |
| 共有スタイルシート | `sorane-mark.css` | `@layer sorane-base` と `@page`・脚注・相互参照スタイル |
| 目次文書 | `toc.html` | `role="doc-toc"` を備えた章リンク一覧 |
| Web Publication マニフェスト | `publication.json` | W3C / Vivliostyle 互換の `readingOrder` とメタデータ |
| Vivliostyle 設定 | `vivliostyle.config.js` | PDF 出力先やエントリ順を定義する設定モジュール |
:::

[^paged]: 共有 CSS に `@footnote`・`::footnote-call`・`::footnote-marker` の基本ルールが含まれます。
