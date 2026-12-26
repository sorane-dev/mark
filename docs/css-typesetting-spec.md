---
title: Pure Rust CSS Paged Media 組版サブセット仕様（Phase 0）
description: ブラウザ非依存の Pure Rust CSS 組版エンジン向け対応 CSS サブセット、非目標、soraneDocs Markdown タグ互換マトリクス、Phase 0 Conformance 検証契約、および crates/sorane-typeset 実装ステータス（MathML 2D / 縦書き JLREQ / WASM / CLI）。
lang: ja
section: Reference
---

# Pure Rust CSS Paged Media 組版サブセット仕様（Phase 0）

[README](../README.md) · [Syntax Quick Reference](syntax-reference.md) · [Editions, Publication Markup, and References](editions-and-publication.md)

本ドキュメントは、ブラウザ（Chromium 等）に依存せず Pure Rust で Vivliostyle 相当の書籍・技術書・公文書組版を実現するための **Phase 0 仕様書（Normative Contract）** である。対象を汎用 Web CSS ではなく「組版用 CSS Paged Media サブセット」に限定し、Markdown タグレベルでは `soraneDocs`（`sorane-dev/docs`）との互換性を目標に定める。

共通の改正原稿からの五点セット生成、縦書き段組、字詰め、禁則、新旧対照表の指定方法と制限は[組版見本](https://github.com/sorane-dev/typeset/blob/main/examples/legislation/README.md)を参照。

## 目的と設計原則

### 位置付けとライセンス方針

- **MIT / Apache-2.0 統一**: `sorane-mark`・`sorane-dev/sites`・`sorane-dev/font`・`sorane-dev/moji` と同じパーミッシブライセンスの下で、CLI / ライブラリ / WASM へ自由に組み込める組版基盤を目指す。
- **`ibisOffice`（`sorane-dev/docs`）との棲み分け**: `ibisOffice` は `AGPL-3.0-only`（商用デュアル）であり「Microsoft Word と画素レベルで互換な編集体験・行政提出用 `.docx` 流通」を最適化する器である。一方、本仕様の組版エンジンは「Word 互換制約から自由な出版組版品質（JLREQ・CSS Paged Media）」「Web / PDF ワンソース生成」「ヘッドレスかつ決定論的なバッチ組版」を担う。

### 5 つの設計柱

1. **論理座標系ファースト（Logical Coordinates First）**: レイアウト計算全体を物理軸（`x`/`y`, `width`/`height`）ではなく論理軸（`inline-size`/`block-size`, `inline-start`/`inline-end`, `block-start`/`block-end`）で記述し、描画直前に `writing-mode` へ射影する。
2. **Fragmentation-First**: 単一の長いキャンバスを描いてからスライスするのではなく、残りブロックサイズ・ページテンプレート・脚注領域を制約として渡し、Box Tree から直接 Fragment Tree を生成する。
3. **多パス収束（Multi-pass Convergence）**: `counter(pages)`・`target-counter()`・`leader()`・`float: footnote`（特に `footnote-policy: line`）の循環依存を、上限回数と発散検知を備えた反復収束ループで解く。
4. **バイト単位決定論（Byte-identical Determinism）**: 同一の入力文書・CSS・フォント・アセットから、実行環境を問わずバイト単位で同一の HTML/IR/PDF を生成する。
5. **`soraneDocs` Markdown タグ互換**: 同じ Markdown 原稿を `soraneDocs`（編集・DOCX）と `sorane-mark`（自動組版・CSS Paged Media / WebPub）で相互運用できるよう、フロントマター・ディレクティブ・インライン記法の互換契約を明文化し自動検証する。

### 想定パイプライン

```text
sorane-mark (Markdown -> HTML / CSS / Metadata IR)
  -> [1] Parse & Cascade (html5ever + cssparser / selectors + Paged Media パーサ)
  -> [2] Logical Box Tree (全プロパティを inline / block 論理軸へ正規化)
  -> [3] Text & Inline Engine (read-fonts + skrifa + harfrust + icu_segmenter + unicode-bidi)
         - 横書き: parley_engine を活用
         - 縦書き・ルビ・縦中横・JLREQ: UAX #50 分割 + 自前インラインフォーマッタ
  -> [4] Fragmentation & Multi-pass Page Engine (自前実装)
  -> [5] Vector / PDF Backend (krilla + krilla-svg -> PDF / PDF/A / PDF/UA-1)
```

※ Flexbox / Grid は「ページ分割されない独立ブロック内（カード・シート・図表等）」に限定して `taffy` へサブレイアウト委譲する構成を想定する。

## CSS 組版サブセット仕様（Normative Contract）

### 対応 At-rules

| At-rule | 主な対象構文 | 導入 Phase |
| --- | --- | --- |
| `@media` | `@media print`, `@media all`（`prefers-color-scheme` は印刷時 `light` 固定） | Phase 1 |
| `@layer` | `@layer sorane-base { ... }` 等のカスケード層 | Phase 1 |
| `@page` | 無名 `@page`, `:first`, `:left`, `:right`, `:blank`, 名前付き（`landscape`, `portrait`, `wide`, `cover`, `colophon`, 任意名） | Phase 1–2 |
| マージンボックス | `@top-left-corner`, `@top-left`, `@top-center`, `@top-right`, `@top-right-corner`, `@right-top`, `@right-middle`, `@right-bottom`, `@bottom-right-corner`, `@bottom-right`, `@bottom-center`, `@bottom-left`, `@bottom-left-corner`, `@left-bottom`, `@left-middle`, `@left-top` | Phase 2 |
| `@footnote` | 脚注領域の境界線・余白・配置制御 | Phase 3 |
| `@font-face` | 埋め込み／ローカルフォント（TTF / OTF / TTC / WOFF2）と `font-family` / `font-weight` / `font-style` / `unicode-range` | Phase 2 |
| `@counter-style` | CSS Counter Styles Level 3（`cyclic`/`fixed`/`symbolic`/`alphabetic`/`numeric`/`additive`/`extends`, `range`/`pad`/`negative`/`prefix`/`suffix`/`fallback`, `hiragana`/`katakana`/`hiragana-iroha`/`katakana-iroha` 等の日本語組込み表記） | Phase 4–5（実装済） |

### 対応セレクタとカスケード

- **基本・結合子**: 型、クラス、ID、`*`、子孫（空白）、子（`>`）、隣接（`+`）、一般兄弟（`~`）。
- **属性セレクタ**: `[attr]`, `[attr="val"]`, `[attr^="prefix"]`, `[attr$="suffix"]`, `[attr*="substr"]`（例: `a[href^="http"]`, `nav[role="doc-toc"]`）。
- **関数・構造擬似クラス**: `:not(...)`, `:first-child`, `:last-child`, `:nth-child(...)`, `:root`, `:first-of-type`。
- **擬似要素**: `::before`, `::after`, `::marker`, `::footnote-call`, `::footnote-marker`。
- **値機構**: CSS Custom Properties（`--*` と `var()`）、`calc()`、`attr()`、`!important`、`@layer` 優先順位。

### 対応プロパティ一覧

#### ボックス・サイズ・テーブル・局所レイアウト（Phase 1–3）

- `display`（`block`, `inline`, `inline-block`, `list-item`, `table`, `table-header-group`, `table-row-group`, `table-footer-group`, `table-row`, `table-cell`, `flex`, `grid`, `none`）
- 論理・物理ボックス寸法: `margin*`, `padding*`, `border*`, `inline-size`, `block-size`, `width`, `height`, `min-inline-size`, `max-inline-size`, `min-block-size`, `max-block-size`, `min-width`, `max-width`, `min-height`, `max-height`, `box-sizing`, `border-radius`
- テーブル: `border-collapse`, `border-spacing`, `table-layout`, `vertical-align`
- 非分割サブコンテナ向け Flex / Grid: `flex`, `flex-direction`, `flex-wrap`, `grid-template-columns`, `grid-template-rows`, `grid-column`, `grid-row`, `gap`, `column-gap`, `row-gap`, `align-items`, `align-self`, `justify-content`, `justify-items`, `place-items`
- 位置決め（局所要素向け）: `position`（`static`, `relative`, `absolute`, `running()`）, `inset*`, `top`, `right`, `bottom`, `left`, `z-index`, `overflow`（`visible`, `hidden`, `clip`）

#### Fragmentation・Paged Media・GCPM（Phase 2–5）

- ページ制御: `page`, `size`（`A4`, `A5`, `B5`, `JIS-B5`, `JIS-B4`, `letter`, `landscape`, `portrait`, 任意長さ）, `bleed`, `marks`（Phase 5）
- 分割制御: `break-before`, `break-after`, `break-inside`（および `page-break-before`, `page-break-after`, `page-break-inside` 互換エイリアス）, `orphans`, `widows`, `box-decoration-break`
- 生成コンテンツ・カウンタ: `content`（文字列, `attr()`, `string()`, `counter()`, `counters()`, `target-counter()`, `target-text()` [`content`/`before`/`after`/`first-letter`・マルチパス収束], `leader()`, `element()`）, `string-set`, `counter-reset`, `counter-set`, `counter-increment`, `@counter-style`（`list-style-type` / `@page` マージンボックス連動）, `quotes`
- 脚注（Phase 3）: `float: footnote`, `footnote-display`（`block`, `inline`, `compact`）, `footnote-policy`（`auto`, `line`）
- ページフロート（Phase 5）: `float`（`top`, `bottom`, `block-start`, `block-end`, `inline-start`, `inline-end`, `snap-block`, `left`, `right`, `none`）, `clear`

#### タイポグラフィ・日本語組版・縦書き（Phase 2, 4）

- 基本文字組: `font`, `font-family`, `font-size`, `font-weight`, `font-style`, `font-variant*`, `font-feature-settings`, `line-height`, `letter-spacing`, `word-spacing`, `text-align`, `text-align-last`, `text-indent`, `text-decoration*`, `text-transform`, `vertical-align`, `white-space`, `word-break`, `overflow-wrap`, `hyphens`
- 縦書き・横書き日本語組版（Phase 4）: `writing-mode`（`horizontal-tb`, `vertical-rl`, `vertical-lr`）, `text-orientation`（`mixed`, `upright`, `sideways`）, `text-combine-upright`（`all`, `none`, `digits` 既定2桁・上限指定2〜4桁）, `text-emphasis`（`-webkit-text-emphasis` 互換エイリアス含む）, `line-break`（`strict`, `normal`, `loose`）, `hanging-punctuation`, 横書き2段ルビ・縦書きルビ（`ruby-position: over | under`, `ruby-align: start | center | space-around | space-between`, `<rp>` 非表示, モノルビ対応）

#### 段組み・色・印刷表現（Phase 2, 5）

- 多段組み（Phase 5）: `column-count`, `column-width`, `column-gap`, `column-rule`, `column-span`
- 色・背景・リスト: `color`, `background`, `background-color`, `background-image`, `background-size`, `background-position`, `background-repeat`, `opacity`, `list-style`, `list-style-type`, `list-style-position`, `visibility`, `object-fit`, `aspect-ratio`, `print-color-adjust`
- CMYK / 特色（Phase 5）: `device-cmyk()` 等の印刷用色空間指定

### 画面専用プロパティの扱い

`assets/sorane-mark.css`（`BASE_CSS`）は Web プレビューと印刷の双方を担うため、画面専用プロパティ（例: `cursor`, `transition`, `user-select`, `overflow-x`, `overflow-y`, `scroll-margin-top`, `outline*`, `box-shadow`, `appearance`, `pointer-events`, `-webkit-overflow-scrolling`, `transform`, `filter`, `clip-path`, `fill`, `stroke` 等）を含む。印刷組版エンジンではこれらをエラーとせず、**安全に無視（graceful ignore）** する契約とする。`tests/typesetting_conformance.rs` の静的検査では、`@media print` 内は厳格なサブセット許可リスト、`BASE_CSS` 全体は「サブセット許可リスト ∪ 画面専用無視リスト」で全プロパティの分類漏れを検知する。

### 明確な非目標（Out of Scope）

- JavaScript 実行・動的 DOM 操作・`fetch` 等のネットワーク取得
- CSS アニメーション / トランジション（`@keyframes`, `animation*`）
- `@container` コンテナクエリ、`:has()` セレクタ
- 対話擬似クラス（`:hover`, `:focus`, `:active`, `:checked` の動的遷移）
- 3D Transform、WebGL、複雑な `filter` / `backdrop-filter`
- CSS Subgrid、CSS Shapes / Exclusions、Quirks Mode

## soraneDocs Markdown タグ互換マトリクス

`sorane-dev/docs`（`ibis-formats/src/markdown/`）の主要タグ・フロントマターと、現在の `sorane-mark` の出力契約および CSS 組版へのマッピングを以下に整理する。ステータス凡例:

- `Supported`: 現在の `sorane-mark` で出力契約が確立済み
- `Gap (Phase 1)`: Phase 1 で `sorane-mark` 側または組版マッピング側へ追加予定（`tests/fixtures/typesetting/04-soranedocs-gaps.md` と `manifest.json` で自動追跡）
- `Out of Scope`: CSS 組版サブセットの対象外（またはセキュリティ方針により意図的に無効化）

### Front matter

| `soraneDocs` キー | `sorane-mark` 出力 / 解釈 | CSS 組版マッピング | ステータス |
| --- | --- | --- | --- |
| `title`, `subtitle`, `author`, `date`, `lang`, `description` | `<title>`, `<meta>`, タイトルページ (`role="doc-titlepage"`), `string-set` | `@page` 柱、`pdf` メタデータ、`html[lang]` | `Supported` |
| `size`, `paper`, `page`, `orientation` | `StandaloneOptions.page_size`（`size`/`paper`/`page` + `orientation` 合成） | `@page { size: ...; }` | `Supported` |
| `margin`, `margins`（文字列または `{top, right, bottom, left}`） | `StandaloneOptions.page_margin` | `@page { margin: ...; }` | `Supported` |
| `writing_mode`, `writing-mode`, `direction`, `text_direction` | `html.sorane-vertical`（`vertical` / `vertical-rl` / `tategaki` / `rl` / `tb-rl`） | `writing-mode: vertical-rl` | `Supported` |
| `audience`, `manual_profile`, `targets`, `vars`, `vars_file`, `vars_files`, `x-ibis-blocks`, `citation_style` (`ieee`/`apa`/`sist02`), `bibliography` | レンダリング前処理・コールアウト上書き・引用整形 | 前処理で確定後に組版へ投入 | `Supported` |
| `margin_top`, `margin_bottom`, `margin_left`, `margin_right`, `page.margins.*`, `page.size`, `page.columns`, `orientation` 単独指定 | `StandaloneOptions.page_margin` / `page_size` / `columns` | `@page { margin: ...; size: ...; }` / `column-count` | `Supported` |
| `columns`, `column_separator` | `StandaloneOptions.columns` / `column_separator` | `column-count`, `column-gap`, `column-rule`, `column-span` | `Supported` |
| `header`, `footer`（`{page}` / `{pages}` 対応）, `even_and_odd_headers`, `watermark` | `@page` マージンボックス、`@page :left/:right`、Base64 SVG Data URI `background-image` | マージンボックス・見開き柱・透かし背景 | `Supported` |
| `font`, `font_family`, `east_asian_font`, `font_size`, `page_grid`, `page_line_pitch`, `indent_paragraphs`, `hanging_indent`, `cover`, `design_system` | `StandaloneOptions`（`apply_metadata` / `from_metadata`）で印刷 CSS・メタタグ・`@page cover` 表紙へ反映（サニタイズ済み） | `font-family`, `font-size`, `line-height`, `text-indent`, `padding-inline-start`, `@page cover`, `data-design-system`, `sorane.page-grid` | `Supported` |
| `sensitivity`, `tlp`, `機密区分` 等の機密ラベル系キー | `StandaloneOptions.classification`、`<meta name="sorane.classification">`、表紙バッジ | `@top-center` / 表紙ラベル | `Supported` |

### 改ページ・セクション・段組みディレクティブ

| Markdown 記法 | `sorane-mark` 出力 HTML/CSS 契約 | CSS 組版マッピング | ステータス |
| --- | --- | --- | --- |
| `:::pagebreak` / `::: pagebreak` / `right` / `recto` / `left` / `verso` | `<hr class="sorane-pagebreak [sorane-pagebreak-right\|left]">` | `break-before: page \| right \| left` | `Supported` |
| `:::page landscape\|portrait\|wide\|cover\|colophon` | `<div class="sorane-page sorane-page-<name>" data-sorane-page="<name>" [role="doc-cover\|doc-colophon"]>` | `page: <name>` | `Supported` |
| スタンドアロン `::: columnbreak` / `:::columnbreak`（`:::columns` 外） | `<hr class="sorane-columnbreak" aria-hidden="true">`（AI Markdown 省略、Typst `#colbreak()`） | `break-before: column` | `Supported` |
| `::: section next-page\|odd-page\|even-page\|continuous\|next-column\|end [...]` | `<section class="sorane-section sorane-section-N [sorane-section-break-...]" data-sorane-section="sorane-sec-N" ...>` + 動的 `@page sorane-sec-N`（AI Markdown は展開のみ、Typst `#pagebreak()` / `#colbreak()`） | 名前付き `@page` 切替・`break-before`・`column-count`・`counter-reset: page` | `Supported` |

### 日本語インライン・文字基盤

| Markdown 記法 | `sorane-mark` 出力 HTML/CSS 契約 | CSS 組版マッピング | ステータス |
| --- | --- | --- | --- |
| `{漢字\|かんじ}`, `漢字《かんじ》`, `｜親文字《よみ》` | `<ruby>親文字<rt>よみ</rt></ruby>` | ルビ組版（肩付き/中付き/はみ出し制御） | `Supported` |
| `《《傍点》》`, `[傍点]{.em}`, `[傍点]{.emphasis}` | `<span class="sorane-emphasis">` | `text-emphasis: filled dot` | `Supported` |
| `[25]{.tcy}` | `<span class="sorane-tcy">` | `text-combine-upright: all` | `Supported` |
| IVS 異体字シーケンス（`U+E0100`〜`U+E01EF`） | UTF-8 非破壊保持（ルビ親文字内も含む） | `harfrust` / OpenType cmap Format 14 そのまま描画 | `Supported` |

### 見出し・目次・脚注・参照・引用

| Markdown 記法 | `sorane-mark` 出力 HTML/CSS 契約 | CSS 組版マッピング | ステータス |
| --- | --- | --- | --- |
| `[TOC]` / `::: toc` | `<nav class="table-of-contents" role="doc-toc">` | `leader('.') target-counter(attr(href url), page)` | `Supported` |
| `::: bibliography` | `<section class="sorane-bibliography" role="doc-bibliography">` | 参考文献ブロック | `Supported` |
| `[^id]` 脚注 | `InlinePaged`: `<span class="footnote" role="doc-footnote">` / `Endnotes`: 文末リスト | `float: footnote`, `@footnote`, `::footnote-call`, `::footnote-marker` | `Supported` |
| `[^en-...]` 文末注の自動分離 | 脚注と独立採番し、`InlinePaged` 時も `<section class="sorane-endnotes" role="doc-endnotes">` へ分離（`id="sorane-en-N"` / `role="doc-endnote"`） | 文末注セクション | `Supported` |
| `{#fig:id}` / `{#tbl:id}` / `{#eq:id}` / `{#sec:id}` + `@fig:id` 等 | `<a class="sorane-xref" href="#...">`（`sectionize: true` 時） | `target-counter(attr(href url), page)` | `Supported` |
| `[@key]`, `{{cite:...}}`, 型付き参照 `[[req:...]]`, Obsidian `[[...]]` / `![[...]]`, `[[term:...]]` | アンカーリンク・引用リスト整形 | 相互参照・文献リスト | `Supported` |
| 段落属性 `{#id align=left\|center\|right\|justify\|both\|distribute}`（`text-align=` 含む） | `<p id="..." class="sorane-align-...">`（`{{seq:...}}` 段落は既存の `align="..."` 互換維持） | `id` 属性と `text-align` / `text-align-last` | `Supported` |
| `::: bibliography <locale>` | `<ol class="bibliography ..." lang="..." data-locale="...">`（BCP 47 / Word LCID `1041`→`ja-JP` 等対応） | ロケール指定付き参考文献 | `Supported` |

### コンテナ・コールアウト・エディション・表・メディア

| Markdown 記法 | `sorane-mark` 出力 HTML/CSS 契約 | CSS 組版マッピング | ステータス |
| --- | --- | --- | --- |
| `:::info`, `:::note`, `:::tip`, `:::warning`, `:::caution`, `:::danger`, `:::message`, `> [!NOTE\|+\|-]` | `<aside class="callout ...">` / `<details class="callout ...">` | `break-inside: avoid` | `Supported` |
| `:::details`, `:::tabs`/`:::tab`, `:::steps`, `:::columns`/`:::column`, `:::cards`/`:::card`, `:::lead`, `:::center`, `:::align`, `:::requirement` | 各種セマンティックコンテナ（印刷時 `tabs` は全パネル展開） | Block / Grid / `break-inside: avoid` | `Supported` |
| エディション制御（`:::internal-only`, `:::redacted`, `:::answer`, `:::instructor-only`, `:::only`, `:::exclude`, `:::include`, `:::handout`, `:::notes`） | 前処理で選択・伏せ字化 | 選択済み本文を組版 | `Supported` |
| 定義リスト（`<dl><dt><dd>`）、MyST ディレクティブ | 標準 HTML 要素出力 | Block / `break-after: avoid`（`<dt>`） | `Supported` |
| GFM テーブル + `<!-- colspan:N -->` + `<!-- vmerge:start/continue -->` + `<!-- nested-table -->` | `<table>` + `colspan`/`rowspan` + ネスト表 | `display: table`, `thead { display: table-header-group; }`, `tr { break-inside: avoid; }` | `Supported` |
| 数式（`$...$`, `$$...$$`） / 図表 `svg` フェンス | MathML / `<figure class="diagram diagram--svg"><img src="data:image/svg+xml;base64,..."></figure>` | `krilla-svg` によるベクター埋め込み | `Supported` |
| セキュリティブロック（`:::finding-summary`, `:::ioc`, `:::timeline`） | `<section class="sorane-finding-summary\|sorane-ioc\|sorane-timeline">` + IoC 表・時系列リスト（AI 出力時は平文ラベル整形） | `break-inside: avoid`・表/リスト組版 | `Supported` |

### インライン装飾・生 HTML タグ

| 記法 / タグ | `sorane-mark` 出力契約 | 備考・ステータス |
| --- | --- | --- |
| `==highlight==`, `++underline++`, `^sup^`, `~sub~`, `~~strike~~` | `<mark>`, `<u>`, `<sup>`, `<sub>`, `<del>` | `Supported` |
| CriticMarkup（`{++...++}`, `{--...--}`, `{~~...~>...~~}`, `{>>...<<}`, `{==...==}`） | `accept` / `reject` / `review` モード出力 | `Supported` |
| `<kbd>...</kbd>` | `<kbd>` 要素として安全にエスケープ変換（`inline::keycaps`） | `Supported` |
| 表セル内の `<br>` / `<br/>` / `<br />` | `<br>` 要素として許可 | `Supported` |
| その他の生 HTML（`<b>`, `<i>`, `<u>`, `<sup>`, `<sub>`, `<ruby>`, `<nobr>`, `<span>`, `<div>`, `<center>`, `<details>` 等） | `src/render.rs` で XSS 防止のためプレーンテキストへエスケープ | `Gap (Phase 1)`（安全な許可リスト方式の導入要否を Phase 1 で判断。`<script>`/`<style>` 等は `Out of Scope`） |

※ 本仕様では、組版エンジンの入力 HTML としては `<br>`, `<b>`/`<strong>`, `<i>`/`<em>`, `<u>`, `<del>`/`<s>`, `<ins>`, `<sup>`, `<sub>`, `<mark>`, `<kbd>`, `<ruby>`/`<rt>`/`<rp>`, `<nobr>`, `<a>`, `<img>`, `<span>`, `<div>`, `<center>`, `<details>`/`<summary>`, `<figure>`/`<figcaption>`, `<table>`, `<dl>`/`<dt>`/`<dd>`, `<section>`/`<article>`/`<aside>`/`<header>`/`<footer>`/`<nav>`/`<main>` を受け入れ対象とする。一方、現在の `sorane-mark` は生 HTML を原則エスケープするため、Markdown 入力では `sorane-mark` 固有記法（`{漢字|かんじ}`, `[25]{.tcy}`, `==...==`, `++...++`, `^...^`, `~...~`, `:::details` 等）の使用を基本とする。

## Phase 0 Conformance テスト体系と検証ゲート

Phase 0 の検証資産は `tests/fixtures/typesetting/` と `tests/typesetting_conformance.rs` で構成する。

### フィクスチャ構成

- `tests/fixtures/typesetting/manifest.json`: 各フィクスチャの `RenderOptions` / `StandaloneOptions`、必須 HTML / CSS アサーション、および `tracked_gaps` を保持する機械可読マニフェスト。
- `01-horizontal-book.md`: 横書き技術書（表紙・目次・相互参照・文献・複数段落脚注・テーブル結合・名前付きページ・コールアウト・タブ・段組み・カード・要件ブロック・数式・SVG・コードブロック）。
- `02-vertical-ja-book.md`: 縦書き日本語書籍（ルビ 3 記法・傍点・縦中横・IVS `U+E0100`/`U+E0101`・禁則/約物ストレス文・脚注・左右改ページ・横書きアイランド）。
- `03-soranedocs-compat.md`: 現行 `sorane-mark` で互換達成済みの `soraneDocs` 記法群（`HeadingIds::Docs`、`x-ibis-blocks`、`vars`、`sist02`、段組み/柱/透かし/機密区分/見開き設定、`::: section` 動的 `@page`、コールアウト、`::: pagebreak`、単独 `::: columnbreak`、段落属性 `{#id align=...}`、文末注 `[^en-*]` 分離、`[...]{.emphasis}`、セキュリティブロック `:::finding-summary` / `:::ioc` / `:::timeline`、`::: bibliography <locale>`、インライン装飾、CriticMarkup、`<kbd>`、定義リスト、表結合）。
- `04-soranedocs-gaps.md`: かつて追跡していた Tier 3 セキュリティブロック（`:::finding-summary`、`:::ioc`、`:::timeline`）の解消確認用回帰フィクスチャ。
- `05-webpub-multi/`: 複数章（`01-ch1.md`, `02-ch2.md`, `03-colophon.md`）による Web Publication Manifest (`publication.json`) および `vivliostyle.config.js` 生成検証用。

### 5 つの自動検証ゲート（Phase 0–5）

1. **バイト単位決定論ゲート**: 全フィクスチャ（`01`〜`03`）を 2 回レンダリングし、診断ゼロかつバイト列が完全一致することを検証する。
2. **CSS サブセット静的検査ゲート**: `cssparser` を用いて生成済み `<style>` および `build_paged_media_css` 全組み合わせを走査し、構文エラー（`BadString` / `BadUrl` / 不正トークン）ゼロと、許可リスト逸脱プロパティゼロを検証する。
3. **HTML/CSS 契約・日本語/IVS 保持ゲート**: マニフェスト定義の必須出力（`role="doc-*"`, `float: footnote`, `target-counter()`, `writing-mode: vertical-rl`, `text-combine-upright: all`, `text-emphasis`, `line-break: strict`, `hanging-punctuation: allow-end`）および IVS 文字（`葛\u{E0100}飾区`, `葛\u{E0101}城市`, `渡邉\u{E0100}`）の完全保持を検証する。
4. **`soraneDocs` 互換 & ギャップ追跡ゲート**: `03-soranedocs-compat.md` の互換動作と、`04-soranedocs-gaps.md` のセキュリティブロック解消（`tracked_gaps: []`）を検証する。
5. **PDF テキスト抽出・IVS 復元・幾何監査ゲート（`crates/sorane-typeset/tests/phase12_audit_and_gate5.rs`）**: `hayro_syntax` を用いた Pure Rust PDF テキスト抽出により、縦書き `/ToUnicode` CMap・`/ActualText` 経由の IVS 復元、本文/図表の重なりゼロ・余白はみ出しゼロ・`.notdef` ゼロ、および `hayro` ラスタライズ検証を実施する。

## Phase 1〜5 ロードマップ要約

| Phase | 目標 | 主な完了条件 |
| --- | --- | --- |
| **Phase 0（完了対象）** | 仕様凍結 & Conformance 基盤 | 本仕様書、`manifest.json`、フィクスチャ 01–05、`typesetting_conformance.rs` が全通過 |
| **Phase 1** | Parse / Cascade / 論理 Box Tree + ギャップ解消 | `@page`/GCPM パーサ、論理軸正規化、`04-soranedocs-gaps.md` の主要ギャップ解消（Tier 1・2・3 完了） |
| **Phase 2** | 横書き Fragmentation MVP | Block/Inline/List/画像/SVG のページ分割、柱・ノンブル、`krilla` PDF/UA-1 出力（`01` 通過） |
| **Phase 3** | 表分割・脚注・多パス収束 | `thead` 繰り返し、`float: footnote` 動的版面縮小、`target-counter()`/`leader()` 収束、局所 `taffy` 委譲 |
| **Phase 4** | 縦書き・日本語組版コア | `vertical-rl`、UAX #50、`harfrust` 縦書きシェーピング、ルビ・縦中横・圏点・JLREQ 禁則・IVS（`02` 通過） |
| **Phase 5** | 商業出版・WebPub 仕上げ | Page Floats、Multi-column ページ跨ぎ、`bleed`/`marks`、CMYK/特色、PDF/A・PDF/X、`05-webpub-multi` 連結出力 |

## 実装ステータス（`crates/sorane-typeset`）

本仕様に基づく Pure Rust 組版エンジンは [`sorane-dev/typeset`](https://github.com/sorane-dev/typeset/blob/main/crates/sorane-typeset/README.md)（`MIT OR Apache-2.0`）として実装済みである。

- **Phase 1–5（PR #55）**: HTML5/CSS Paged Media パース・論理 Box Tree、横書き/縦書き Fragmentation、テーブル繰り返し `thead`、動的脚注領域、`taffy` Flex/Grid、多パス収束、`bleed`/`marks`、CMYK/特色、`PDF/A-2b` / `PDF/UA-1`、WebPub 連結出力
- **モジュール分割・視覚仕上げ（PR #56）**: `layout/` 6 モジュール分割、`BoldItalic`、`text-decoration`、インラインチップ、両端揃え、コンテンツ駆動テーブル幅、PNG/JPEG/WebP アスペクト比維持
- **CLI & WASM 配布（PR #57–#58）**: 単体 CLI `sorane-typeset`（`--features cli`）、`wasm32-unknown-unknown` バインディング（`full` / `compact`）、`@sorane/typeset` JS/TS ラッパー、ネイティブ/WASM バイト一致 CI
- **表現力・フォント・シンタックスハイライト（PR #59–#60）**: `var()`、`border-radius`、片側アクセントボーダー、`line-height`/`text-indent`/`letter-spacing`、名前付きフォントファミリー、インライン `@font-face`、`<pre><code>` `.hl-*` ハイライト保持
- **ページ跨ぎ装飾・サイズ制御・厳密な `avoid`（PR #61）**: `box-decoration-break`、横/縦書きコンテナフレームスタック、`width`/`max-width`/`margin: auto` 中央揃え、スナップショット＆リトライ方式の `break-inside: avoid`
- **Pure Rust MathML 2D 組版（PR #62）**: `<mfrac>`, `<msup>`, `<msub>`, `<msubsup>`, `<mmultiscripts>`, `<msqrt>`, `<mroot>`, `<munder>`, `<mover>`, `<munderover>`, `<mtable>`, 伸縮ベクター括弧、大型演算子中央揃え、Plane-1 フォールバック
- **縦書き JLREQ 深化・`sorane-preview` PDF 出力連携・ドキュメント整備（PR #63）**: 連続約物詰め（JLREQ §3.1.4）、和欧間アキ（§3.2.2）、ルビ `space-around`/`space-between`、縦組み両端揃え、`sorane-preview` `/export.pdf` 連携、[`sorane-typeset` README](https://github.com/sorane-dev/typeset/blob/main/crates/sorane-typeset/README.md) 整備
- **リリース同梱・WASM サイズ予算・クロス OS `--auto-fonts`（PR #65）**: 配布アーカイブへの `sorane-typeset` 同梱、`@sorane/typeset` WASM サイズ予算ゲート、macOS/Windows フォント候補追加
- **Gate 5 PDF テキスト抽出/IVS 復元監査・実文書ドッグフーディング修正・残存 `soraneDocs` ギャップ解消（PR #67）**: `taffy` Flex/Grid 内の置換画像・MathML サイズ計測＆重なり解消、`:::finding-summary` / `:::ioc` / `:::timeline` および `::: bibliography <locale>` 対応、Pure Rust `/ToUnicode`・`/ActualText` 抽出による Gate 5 検証スイート（`phase12_audit_and_gate5.rs`）追加
- **OpenType `MATH` v1.0 対応・`math/` 分割（PR #70）**: `math.rs` を 5 モジュール（`mod`, `opentype`, `parse`, `operators`, `layout`）へ分割し、`skrifa` 経由の Pure Rust OpenType `MATH` v1.0 テーブルパーサ（`MathConstants`, `italicsCorrection`, `topAccentAttachment`, `MathVariants`）と検証スイート（`phase13_opentype_math.rs`）を追加
- **モジュール分割・JLREQ §3.1.5/§3.3・GCPM `running()`・一般 CSS Counters（PR #71）**: `style.rs`（`style/{mod,types,cascade,page}.rs`）および `layout/horizontal.rs`（`layout/horizontal/{mod,inline_collect,replaced}.rs`）のモジュール分割、行頭始め括弧半角起こし（JLREQ §3.1.5 / 縦・横）、熟語ルビはみ出し制御（JLREQ §3.3）、`position: running(<ident>)` + `content: element(<ident> [, policy])`、`string()` ポリシー（`first` / `start` / `last` / `first-except`）、スコープ付き CSS Counters（`counter-reset` / `counter-set` / `counter-increment` / `counter()` / `counters()` / カウンタスタイル、`phase14_jlreq_gcpm_counters.rs`）を実装
- **フロントマター組版キー・表紙・ぶら下げインデント対応**: `font` / `font_family` / `east_asian_font` / `font_size` / `page_grid` / `page_line_pitch` / `indent_paragraphs` / `hanging_indent` / `cover`（`@page cover`） / `design_system`（`gov` / `academic` / `book` / `common` プリセット）を `StandaloneOptions`（`apply_metadata` / `from_metadata`）と `sorane-typeset` CLI に配線し、`sorane-typeset` で横・縦両方の負の `text-indent`（ぶら下げインデント）に対応
