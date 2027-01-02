---
title: soraneMark 横書き組版 Conformance フィクスチャ
subtitle: Phase 0 CSS Paged Media 検証文書
author: soraneMark Contributors
date: "2026-12-18"
lang: ja
---

# 横書き技術書 Conformance {#sec:intro}

:::toc

本書は @sec:intro から始まり、@fig:arch と @tbl:spec、および文献 [@knuth1984] を参照する。

本文中の複数段落脚注テスト[^fn1]。同じ脚注の再参照[^fn1]。

[^fn1]: 脚注の第1段落。

    脚注の第2段落では**太字**とインライン数式 $E = mc^2$ を含む。

## 構造化ブロックとコールアウト

:::note[注記]
Docusaurus 互換コールアウトの組版確認。
:::

:::warning
GitHub / Obsidian 互換コールアウトの組版確認。
:::

:::tabs
:::tab[Rust]
```rust title="main.rs" hl="2" linenos
fn main() {
    println!("hello");
}
```
:::
:::tab[TOML]
```toml
[publication]
size = "A4"
```
:::
:::

:::steps 導入手順
1. 仕様を凍結する
2. Conformance フィクスチャを用意する
3. 自動検証ゲートを回す
:::

:::columns 2
左段の本文。

:::columnbreak

右段の本文。
:::

:::cards 2
:::card[カードA]
非分割サブコンテナとして `taffy` 委譲想定。
:::
:::card[カードB]
印刷時は `break-inside: avoid` で保護する。
:::
:::

:::requirement{id=REQ-001 level=MUST}
すべての出力は同一入力からバイト単位で決定論的でなければならない。
:::

## 図表・数式・SVG

$$
\int_{0}^{\infty} e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}
$$

```svg title="アーキテクチャ概念図" alt="シンプルなボックス図"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 60" width="240" height="60">
  <rect x="4" y="8" width="100" height="44" rx="6" fill="#e8eefc" stroke="#2563eb"/>
  <text x="54" y="34" text-anchor="middle" font-size="12" fill="#111">HTML/CSS</text>
  <line x1="104" y1="30" x2="136" y2="30" stroke="#2563eb" stroke-width="2"/>
  <rect x="136" y="8" width="100" height="44" rx="6" fill="#ecfdf5" stroke="#059669"/>
  <text x="186" y="34" text-anchor="middle" font-size="12" fill="#111">PDF</text>
</svg>
```

図: アーキテクチャ概要 {#fig:arch}

| 項目 | 仕様 | 備考 |
| --- | --- | --- |
| ページ設定 | 横書き・縦書き <!-- colspan:2 --> | |
| 脚注 <!-- vmerge:start --> | `float: footnote` | Phase 3 |
| <!-- vmerge:continue --> | `footnote-policy: line` | 収束制御 |

表: 検証対象仕様一覧 {#tbl:spec}

:::pagebreak

## 横向きページ

:::page landscape
横向き名前付きページに配置するワイドな表。

| 列1 | 列2 | 列3 | 列4 |
| --- | --- | --- | --- |
| A | B | C | D |
:::

:::page colophon
発行: soraneMark Project / Phase 0 Conformance Corpus
:::

```bibtex
@book{knuth1984,
  title = {The TeXbook},
  author = {Knuth, Donald E.},
  year = {1984}
}
```
