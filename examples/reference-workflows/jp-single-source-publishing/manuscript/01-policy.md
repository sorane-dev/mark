---
title: デジタル手続ガイドライン 本文
description: ルビ・傍注・索引・表結合・図表を備えた日本語単一ソース原稿。
lang: ja
---

# デジタル手続ガイドライン {#policy-top}

本ガイドラインは、{電子申請|でんししんせい}および{公文書管理|こうぶんしょかんり}における[単一ソース出版]{.index}の標準運用を定めます。[印刷出力時は `sorane-typeset` により PDF/A-2b+UA-1 へ直接組版できます。]{.sidenote}

## 審査区分と標準処理期間 {#schedule}

| 手続分類 <!-- colspan:2 --> | | 審査基準 |
| --- | --- | --- |
| 個人向け | 法人向け | オンライン自動検証 |

## 処理フロー {#process-flow}

```mermaid alt="Markdown 原稿から HTML・PDF/A・EPUB・スライドを同時生成する構成"
flowchart LR
    Src[日本語 Markdown] --> Mark[sorane-mark]
    Mark --> Html[Accessible HTML]
    Mark --> Typeset[sorane-typeset PDF/A+UA]
    Mark --> Slides[Strict-CSP Slides]
```

## 索引 {#policy-index}

:::index
:::
