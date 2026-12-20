---
title: soraneDocs 互換 Conformance フィクスチャ
lang: ja
citation_style: sist02
margins: 20mm 15mm
columns: 2
column_separator: true
header: 極秘資料
footer: Page
watermark: DRAFT
even_and_odd_headers: true
機密区分: 社外秘
vars:
  product: soraneDocs
x-ibis-blocks:
  note:
    title: 補足事項
---

# {{vars.product}} 互換タグ検証 {#sec:compat}

[TOC]

## コールアウトと詳細折りたたみ

:::info
情報コールアウト。
:::

:::tip
ヒントコールアウト。
:::

:::warning
警告コールアウト。
:::

:::danger
危険コールアウト。
:::

:::caution
注意コールアウト。
:::

:::message
メッセージコールアウト。
:::

> [!NOTE]+
> 展開状態の GitHub / Obsidian コールアウト。

:::details 詳細情報
折りたたみコンテナの本文。
:::

## インライン装飾と参照

==ハイライト==、++下線++、^上付き^、~下付き~、~~取り消し線~~。

CriticMarkup の追記 {++追加文++} と置換 {~~旧表現~>新表現~~}。

ショートカットキー: <kbd>Ctrl</kbd>+<kbd>S</kbd>。

縦中横 [99]{.tcy} と傍点 [強調]{.em} と [傍点エイリアス]{.emphasis} とルビ {組版|くみはん}。

参照テスト: @fig:d1 と文献 [@sato2026]。

図: 互換検証図 {#fig:d1}

中央揃え段落の属性記法。 {#p-centered align=center}

通常脚注[^fn-compat]と文末注[^en-1]の分離テスト。

## 定義リストと表結合

CSS 組版
: 宣言的スタイルシートでページメディアを記述する方式。

| 区分 | 内容 | 備考 |
| --- | --- | --- |
| 互換 | 結合セルテスト <!-- colspan:2 --> | |

::: columnbreak

::: pagebreak

::: section next-page size=A4 orientation=landscape columns=2 page_number=1
セクション属性付きの本文。
:::

## セキュリティブロック

:::finding-summary 監査所見サマリ
重大な欠陥は検出されませんでした。
:::

:::ioc
indicator: example.invalid
sha256: 0123456789abcdef
:::

:::timeline
- 2026-12-18: Phase 0 開始
- 2026-12-20: Gate 5 検証完了
:::

## 参考文献

::: bibliography ja-JP

```bibtex
@article{sato2026,
  title = {Pure Rust Typesetting},
  author = {Sato, Ken},
  year = {2026}
}
```

[^fn-compat]: 通常脚注（`InlinePaged` 時はインライン展開）。

[^en-1]: 文末注として分離される注記。
