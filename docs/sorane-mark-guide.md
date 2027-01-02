---
title: soraneMark 記法完全ガイド
description: CommonMark/GFM 基盤から日本語組版、エディション制御、全169種（別名込み239種）のフェンスブロック、意味構造 IR・依存グラフ・検証・差分、AI-Ready 出力、Lint プロファイルまで網羅した soraneMark 記法リファレンス。
lang: ja
section: Guides
---

# soraneMark 記法完全ガイド

[README](../README.md) に戻る / 英語版リファレンス: [Canonical soraneMark v2 Reference](canonical-v2-reference.md) ・ [Syntax Quick Reference](syntax-reference.md) ・ [Editions and Publication](editions-and-publication.md) ・ [Diagrams and Fences](diagrams-and-fences.md) ・ [Themes and WebAssembly](themes-and-wasm.md) ・ [CLI, LSP, Preview, and Testing](tooling-cli-lsp-preview.md) ・ [Japanese Official XML (`sorane-xml`)](https://github.com/sorane-dev/xml/blob/main/docs/gov-xml-guide.md)

`soraneMark`（クレート名 `sorane-mark` / ライブラリ名 `sorane_mark`）は、CommonMark 0.31.2 および GFM を土台に、日本語組版・単一ソース出版制御・相互参照と学術引用・純粋 Rust 製の図表および機械可読仕様プレビュー・AI 向け構造化出力・品質 Lint を統合した Markdown 処理系です。ネイティブ Rust / CLI / LSP / ライブプレビュー / WebAssembly の全ターゲットで同一のパース規約と出力契約を共有します。

:::toc

## 1. 基本設計と CommonMark / GFM 基盤

### 1.1 オフライン決定論と安全性モデル

- **ネットワーク・外部プロセス非依存**: Markdown の変換、図表描画、リンクカード生成、標準 Lint はすべてメモリ内の文字列に対して純粋 Rust で実行され、外部コマンド起動や HTTP 取得を行いません（任意の `typst preview` 機能のみホスト明示設定のフォントディレクトリ参照を許可します）。
- **XSS・生 HTML サニタイズ**: 許可された 1 行インライン `<kbd>Key</kbd>` およびテーブル結合用の特定コメントを除き、生 HTML タグは原則エスケープされたテキストとして安全に表示されます。
- **危険 URI スキーム除去**: リンクや画像、`akoma-ntoso`・`a2a-card`・`mcp-tools`・`aibom` 等の仕様参照に含まれる `javascript:`・`vbscript:`・`data:` スキームはレンダリング時に除去または高重大度の監査指摘として報告されます。
- **入力エンコーディングと改行**: UTF-8（先頭 BOM 許容）および LF / CRLF の両方を正規に扱い、すべての診断・Lint スパンは元の入力ファイルに対する正確な 1 始まりの行番号・列番号・UTF-8 バイトオフセットへ逆写像されます。

### 1.2 見出し ID 生成規則と明示ラベル

見出し ID は既定の `sites` プロファイルと、技術文書向けの `docs` プロファイルの 2 種類を `RenderOptions.heading_ids`（設定ファイル `[options] heading_ids` / テスト設定）で切り替えられます。

| 見出し列 | `sites`（既定） | `docs` | 補足 |
| --- | --- | --- | --- |
| 同一見出し `受付` の 3 回出現 | `受付`, `受付-2`, `受付-3` | `受付`, `受付-1`, `受付-2` | 重複サフィックス規則が異なる |
| `A - B` | `a-b` | `a---b` | スペースのハイフン変換の違い |
| `Über Cafe` | `ber-cafe` | `über-cafe` | `docs` は Unicode 文字を保持 |

いずれのプロファイルでも、以下の明示的ラベルが自動生成 ID より優先されます（MyST の `(label)=` は `dialect: myst` または `sorane-render migrate` で変換できます）。

```markdown
## 申請手続の流れ {#apply-flow}

### 審査基準の確認 {#review-gate}
```

### 1.3 目次 `:::toc`・GFM テーブル拡張・定義リスト

- **目次埋め込み**: 段落単独行として `:::toc`（または `::: toc`、任意の `depth=1..=6`）を記述すると、文書内の見出し ID へリンクする目次を生成します（マーカーより後に出現する見出しも含まれます）。`[TOC]` は `dialect: vfm` / `auto` で変換可能です。
- **水平結合・垂直結合・セル内ネストテーブル**: GFM パイプテーブルのヘッダ・データセル末尾に HTML コメントマーカーを記述することで、列結合・行結合・セル内入れ子テーブル（最大 8 階層）を表現できます。被結合セルは空にしておきます。

```markdown
| 項目 <!-- colspan:2 --> | | 備考 <!-- vmerge:start --> |
| --- | --- | --- |
| 区分 A | 区分 B | 共通注記 |
| 値 1 | 値 2 <!-- nested-table: 内訳 \| 件数<br>新規 \| 12<br>更新 \| 4 --> | <!-- vmerge:continue --> |
```

- **定義リスト (`<dl>`)**: 用語行の直後に `:   定義`（コロン直後に 1〜4 個の空白またはタブ）を続けると `<dl class="sorane-dl">` として出力されます。複数用語・複数定義・インデントされた継続段落やコードブロックにも対応し、`:::` コンテナ開始行と誤認識しない設計です。
- **GFM 基本拡張**: パイプテーブル（列揃え指定含む）、タスクリスト (`- [x]`)、打ち消し線 (`~~text~~`)、名前付き脚注 (`[^id]` / `[^id]: 説明`) と戻りリンクをサポートします。

## 2. フロントマター・メタデータ・変数展開

### 2.1 YAML と TOML の厳格ルール

ドキュメント先頭に `---` … `---`（または `...` 終端）を置くと YAML マッピング、`+++` … `+++` を置くと TOML テーブルとして解釈されます。単独の `parse_metadata` API も同一規則を適用します。

- **YAML 規約**: 厳格なインデントと YAML 1.2 Core ブーリアン規約を採用します（`yes` / `no` / `on` / `off` は真偽値ではなく文字列として保持）。単一ドキュメントかつ単一マッピングのみ許可され、重複キー、エイリアス (`*ref`)、マージキー (`<<`)、カスタムタグはセキュリティおよび決定論のため拒否されます。
- **TOML 規約**: TOML 日時型は JSON 互換の文字列表現に正規化され、非有限浮動小数点（`NaN` / `inf`）はエラーとなります。
- **文字列値の扱い**: TOML の複数行文字列リテラル内に出現する見かけの区切り文字はその文字列値の一部として扱われます。

### 2.2 主要メタデータキー一覧

| キー名 | 用途 | 例 |
| --- | --- | --- |
| `title` | スタンドアロン HTML タイトルおよび `llms.txt` エントリ題名 | `title: システム設計仕様書` |
| `subtitle` | 扉ページおよび Typst タイトルブロックの副題 | `subtitle: 2027 年版` |
| `author` | 著者メタデータ（`<meta name="author">` / 扉 / Typst） | `author: soraneMark Team` |
| `date` | 発行日（`dcterms.issued` / 扉 / Typst、`issued` 別名可） | `date: "2027-01-02"` |
| `description` | `llms.txt` / `AiMarkdownDocument` 用の短い説明文 | `description: 公開 API とデータ連携規約` |
| `lang` | 相互参照ラベル言語 (`ja` / `en`)・スタンドアロン `<html lang>`・`gov-accessible` 検査対象 | `lang: ja` |
| `audience` | 公開エディション選択 (`external` 既定 / `internal` / `社外` / `公開` / `社内`) | `audience: internal` |
| `manual_profile` | マニュアル対象選択 (`student` 既定 / `instructor`) | `manual_profile: instructor` |
| `targets` | 単一ソース配信ターゲット配列（例: `["doc", "rag"]`） | `targets: ["doc", "slides"]` |
| `vars` | 本文やフェンス内で展開される 1 行変数マップ | `vars: { release: "2.0.0" }` |
| `citation_style` | インライン学術引用の書式 (`ieee` 既定 / `apa` / `sist02` / ホスト CSL キー) | `citation_style: apa` |
| `csl` | ホスト供給のカスタム CSL XML スタイルシートキー (`RenderOptions.csl_styles`) | `csl: custom.csl` |
| `bibliography_sort` | 参考文献の並び順 (`citation-order` 既定 / `author`) | `bibliography_sort: author` |
| `bibliography` | ホスト供給の外部参考文献キー (`.bib` / `.bibtex` / `.json`) | `bibliography: library.bib` |
| `math_macros` | 文書共通の LaTeX 数式マクロ定義（最大 128 件） | `math_macros: { R: "\\mathbb{R}" }` |
| `crossref_numbering` | 相互参照番号の採番スコープ (`document` 既定 / `chapter`: `# H1` ごとにリセット) | `crossref_numbering: chapter` |
| `hard_line_breaks` | 段落内のソフト改行を `<br />` に変換 | `hard_line_breaks: true` |
| `prepress` / `bleed` / `marks` | `@page` の裁ち落とし・トンボおよび `sorane-typeset` プリプレス情報 | `bleed: 3mm` |
| `section` | `llms.txt` インデックス出力時の明示セクション分類 | `section: API Reference` |
| `llms_optional` | `llms.txt` で `## Optional` セクションへ分類するか (`optional` 別名可) | `llms_optional: true` |
| `status` | MADR 設計決定レコードの状態宣言（`madr` Lint プロファイル） | `status: accepted` |
| `x-ibis-blocks` | 明示タイトルを持たない正規コールアウトの既定タイトル・トーンの上書き | `x-ibis-blocks: ...` |
| `dialect` | 外部・旧 v1 方言トランスレータ選択（既定 `canonical` / `auto` / `legacy-v1` / `vfm` / `zenn` / `myst` / `obsidian` / `aozora` / `gfm-alerts`） | `dialect: auto` |

### 2.3 フロントマター変数展開 (`vars`)

`vars` に定義した単一行の文字列・数値・真偽値は、本文だけでなくフェンスコードブロック内部でも `{{vars.キー}}` または短縮形 `{{キー}}` として展開されます。

```markdown
---
vars:
  product: soraneMark
  api:
    version: "v2"
---

`{{vars.product}}` は API `{{api.version}}` に準拠します。エスケープ表記 `\{{vars.product}}` は展開されません。
```

未知のキーおよび先頭に `\` を付けた表記はリテラルのまま残ります。変数は 1 パスのみ展開され、展開後のテキストに対して改めて公開範囲制限 (`audience`) が再検査されます。展開増分が 1 MiB を超える場合は安全性のためエラーになります。

## 3. エディション制御・単一ソース出版・校閲

### 3.1 公開範囲 (`audience`) とマニュアル種別 (`manual_profile`)

公開用ビルドではフロントマター改ざんを防ぐため、ホスト側の `RenderOptions`（または `--options public.json`）で `audience: "external"` と `manual_profile: "student"` を明示固定することを推奨します。ホスト未指定時のみフロントマター値を参照し、双方省略時は `external` / `student` となります。

| 記法 | `external` / `student`（公開版） | `internal` / `instructor`（内部版） |
| --- | --- | --- |
| `:::internal-only` … `:::` | セクションごと除外 | 本文を含める |
| `:::redacted` … `:::` / `[redacted: 秘匿語]` | `[REDACTED]` に置換 | 本文または語句を表示 |
| `:::answer` … `:::` | `[ 解答欄 ]` に置換 | 解答内容を表示 |
| `:::instructor-only` … `:::` | セクションごと除外 | 本文を含める |

コードブロックを秘密にしたい場合は `:::internal-only` コンテナでフェンス全体を抱えてください。エディション選別は目次抽出・見出し収集・フェンス一覧抽出・分割 Wasm モジュール要求よりも前に実行されるため、非公開見出しや非公開ブロックが目次や RAG チャンクへ漏洩しません。

### 3.2 ターゲット選別・プレゼン資料フィルタ・インクルード

単一ソース原稿を複数の出力形態へ出し分けるため、以下のブロックコンテナとインクルード構文を利用できます。

- **汎用ターゲット選別**: `:::only TARGET1,TARGET2`（指定ターゲットのいずれかが有効なときのみ出力）および `:::exclude TARGET1,TARGET2`（該当ターゲット有効時は除外）。`RenderOptions.targets`・CLI `--target`・Web コンポーネント `targets` 属性・フロントマター `targets:` で有効ターゲットを渡します。
- **用途別ショートハンド**: `:::slide-only`（`slides` ターゲット時のみ）、`:::summary-only`（`summary` 時のみ）、`:::rag-only`（`rag` 時のみ）。
- **配布資料・講演メモ分離**: `:::handout` / `:::doc-only` は通常レンダリングで残し、`:::notes` / `:::speaker-notes` は標準出力から除外します（`RenderOptions.preserve_speaker_notes = true` 時のみ保持）。
- **スニペット読み込み (`include`)**: ブロック形式 `:::include snippets/common.md` およびインライン形式 `{{include:snippets/common.md}}` は、解析前にホストの `RenderOptions.includes`（CLI `--include-dir DIR` または `sorane-mark.toml` の `include_dir`）からスニペットを展開します。インクルード側のフロントマターは自動除去され、再帰深度・循環・バイト数が安全に上限管理されます。

```markdown
:::only doc,web
この段落は Web ドキュメントおよび通常文書に含まれます。
:::

:::exclude rag
AI 検索インデックスには含めない補足装飾です。
:::

:::include snippets/notice.md
```

### 3.3 校閲マークアップ (CriticMarkup)

挿入・削除・置換・コメント・強調の 5 種類の CriticMarkup を、ホスト専用の `RenderOptions.critic_markup` オプション（`accept` 既定 / `reject` / `review` / `preserve`）で一括反映できます。セキュリティ上、フロントマターから `review` モードを有効にすることはできません。

| 記法 | `accept`（既定） | `reject` | `review` |
| --- | --- | --- | --- |
| `{++担当: 追記内容++}` | 追記内容 | 削除（非表示） | 著者注釈付き挿入表示 |
| `{--削除された文--}` | 削除（非表示） | 削除された文 | 削除取り消し表示 |
| `{~~旧表記~>新表記~~}` | 新表記 | 旧表記 | 旧表記と新表記の両方を校閲表示 |
| `{>>レビュアー: 要確認<<}` | 削除（非表示） | 削除（非表示） | 著者名付きコメント表示 |
| `{==強調対象==}` | 強調対象 | 強調対象 | ハイライト表示 |

コードスパン・コードブロック・数式内は変更されず、時刻の `10:30` 等が著者区切りと誤認されることもありません。見出しやリンク先などの構造位置に CriticMarkup があり `review` モードで構造を維持できない場合は、`review_source` 診断を伴い安全なソースレビュー表示へフォールバックします。

## 4. 日本語組版・インライン記法・数式・相互参照・学術引用

### 4.1 日本語組版拡張（ルビ・傍点・縦中横・装飾・キーボード）

| 機能 | 記法例 | HTML 出力・クラス仕様 |
| --- | --- | --- |
| ルビ（正規記法） | `{申請\|しんせい}` / `{親\|上\|下}` | `<ruby>申請<rt>しんせい</rt></ruby>`（両面ルビ `<rtc>` 対応。青空文庫 `漢字《かんじ》` / `｜親《よみ》` は `dialect: aozora`） |
| 傍点（圏点） | `[重要語]{.em}` | `<span class="sorane-emphasis">重要語</span>` (`text-emphasis: filled dot`。`《《重要語》》` は `dialect: aozora`) |
| 縦中横 | `[25]{.tcy}` | `<span class="sorane-tcy">25</span>` (`text-combine-upright: all`) |
| 割注・漢文・体裁装飾 | `[注記]{.warichu}`, `[レ]{.kaeriten}`, `[ク]{.okurigana}`, `[―]{.tateten}`, `[保持]{.nobr}`, `[123]{.horizontal}`, `[SC]{.smallcaps}`, `[頭]{.dropcap}` | それぞれ `.sorane-warichu`（縦組 `sorane-typeset` で二行割注）等の専用 `<span>` を出力 |
| 汎用安全スパン | `[語句]{#id .cls1 .cls2}` | 厳格な `#id` / `.class` 許可リストのみ通過（`on*`, `style`, 引用符を拒否） |
| ハイライト・下線 | `==注目語==` ・ `++追記線++` | `<mark>` / `<ins>` または専用インライン装飾 |
| 上付き・下付き | `m^2^` ・ `H~2~O` | `<sup>2</sup>` / `<sub>2</sub>`（`~~打消~~` は打消線として維持） |
| キーボード表記 | `<kbd>Ctrl</kbd>+<kbd>S</kbd>` | 安全にエスケープされた `[Ctrl]+[S]` キーキャップ表現 |
| インライン脚注・傍注・索引 | `本文^[注釈]`（`\^[` で回避）, `[傍注]{.sidenote}`, `[語]{.index sub="副" sort="よみ"}` | 名前付き脚注ストリーム（`[^en-*]` 文末注 / `[^sn-*]` 傍注 / `[^norm-*]` / `[^ed-*]`）および `:::index` と連動 |

### 4.2 数式 (MathML) と図表ラベル・相互参照

- **数式レンダリング**: インライン `$E=mc^2$`、ディスプレイ `$$a^2 + b^2 = c^2$$`（ラベル `{#eq:id}` 付き可）、およびフェンス `math` / `latex` / `tex`（正規ディレクティブ `:::math` の `:label: eq:...` 含む）を `math-core` によりネイティブ MathML へ変換します。文書共通の `math_macros`（最大 128 件）に対応し、不正な数式はソースを安全に表示して `invalid_math` 診断を出します。
- **相互参照と自動採番**: 段落末尾または見出しに `{#fig:arch}`・`{#tbl:rates}`・`{#eq:mass}`・`{#sec:intro}` 等のプレフィックス付きラベル（対応接頭辞: `fig:`, `tbl:`, `eq:`, `sec:`, `lst:`, `algo:`, `def:`, `ex:`, `thm:`, `lem:`, `prop:`, `cor:`）を付与すると種別ごとの連番が付与され、本文中の `@fig:arch` 等から前方参照も含めて自動リンクされます。`crossref_numbering: chapter` で `# H1` ごとに採番リセットできます。出力ラベル言語はフロントマター `lang: ja` / `lang: en` で明示するか、省略時は選択本文中の仮名・漢字有無から自動判定します。
- **ポリシー ID 参照**: 後述の `policy` / `policy-list` フェンスで定義したポリシーは `@policy:POL-01` 構文で同一ファイルおよびワークスペース横断で参照できます。
- **型付きエンティティ相互参照 (`[[prefix:id]]`)**: `[[law:art-1]]`・`[[req:REQ-01]]`・`[[ctrl:CTRL-01]]`・`[[op:createOrder]]`・`[[wf:checkout]]`・`[[rule:authz.allow]]`・`[[decision:fee-table]]`・`[[screen:FORM-01]]`・`[[dataset:DS-01]]`・`[[threat:THREAT-01]]`・`[[ref:ocds-001]]` 形式で、`:::requirement` や各種仕様ブロックの決定論的アンカーへリンクし、ワークスペース Lint・依存グラフ・LSP 補完/定義ジャンプ/リネームと連動します。

### 4.3 用語リンク・学術引用（および外部方言トランスレータ）

- **用語集リンク**: `[[term:receipt]]` や表示名上書き付きの `[[term:receipt|受付確認票]]` は `RenderOptions.glossary` と照合され、未登録用語には `unknown_term` 診断が出ます。
- **学術引用と参考文献**: `[@knuth1984, p. 99; @guide]`、接頭辞・著者省略 `[see -@knuth1984]`、本文中引用 `@knuth1984`、および `{{cite:Tanaka:1041#12–15}}` を本文に書くと、文書内の `bib` / `bibtex` / `csl-json` フェンスまたはホスト供給の `RenderOptions.bibliographies`（フロントマター `bibliography: refs.bib` 指定）から解決し、番号付き参考文献リストを生成します。リスト配置は末尾自動挿入のほか `:::bibliography`（または `::: bibliography`）で任意位置へ配置可能です。引用スタイルは `citation_style: ieee`（既定）・`apa`・`sist02` またはカスタム `csl` キー、並び順は `bibliography_sort: citation-order`（既定）・`author` を選択できます。
- **外部・旧 v1 方言の移行 (`dialect`)**: 青空文庫ルビ・傍点、Zenn コールアウト別名、MyST ディレクティブ／ラベル／`{ref}` ロール、GitHub/Obsidian `> [!NOTE]` アラート、Obsidian Wiki リンク／埋め込み、`[TOC]`、`[[bibliography]]` 等の旧記法はコアパーサから分離されました。利用時は `RenderOptions.dialect`、フロントマター `dialect:`、または CLI `--dialect`（`canonical` / `auto` / `legacy-v1` / `vfm` / `zenn` / `myst` / `obsidian` / `aozora` / `gfm-alerts`）を明示指定するか、`sorane-render migrate --from auto --in-place` で正規 v2 記法へ変換してください。

## 5. コールアウト・レイアウトコンテナ・コードブロック拡張

### 5.1 正規コールアウト (`:::note`, `:::tip`, `:::important`, `:::warning`, `:::caution`, `:::details`)

```markdown
:::warning+[メンテナンス窓口の注意]
コールアウト名直後の `+` で初期展開、`-` で初期折りたたみ状態（`<details>`）を指定できます。
:::

::::details 折りたたみ解説（ネスト時はコロン数を増やす）
:::tip[構成のヒント]
明示タイトル内のインライン Markdown / CriticMarkup / `<kbd>` も解析・診断対象になります。`:::caution` は `caution` トーンを保持します。
:::
::::
```

旧 v1 / 外部方言（`> [!WARNING]+`、`:::message`、`:::info`、`:::danger`、```` ```{figure} ````、`:::{note}`、`(label)=`、`` {ref}`...` ``）は `sorane_mark::dialect`（`--dialect` / `sorane-render migrate`）で正規 v2 構文へ変換されます。

### 5.2 レイアウトコンテナ (`tabs`, `steps`, `columns`, `cards`, `lead`, `center`, `align`)

JavaScript なしで動作し、印刷用 CSS（`@media print`）にも最適化されたレイアウトコンテナを利用できます。

```markdown
::::columns cols=2 ratio=2:1 align=start
:::column
### 手順解説
:::steps 導入手順
1. 設定ファイルを作成する
2. `sorane-render --lint` を実行する
:::
:::
:::columnbreak
:::cards 1
:::card[要点]
`:::tabs` と `:::tab[タブ名] active` を使うとラジオボタン式のゼロ JS タブ UI を構築できます。
:::
:::
::::

:::lead
リード段落コンテナは導入文のタイポグラフィを強調します。
:::

:::align center
中央寄せ（`left` / `center` / `right`、`:::center` 短縮あり）はインライン `style` 属性を出さず CSP 安全に配置します。
:::
```

CSS Paged Media（Vivliostyle など）および Typst 出力向けには、単一行の `:::pagebreak`（`right` / `recto`、`left` / `verso` 指定可）と名前付きページコンテナ `:::page`（`landscape`、`portrait`、`wide`、`cover`、`colophon`）も利用できます。`cover` と `colophon` には `role="doc-cover"` / `role="doc-colophon"` が付与され、AI-Ready Markdown 出力ではページ制御ラッパーのみ自動的に省略されます。

さらに、正規 v2 では以下の出版・学術・セキュリティ向けディレクティブも利用できます。

- **セクション切替 (`:::section`)**: 文書途中で `@page` 用紙サイズ・向き・余白・段数を切り替えます（`break=next-page|odd-page|even-page|continuous|next-column`、`:::section end` で終了）。
- **書籍区分 (`:::frontmatter` / `:::mainmatter` / `:::appendix` / `:::backmatter`)**: `section[data-matter="..."]` および初出時の `data-matter-start="..."` を出力します。
- **学術環境 (`:::theorem` / `:::lemma` / `:::proposition` / `:::corollary` / `:::proof` / `:::epigraph`)**: 前方参照（`@thm:` / `@lem:` / `@prop:` / `@cor:`）、証明末尾 `.sorane-qed`、`<figure class="sorane-epigraph">` に対応します。
- **図・数式ディレクティブ (`:::figure` / `:::math`)**: `:::figure url` は `:float: top|bottom|block-start|block-end|snap-block` を、`:::math` は `:label: eq:...` を指定できます。
- **セキュリティ報告ブロック**: `:::finding-summary`、`:::ioc`、`:::timeline`。
- **段落属性**: `{#id align=left|center|right|justify|both|distribute}`（`text-align=` 別名可）で `<p id="..." class="sorane-align-...">` を出力します。

### 5.3 コードフェンス拡張属性とシンタックスハイライト

通常の言語コードブロックにはヘッダファイル名・行ハイライト・コピー安全な行番号ガターを指定でき、`RenderOptions.highlight_code = true` または CLI `--highlight` でゼロ依存シンタックスハイライトが有効になります。

````markdown
```rust{2,4-6} title="src/main.rs" linenos start=10
fn main() {
    let highlight_line_11 = true;
    // line 12
    let start_highlight = 13;
    let end_highlight = 15;
}
```
````

- **利用可能属性**: `title="..."` / `filename="..."`（ヘッダ表示）、`hl="2,4-6"` または言語名直後の `{2,4-6}`、行番号表示 `linenos` / `showLineNumbers` / `linenos=10` / `start=10`。

## 6. フェンスブロックの設計規約と共通属性

### 6.1 直接描画 vs オプトイン (`preview` / `diagram`) ポリシー

soraneMark はドキュメント内の既存コードサンプルを不用意に破壊しないため、フェンス言語を以下の 2 ポリシーに分けています。

- **直接描画（Bare Fence）**: `mermaid`・`chart`・`geojson`・`openapi`・`policy`・`sheet` などの専用 DSL や設計カタログブロックは言語名のみで変換されます。
- **オプトイン必須 (`preview` / `diagram`)**: `yaml`・`json`・`xml`・`regex`・`dockerfile`・`nginx`・`k8s`・`oscal`・`akoma-ntoso`・`openslo`・`cloudevents`・`a2a-card`・`mcp-tools`・`aibom` 等、通常のソースコード提示と区別したい言語は、インフォ文字列の最初の属性として `preview`（例: ```` ```oscal preview ````）または図化用の `diagram`（例: ```` ```openapi diagram ````）を付けたときだけ構造化レンダリングされます。未付与時は通常のコードブロックのまま維持されます。

### 6.2 共通制御属性一覧

| 属性 | 値と効果 | 主な対象 |
| --- | --- | --- |
| `layout=` | `table`（既定）/ `tree` / `source` / `json` / `diagram` / `svg` / `provision` | 各仕様・データプレビュー・可視化フェンス |
| `source=` | `full`（折りたたみ元ソースを末尾に追加）/ `none`（文法図の既定ソース開示を抑制） | ほとんどのフェンス・構造化プレビュー・ABNF/Regex |
| `title=` | `"任意のタイトル"`（自動生成タイトルの上書き） | 仕様プレビュー・構造化データ・カード |
| `alt=` | `"代替テキスト"`（生成 SVG / PNG のアクセシブル名・`gov-accessible` 検査対象） | 図表・地図・チャート・ビジュアルフェンス・`arazzo layout=diagram` |
| `caption=` | `"図キャプション"`（`<figcaption>` の表示） | 図表・マップ・タイムライン・モックアップ |
| `mask=` | `false`（自動マスクされた秘密値・環境変数・Secret 値を開発時に明示展開） | `tfplan`, `k8s`, `dockerfile`, `systemd`, `dotenv`, `har`, `http-exchange` 等 |

### 6.3 透明背景規約とライト・ダーク自動切替

生成される図表・チャート・地図・キャンバスおよび背景色未指定モックアップは既定で透過背景を持ち、`<theme auto>` / `render_with_theme_pair` 使用時はライト版・ダーク版画像が 1 枚ずつ異なる場合のみ自動的に `<picture><source media="(prefers-color-scheme: dark)" srcset="..."><img ...></picture>` へ統合されます。

## 7. フェンスブロック完全カタログ

soraneMark がレジストリに登録する全 169 種の正規フェンスエントリ（別名込み 239 言語名およびサブビュー）を 7 つのドメインカテゴリに分けて網羅します。各ブロック名の後ろの `(要 preview)` または `(diagram 指定可)` で起動ポリシーを区別しています。

### 7.1 図表・チャート・アーキテクチャ・トレース

- **汎用ダイアグラム・アーキテクチャ**: `mermaid`（Mermaid v13 全 34 種対応：フローチャート・シーケンス・ZenUML・クラス・状態・ER・要件・ユースケース・C4 / `c4-beta`・Swimlane・Event Modeling・JSON/YAML 図・埋め込み図・`layout: grid`・ラベル内数式・XY チャート・Sankey・Wardley・Cynefin・Ishikawa・Venn・Railroad 等）、`plantuml`（別名 `puml`、テーマ色追従・外部 `src=` と前処理はセキュリティ上拒否）、`dot`（別名 `graphviz`）、`d2`、`c4`、`bpmn`（別名 `bpmn-yaml`）、`structurizr`、`wavedrom`（タイミングチャート）、`dbml`、`protobuf`（別名 `proto`）、`graphql`（無印でクラス図、`graphql preview` で SDL/クエリ表）、`sql-ddl`（無印でテーブル仕様、`sql-ddl diagram` で ER 図）、`openapi`（`openapi diagram`）、`json-schema`（`json-schema diagram`）、`json`（`json diagram` は JSON マインドマップ/構造図）、`markdown`（別名 `md`、`markdown diagram` でアウトライン図）。
- **依存関係・テキスト構造図・バイナリ/ビット設計**: `cargo-metadata`、`go-mod-graph`、`package-lock`、`markdown-outline`、`json-mindmap`、`ascii-art`（別名 `aasvg`）、`ditaa`、`rfc-diagram`、`svgbob`、`tree`、`filetree`、`packet`（パケットフォーマット図、`bits=`/`msb=` 対応）、`bitfield`（レジスタ/ビットフィールド図）。
- **統計・計測・ビジネスチャート (`chart`)**: YAML または CSV 入力で `type:` により 20 種以上を描画します（`column`, `bar`, `line`, `area`, `pie`, `doughnut`, `radar`, `scatter`, `histogram`, `heatmap`, `boxplot`, `waterfall`, `funnel`, `sankey`, `treemap`, `sunburst`, `gauge`, `bullet`, `candlestick` / `ohlc`, `gantt`, `timeline`, `calendar`, `stat` / `kpi`, `chord`, `tree`, `graph`, `polar` / `radial-bar`, `parallel`, `theme-river` / `streamgraph`, `wordcloud`）。
- **分散トレース**: `otel-trace` `(要 preview)`（OTLP `resourceSpans` JSON または簡易スパン YAML/JSON、`service=`・`width=`・`layout=svg|tree|table|source`）、`trace-waterfall`（直接 SVG ウォーターフォール描画）。
- **インシデント報告**: `incident`（別名 `postmortem`）は `format=events|csv|jsonl` のイベントを時刻順に並べます。`layout=diagram table=true lang=ja` でシステム別の SVG と根拠付きの表を同じデータから出力できます。`stix`（要 `preview`）は STIX 2.1 バンドルの指標、観測データ、目撃情報（Sighting）、レポートの参照関係を表示します。[報告書サンプル](../examples/security-incident.md) · [公開前の検査手順](editions-and-publication.md#check-shared-incident-report-artifacts)。

````markdown
```chart alt="処理レイテンシ分布"
type: boxplot
title: 月次応答時間分布 (ms)
categories: ["1月", "2月", "3月"]
series:
  - API: [[12, 18, 24, 35, 62], [11, 16, 22, 31, 55], [10, 15, 20, 29, 48]]
```
````

### 7.2 地図・スケジュール・キャンバス・知識グラフ・文法・端末・テキスト

- **地図・ジオメトリ**: `geojson`、`topojson`（Web メルカトル静的地図、`role: "basemap"` 背景、`simplestyle-spec` 属性、`labels=false`, `legend=true`, `scale=true`, `north=true`, `attribution=` 対応）、`gpx` `(要 preview)`（ルート図および標高プロファイル `view=both|map|profile`）。
- **スケジュール・キャンバス・RDF/意味ウェブ**: `icalendar` `(要 preview)`（`from=YYYY-MM-DD to=YYYY-MM-DD`・`timezone=`・最大 512 反復展開・`PRIVATE`/`CONFIDENTIAL`/`CANCELLED` 除外）、`jsoncanvas`（`layout=svg|tree|table|source`、最大 256 ノード/512 エッジ）、`turtle`（別名 `ttl`、`(要 preview)`）、`ntriples` `(要 preview)`（RDF トリプル表のほか `view=skos lang=ja` で SKOS 語彙階層表、`view=shacl` で SHACL Core 制約表）。
- **正規表現・ABNF/EBNF/CDDL 文法図**: `abnf` `(要 preview)`（RFC 5234 / 7405、`rule=A,B` 選択、`layout=diagram|source`）、`ebnf` `(要 preview)`（ISO/IEC 14977・W3C EBNF 鉄道図、`rule=` 選択）、`cddl` `(要 preview)`（RFC 8610 CBOR スキーマ表・未定義/未使用ルール監査・`layout=diagram` 依存関係 SVG 図）、`regex` `(要 preview)`（名前付きグループ・先読み・後方参照・文字クラス対応）。
- **プロンプト・端末・差分・字幕・文献・組版**: `prompt`（コピー用定型プロンプト箱）、`ansi` `(要 preview)`（16/256/RGB エスケープ画面スナップショット、`cols=`/`rows=`/`meta=true`）、`asciicast` `(要 preview)`（v2/v3、`at=秒数`）、`diff`（別名 `patch`、`(要 preview)`、変更統計付き差分ビュー）、`vtt`（別名 `webvtt`、`(要 preview)`、`speaker=`・`ids=true`・`chapters=true`）、`srt` `(要 preview)`、`bibtex` `(要 preview)`、`csl-json` `(要 preview)`、`word-bibliography`（レガシー互換、通常は `--features legacy-word-bibliography` のみ）、`typst` `(要 preview)`（`--features typst-preview` 時のみ、純粋自己完結フラグメント描画）。

### 7.3 法令・行政データ・セマンティック Web

デジタル庁・米国・英国・EU などの機械可読な行政文書・法制データ標準に対応するブロック群です。

- **新旧対照表 (`amendment` / 別名 `law-diff`)**: YAML/JSON の改正前後条文から書記素単位の `<ins>` / `<del>` 差分を生成します。日本語本文は既定で改正案先頭 (`order=after-first`)、英語は現行規定先頭 (`order=before-first`) を選びます（`diff=false`, `layout=table|tree|source`）。
- **e-Gov 法令・構造化条文 (`egov-law` `(要 preview)` / `law-provision` `(要 preview)`)**: DTD 無効化 XML（e-Gov XML 標準）および YAML/JSON の編・章・条・項・号をぶら下げインデント組版（`layout=provision` 既定）および表・ツリーで表示します。`article=1,3-5` による範囲抽出が可能です。
- **国際標準立法 XML (`akoma-ntoso` / 別名 `akn` `(要 preview)`)**: OASIS Akoma Ntoso 3.0 XML の FRBRWork / FRBRExpression 書誌、`part` / `chapter` / `article`（英国法系の `section` / `subsection` も含む）・`paragraph` を構造化し、eId 重複・FRBR 欠落・危険 `<ref href>` を静的監査します（`article=` フィルタ対応）。
- **統計 CSV メタデータ (`csvw` `(要 preview)`)**: W3C CSV on the Web (`TableGroup` / 単一 `Table`) の列定義・`datatype`・`required`・`primaryKey`・`foreignKeys` を可視化し、制約の不整合を監査します（`table=` フィルタ対応）。
- **連動型オープンデータ (`json-ld` / 別名 `jsonld` `(要 preview)`)**: W3C JSON-LD 1.1 の `@context`・`@graph`・`@reverse`・言語マップ (`@language`) を展開し、コンテキスト未解決や循環を検査します（`type=`, `id=` フィルタ対応）。
- **データ辞書 (`table-schema` `(要 preview)`)**: Frictionless Table Schema の列・型・欠損値・主キー/外部キー仕様表を表示します。
- **行政手続・オープンデータ・プライバシー・調達 (`form-spec`・`dcat`・`dpia`・`ocds`)**:
  - `form-spec`（別名 `application-form`）: 申請フォームの項目・型・必須・制約・添付書類を可視化し、重複 ID・PII 項目の保存期間/根拠法令欠落・選択肢欠落を監査します。
  - `dcat`（別名 `dcat-ap`）: W3C DCAT / DCAT-AP データカタログと配布 URL を表・ツリー表示し、ライセンス/発行者/連絡先欠落や危険 URI を監査します。
  - `dpia`（別名 `pia`）: データ保護影響評価（DPIA/PIA）のデータ分類・リスク・統制を整理し、法的根拠欠落・高リスク対策欠落・要配慮情報の保存期間欠落を監査します。
  - `ocds`（別名 `open-contracting`）: Open Contracting Data Standard 1.1 のリリース・調達・落札・契約を監査し、OCID 欠落・随意契約理由欠落・未知の `awardID`・予定価格超過（>20%）を検出します。
  - `vpat`（別名 `acr`）: WCAG 2.1/2.2・JIS X 8341-3 向けアクセシビリティ適合性報告（VPAT/ACR）表と適合率サマリを生成し、レベル A/AA 不適合および備考欠落を監査します（`level=`, `status=`）。
- **多言語対訳テキスト (`bilingual` / 別名 `parallel-text`)**: 法令・条約・行政文書の左右対訳（既定 `layout=parallel`、`lang` 属性付き）および表・ツリー表示を提供し、訳文欠落・重複 ID・`untranslated`/`diverged`/`needs-review` 状態を監査します。

### 7.4 セキュリティ・コンプライアンス・SBOM・サプライチェーン

- **米国 NIST 準拠セキュリティ評価 (`oscal` `(要 preview)`)**: OSCAL 1.x JSON (`catalog`, `profile`, `component-definition`, `system-security-plan`, `assessment-results`, `plan-of-action-and-milestones`) 全 6 モデルを自動判別し、コントロール・実装ステータス・UUID 整合・POAM 期限を監査します（`kind=`, `status=` フィルタ）。
- **脆弱性情報交換・VEX・OSV (`csaf` / 別名 `csaf-vex` `(要 preview)` ・ `vex` `(要 preview)` ・ `osv` `(要 preview)`)**: OASIS CSAF 2.0 における `product_tree` 再帰解決・製品ステータス・CVSS v3/v2 スコア・正当化理由欠落監査、`vex preview` による OpenVEX JSON 表示、および `osv preview` による OSV Schema 脆弱性アドバイザリ（CVSS 自動計算・影響範囲・修正バージョン監査、`ecosystem=`, `package=`）を提供します。
- **SBOM (`cyclonedx` `(要 preview)` ・ `spdx` `(要 preview)`)**: CycloneDX 1.6/1.7 のソフトウェア・暗号資産 (CBOM)・依存関係グラフおよび SPDX 2.x の PURL・ファイル・関係性（`view=all|packages|files|relationships`）を表示します。
- **ビルド来歴・署名証明 (`slsa` / 別名 `in-toto` / `intoto` `(要 preview)`)**: in-toto Statement v1 / v0.1・DSSE エンベロープ（ペイロードを基底 Base64 デコードして検査、署名検証自体は行いません）・SLSA Provenance v1 / v0.2・SLSA VSA を解析し、ダイジェストやビルド主体・素材の一致と未保護秘密値を監査します（`subject=`）。
- **コード解析結果・検知ルール (`sarif` `(要 preview)` ・ `sigma` `(要 preview)`)**: SARIF 2.1.0 のツールドライバ・重大度集計・指摘・ルール一覧（`view=findings|rules|all`, `level=`, `rule=`）に加え、`sigma preview` で Sigma 検知ルールの `logsource`・`detection`・MITRE ATT&CK タグ抽出・未定義/未使用セレクション監査を行います。
- **PKI・証明書・デジタル ID・CBOR (`x509` / 別名 `pem` / `csr` `(要 preview)` ・ `sd-jwt` `(要 preview)` ・ `cose` / 別名 `cwt` `(要 preview)` ・ `did` / 別名 `did-doc` `(要 preview)` ・ `vc` / 別名 `verifiable-credential` `(要 preview)`)**: 純粋 Rust ASN.1 DER 解析による X.509 証明書・PKCS#10 CSR 検査（ML-DSA/ML-KEM/SLH-DSA PQC OID 認識、弱アルゴリズム・SAN 欠落監査、秘密鍵 PEM 自動赤字マスク `mask=false`）、RFC 9901 SD-JWT の SHA-256 選択的開示ダイジェスト突合・Key Binding JWT 検査、純粋 Rust CBOR デコーダによる COSE/CWT（RFC 9052 / RFC 8392・PQC アルゴリズム対応）検査、W3C DID Document の検証鍵・サービス監査（`method=`）、W3C Verifiable Credentials 1.1/2.0 の有効期間・失効・署名監査を提供します。
- **Web トークン・セキュリティポリシー (`jwt` `(要 preview)` ・ `jwks` `(要 preview)` ・ `csp` `(要 preview)` ・ `security-txt` / 別名 `security.txt` `(要 preview)`)**: コンパクト JWT（署名検証なし、UTC 時刻変換、`alg=none`/期限切れ警告、秘密情報自動赤字マスク `redact=`）、JWKS（秘密鍵パラメータ `d`/`p`/`q`/`k` 自動マスク）、Content Security Policy（`Report-Only`、`unsafe-inline`、欠落ディレクティブ監査 `directive=`）、および RFC 9116 `security.txt`（OpenPGP クリア署名認識・必須 `Contact`/`Expires`・HTTPS 監査）を提供します。
- **ポリシーコード（アクセス制御 DSL / クラウド IAM）**: `rego`（別名 `opa`、`(要 preview)`、OPA Rego `package`・`default`・ルール抽出・`default allow := false` 欠落と無条件 `allow := true` 監査）、`cedar` `(要 preview)`（AWS Cedar `permit`/`forbid` スコープ・`when`/`unless`・無制限 `permit` と重複 `@id` 監査）、`aws-iam`（別名 `iam-policy`、`(要 preview)`、AWS IAM / S3 / SCP ポリシーのステートメント表・最小権限ワイルドカード監査 `effect=`, `action=`）。
- **要求仕様コンテナ (`:::requirement`) と技術仕様ブロック**: `:::requirement{id=REQ-01 level=MUST basis=law:APPI-24 since=1.0 component=core profile=web}` のほか、`:::informative` / `:::normative` / `:::example` / `:::issue` / `:::algorithm` / `:::sidenote` / `:::index` / `:::list-of-{figures,tables,requirements,issues}` ディレクティブと、`algorithm`・`error-codes`（別名 `diagnostics`）・`limits`（別名 `security-budgets`）・`compat-matrix`（別名 `feature-matrix`）・`glyph-table`（別名 `ivs-map`、Unicode / IVS / MJ+ / GJ フォールバック文字仕様表および IVS 整合監査）フェンスを提供し、型付きリンク（`[[req:...]]`・`[[err:...]]`・`[[algo:...]]`・`[[issue:...]]`・`[[glyph:...]]`）や `standards` プロファイルの各種診断と連携します。

### 7.5 API・ワークフロー・イベント・信頼性・AI エージェント

- **OpenAPI / AsyncAPI / JSON Schema / GraphQL / Arazzo / Overlay / OpenRPC**:
  - `openapi`: 直接表/ツリー描画、または `openapi diagram` でスキーマクラス図。`operation=` / `tag=` で絞り込み、`$ref`（最大 16 ホップ）・`oneOf`/`anyOf`/`allOf` を展開します。
  - `openapi-overlay` `(要 preview)`: OpenAPI Overlay 1.0 の JSONPath `update`/`remove` アクション一覧と静的監査を表示します。
  - `openrpc` `(要 preview)`: OpenRPC 1.x の JSON-RPC メソッド・引数・返り値・エラー定義を一覧化し、重複名・予約 `rpc.` 接頭辞・スキーマ欠落を監査します（`method=`）。
  - `asyncapi`: カタログ形式、および `asyncapi preview` で AsyncAPI 3.0/3.1 のチャネル・操作・メッセージ詳細を表示します（`operation=`, `channel=`）。
  - `json-schema`: 直接プレビューまたは `json-schema diagram`。
  - `graphql` `(要 preview)`: SDL 型定義・実行オペレーションの一覧表（無印 `graphql` は図描画）。
  - `arazzo` `(要 preview)`: OpenAPI Arazzo 1.x の複数ステップ API ワークフロー（`sourceDescriptions`・入出力パラメータ・成功条件・未解決参照監査）を表示し、`layout=diagram` 指定時はテーマ色に追従した純粋 Rust SVG フロー図を生成します（`workflow=`, `alt=`, `caption=`）。
- **HTTP トレース (`har` `(要 preview)` ・ `http-exchange` `(要 preview)`)**: 通信ログ内の Authorization / Cookie / API キーを自動マスク（`mask=false` で解除、``source=full``、`method=`, `status=2xx`）。
- **SLO・分散イベント・AI エージェント相互運用**:
  - `openslo` `(要 preview)`: OpenSLO v1 マルチドキュメント YAML/JSON の `Service`・`SLI`・`SLO`・`AlertPolicy` を横断解析し、`indicatorRef`/`alertPolicies` の未解決参照と目標値 `(0.0, 1.0]` を監査します（`kind=`, `service=`）。
  - `cloudevents`（別名 `cloudevent`、`(要 preview)`）: CNCF CloudEvents 1.0 の単一オブジェクトおよびバッチ配列を解析し、`specversion`・属性・拡張属性命名規則・ID 重複・危険 URI を監査します（`type=`, `subject=` ※`source=` は元ソース表示 `source=full` と衝突するためフィルタ名には使われません）。
  - `a2a-card`（別名 `agent-card`、`(要 preview)`）: A2A エージェントカードのエンドポイント・`capabilities`・`securitySchemes`・`skills` を構造化し、カード内の生クレデンシャル埋め込みや安全でない URI を高重大度で指摘します（`skill=`）。
  - `mcp-tools`（別名 `mcp`、`(要 preview)`）: MCP サーバの `tools`（JSON Schema パラメータ・`readOnlyHint`/`destructiveHint` 等アノテーション抽出）・`resources`・`prompts` を可視化し、説明文欠落や危険リソース URI を監査します（`tool=`）。
  - `aibom`（別名 `ml-bom`、`(要 preview)`）: CycloneDX 1.6+ ML-BOM・SPDX 3.0 AI プロファイル・スタンドアロン Model Card を自動判別し、モデル・データセット・評価指標・技術的制約・倫理配慮を可視化し、PII 含むデータセットのガバナンス情報欠落や重複参照を監査します（`kind=all|model|dataset|metric`）。

````markdown
```arazzo preview layout=diagram alt="注文決済フロー" caption="Arazzo ワークフロー図"
arazzo: "1.0.1"
info:
  title: 注文決済ワークフロー
  version: "1.0.0"
sourceDescriptions:
  - name: shop
    url: https://example.org/openapi.yaml
workflows:
  - workflowId: checkout
    summary: カート確定から決済完了まで
    steps:
      - stepId: createOrder
        operationId: shop.createOrder
      - stepId: confirmPay
        operationId: shop.confirmPayment
```
````

### 7.6 インフラ・サーバ・運用・クロール・設定

- **IaC と Kubernetes**: `tfplan`（別名 `terraform-plan`、`(要 preview)`、変更アクション別集計・属性差分・`replace_paths`・機密値自動マスク `action=`, `noop=true`, `mask=`）、`k8s`（別名 `kubernetes`、`(要 preview)`、マルチドキュメント YAML/JSON/`List`、`Secret` マスク、`latest`/タグ未固定・`privileged`・`runAsUser=0`・制限欠落・ワイルドカード RBAC 監査・`layout=diagram` トポロジ SVG `kind=`, `namespace=`）。
- **ネットワーク・VPN・SSH・コンテナ・Linux・Web サーバ**: `dns`（別名 `zonefile`、`(要 preview)`、RFC 1035 / `$ORIGIN` / `$TTL` / `$INCLUDE` 拒否 / SPF ルックアップ上限・DMARC/DKIM/CNAME 競合監査）、`wireguard`（別名 `wg`、`(要 preview)`、`PrivateKey`/`PresharedKey` 自動マスク・`layout=diagram` トポロジ SVG）、`ssh-config` `(要 preview)`（`ForwardAgent`/`StrictHostKeyChecking`/旧暗号監査 `host=`）、`dockerfile`（別名 `containerfile`、`(要 preview)`、ヒアドキュメント対応・秘密環境変数マスク・`latest`/root/リモート `ADD`/`HEALTHCHECK` 監査 `stage=`）、`systemd`（別名 `systemd-unit`、`(要 preview)`、`Environment=` マスクおよびセキュリティ強化診断 `section=`）、`nginx` `(要 preview)`（`autoindex`・旧 `ssl_protocols`・`alias` トラバーサル・`add_header` 上書き監査 `server=`）。
- **Web クロール・CI/Compose・運用設定・計測**: `robots`（別名 `robots-txt`、`(要 preview)`、RFC 9309 `agent=`）、`sitemap` `(要 preview)`（`limit=1..500`, `host=`）、`github-actions` `(要 preview)`（`job=`, SHA 固定検査・`layout=diagram` ジョブ DAG）、`gitlab-ci` `(要 preview)`（`stage=`, `job=`, 秘密変数マスク・`layout=diagram` パイプライン DAG）、`docker-compose` `(要 preview)`（`service=`, 環境変数マスク・`layout=diagram` サービス依存図）、`cron`（別名 `crontab`、`(要 preview)`、`from=`, `count=1..10`, `seconds=true`）、`dotenv`（別名 `env`、`(要 preview)`、`prefix=`）、`ini` `(要 preview)`、`properties` `(要 preview)`、`prometheus` `(要 preview)`、`openmetrics` `(要 preview)`、`prom-rules`（別名 `prometheus-rules`、`(要 preview)`、`group=`, `severity=`）、`otel-collector` `(要 preview)`（`pipeline=`, `memory_limiter`/TLS 監査・`layout=diagram` パイプライン SVG）、`json-patch` `(要 preview)`（RFC 6902、`op=`）、`json-merge-patch` `(要 preview)`（RFC 7396）、`rss` `(要 preview)`（`limit=`, `category=`）、`atom` `(要 preview)`。

### 7.7 単一ソース設計書・ビジュアルシート・カタログ・構造化データ

- **ポリシーカタログとビジュアルシート**:
  - `policy`・`policy-list`: ポリシー項目リストを定義し、`@policy:ID` および `policy-refs` で参照整合性を検査します。
  - `sheet`（別名 `overview-sheet`, `policy-sheet`）: 概要や比較表をカード・グリッド・対比 (`SheetCompare`)・組み込みチャート・画像付きで組む複合ダッシュボード DSL です。
  - `era-timeline`（別名 `policy-timeline`）: 時代区分とマイルストーンを描く横軸タイムライン SVG。
  - `annotated-image`（別名 `callout-image`）: 画像上に番号付きコールアウトピンと注釈リストを重ねる注釈図。
- **要求仕様・設計・テーブル系**: `gherkin`、`decision-table`（注釈 `annotation`/`note`、純粋 Rust FEEL 静的重複/到達不能/隙間検査・インライン `test_cases:`・連携 `test-vectors`・CLI `--verify-decisions-json` 対応）、`dmn`、`traceability`（`status=` フィルタ、CLI `--check-traceability` 連携）、`sql-ddl`（`table=` / `sql-ddl diagram`）。
- **構造化標準カタログ 21 種（YAML/JSON 直接描画、`title=`, `layout=table|tree|source`, `source=full` 対応）**:
  `ui-spec`（別名 `screen-spec`）、`rev-history`（別名 `revision-history`）、`raci`、`slo`（別名 `sla`）、`stride`（別名 `threat-model`）、`adr`、`roadmap`（別名 `gantt`）、`incident`（別名 `postmortem`）、`api`（別名 `http`）、`arch`、`state-table`、`asyncapi`（汎用カタログ表、詳細メッセージ検査は `asyncapi preview` を使用）、`test-vectors`、`finding`（別名 `vuln`）、`fw-rule`（別名 `network-matrix`）、`iam-matrix`、`terms`（別名 `glossary`）、`references`（別名 `normative-refs`）、`itu-header`、`iana`、`conformance`（別名 `ics`, `pics`）。
- **コアメディア・ブラウザモック・構造化データ**:
  - 直接描画: `browser`（別名 `window`、HTML/CSS またはテキストの静的 PNG モックアップ、`browser html` 可）、`svg`（サニタイズ済み生 SVG）、`qr`（別名 `qrcode`、`size=64..1024`, `ec=L|M|Q|H`, `transparent=none|light|white|dark|black`）、`link`（別名 `url`、ローカル QR 付きリンクカード）、`csv`、`tsv`（別名 `tab`）。
  - 構造化データプレビュー `(要 preview)`: `json`（`json preview` で表/ツリー、`json diagram` で構造図）、`jsonl`（別名 `ndjson`）、`yaml`（別名 `yml`）、`toml`、`csv preview`、`tsv preview`、`xml`。1 MiB 入力上限・1,000 フィールド上限・32 階層上限・DTD 無効化の下で安全にプレビューします。

## 8. AI-Ready Markdown・`llms.txt`・RAG チャンキング

公開用エディション選別・変数展開・スニペット結合を経たうえで、人間向け HTML だけでなく大規模言語モデルおよび検索拡張生成 (RAG) 向けのクリーンな Markdown とインデックスを直接出力できます。

- **AI-Ready Markdown (`export_ai_markdown` / `--ai-markdown`)**:
  - 非公開ブロック（`:::internal-only` / `[redacted: ...]`）を確実に除外した後、本文先頭のフロントマターを除去し、`:::tabs` / `:::columns` / `:::cards` / `:::figure` / `:::math` などのレイアウト独自構文を標準的な見出し・段落・リストへ正規化します（`--keep-layout-containers` で維持可）。
  - 図表や各種仕様プレビューフェンス（`oscal`, `csaf`, `slsa`, `akoma-ntoso`, `csvw`, `json-ld`, `arazzo`, `openslo`, `cloudevents`, `a2a-card`, `mcp-tools`, `aibom`, `policy`, `sheet` 等）を LLM がトークン効率よく読める構造化プレーンテキストサマリーへ自動展開します（`--no-expand-fences` で無効化可）。
  - おおよそのトークン見積り `estimated_tokens`（ASCII/日本語混在対応）とタイトル・概要を算出します。
- **サイトディレクトリ (`--llms-txt` / `--llms-full-txt` / `--md-mirrors`)**:
  - `llmstxt.org` 規約に準拠した目次 `llms.txt` および全文結合ファイル `llms-full.txt` をディレクトリ単位で自動生成します。
  - `--standalone --md-mirrors` を `--out-dir` と組み合わせると、各 `.html` と同じパス構造で `.md` ミラーファイルを併設生成します。
- **HTTP コンテンツネゴシエーション (`sorane-preview`)**:
  - プレビューサーバへ `Accept: text/markdown` を送ると `Content-Type: text/markdown; charset=utf-8`、`X-Markdown-Tokens`、`Vary: Accept` ヘッダ付きで AI-Ready Markdown を返却します。
- **RAG チャンキング (`--chunks-json` / `--chunks-jsonl`)**:
  - 見出し階層 `heading_path` を維持しつつ、`--max-chunk-chars`, `--chunk-overlap`（文境界オーバーラップ）, `--max-heading-level`, `--attach-footnotes`, `--repeat-table-headers`, `--expand-fences` を指定してベクトル DB 向け JSON/JSONL チャンクを抽出できます。

```sh
# AI 向け正規化 Markdown と llms.txt をディレクトリ出力
sorane-render --no-config --ai-markdown examples/v05-machine-readable.md
sorane-render --no-config --llms-txt --site-title "Docs" --site-summary "Guide" docs/ > docs/llms.txt
sorane-render --standalone --md-mirrors --llms-txt --llms-full-txt --out-dir dist/ docs/
```

## 9. 品質 Lint・ドメインプロファイル・`sorane-mark.toml`・ツール連携

### 9.1 組み込み Lint ルールと 4 つのドメインプロファイル (`LintProfile`)

標準 Lint に加え、`--lint-profile <NAME>`・`sorane-mark.toml` の `[lint] profile = "..."`・LSP 設定 `settings.lint.profile`・Wasm `lint_json` の `"profile"` で、文書目的に応じた厳格チェックを有効化できます。プロファイル未指定時の挙動は従来と 100% 同一であり、個別の `[lint.rules]`（例: `"rule-id" = "off"`）は常にプロファイル既定値より優先されます。

| プロファイル名（短縮名） | 主用途 | 厳格化・有効化されるルールと既定重大度 |
| --- | --- | --- |
| `gov-accessible` (`gov`) | 行政文書・公開仕様のアクセシビリティ基準 (WCAG 等) | `missing-h1` (`error`), `multiple-h1` (`warning`), `missing-document-lang` (`warning`), `bare-url-link` (`warning`), `unlabeled-code-block` (`warning`), `normative-ambiguity` (`warning`), `redundant-image-alt` (`warning`), `non-descriptive-heading` (`warning`), 任意設定 `missing-table-caption`（既定 `off`）、さらに既存 `missing-image-alt`・`missing-diagram-alt`・`empty-link-text`・`generic-link-text`・`empty-table-header`・`heading-level-skip`・`broken-fragment-link` を `error` へ引き上げ |
| `agent-skill` (`skill`) | AI エージェント向けスキル指示書 (`SKILL.md`) | `skill-missing-front-matter` (`error`), `skill-missing-name` (`error`), `skill-missing-description` (`error`), `skill-excessive-length` (500 行超で `warning`), `skill-missing-heading` (`warning`), `draft-marker` (`warning`), および内部版でも `potential-secret` (`error`) を常時検査 |
| `madr` (`adr`) | アーキテクチャ決定記録 (MADR v3/v4) | `madr-missing-h1` (`error`), `madr-missing-status` (`error`), `madr-invalid-status` (`warning`: `proposed`/`accepted`/`rejected`/`deprecated`/`superseded` 外), `madr-missing-context` (`error`), `madr-missing-decision` (`error`), `madr-missing-consequences` (`warning`) |
| `standards` (`sdo`, `rfc`, `iso`) | 国際標準仕様書 (IETF RFC / ISO/IEC) | `abnf-undefined-rule`・`cddl-undefined-rule`・`iso10241-missing-definition`・`iso10241-circular-term` (`error`)、`rfc2119-boilerplate`・`iso-directives-verb`・`ui-spec-crossref`・`normative-ambiguity` (`warning`) |

```sh
# 行政文書アクセシビリティプロファイルで警告もエラー扱いとして検査
sorane-render --lint --lint-profile gov-accessible --deny-warnings docs/

# SARIF 2.1.0 出力や安全自動修正 (--fix) との併用
sorane-render --lint-sarif --lint-profile madr docs/adr/ > adr.sarif
sorane-render --lint --fix docs/
```

### 9.2 プロジェクト設定ファイル (`sorane-mark.toml`) の完全例

CLI・ライブプレビュー・LSP は親ディレクトリを `.git`・ホーム・一時ディレクトリ境界まで遡って `sorane-mark.toml`（または `.sorane-mark.toml`）を自動検出し、`--profile NAME` でエディション別の設定上書きを適用します。設定ファイルと JSON オプションの検証用に、`schemas/`（および `sorane-render --schema config|options|lint|spec-suite`）で Draft 2020-12 JSON Schema を提供しています。

```toml
theme = "auto"
cache_dir = ".sorane-cache"
include_dir = "includes"
vars_files = ["vars/common.yaml"]

[options]
heading_ids = "docs"
highlight_code = true
emit_source_lines = false
footnotes = "endnotes" # または "inline-paged"
sectionize = false

[lint]
profile = "gov-accessible"

[lint.rules]
"broken-relative-link" = "error"
"missing-document-lang" = "warning"

[chunks]
max_chars = 1200
overlap_chars = 120
expand_structured_fences = true

[llms]
title = "技術仕様ドキュメント"
summary = "soraneMark で管理された機械可読設計書・仕様一覧。"
default_section = "Guides"

[publication]
title = "soraneMark 技術出版ハンドブック"
author = "soraneMark Contributors"
lang = "ja"
size = "B5"
margin = "18mm 16mm"
writing_mode = "horizontal" # または "vertical"
entries = ["01-introduction.md", "02-layout-and-notes.md", "03-colophon.md"]
toc = true
toc_title = "目次"
output = "sorane-handbook.pdf"
spread = true
inline_footnotes = true
sectionize = true
target_counter_pages = true

[profiles.slides.options]
targets = ["slides"]
preserve_speaker_notes = true
```

### 9.3 CLI・LSP・ライブプレビュー・Wasm コマンド早見表

| ツール / 利用形態 | 代表的な起動・呼び出し例 | 主な機能 |
| --- | --- | --- |
| `sorane-render` CLI | `sorane-render --standalone --theme auto --highlight --out-dir dist/ docs/` | 単体/バッチ HTML（JSON-LD・`@page`・スキップリンク・`--source-lines`・`--inline-footnotes`・`--sectionize`）、`--vivliostyle` / `--webpub` バンドル、`--spec-suite` マルチリポジトリ統合ビルド、`--typst` / `--xml2rfc` 出力、`--schema`、`--fences-markdown` / `--lint-rules-markdown`、`--extract-specs-json`、`--spec-graph-*`、`--verify-decisions-json`、`--diff` / `--diff-markdown` / `--fail-on-breaking`、`--export-law-xml` / `--law-amendment`、AI Markdown、`llms.txt`、RAG チャンク、Lint / SARIF / `--fix` |
| `sorane-preview` HTTP サーバ | `sorane-preview --theme auto --highlight --watch --editor-sync --workspace DIR FILE.md` | ライブリロード、SSE（`GET /events`）とエディタ同期（`POST /sync`）、Audience/Target 切替、`Accept: text/markdown` 応答、`sorane-typeset` 経由の PDF 出力 |
| `sorane-typeset` CLI / WASM | `sorane-typeset --auto-fonts --highlight --page-size A4 -o page.pdf page.md` | Pure Rust 決定論的 PDF 組版（縦書き JLREQ・2D MathML・WebPub・PDF/A-2b・PDF/A-3b・PDF/UA-1） |
| `sorane-xml` | `sorane-xml verify signed.xml --trust-anchor ca.der` / `viewer.html` | XML 静的セキュリティ監査 (`audit`)、CDR 無害化再構築 (`disarm_*`)、Pure Rust XSLT 1.0 帳票描画、XMLDSig/XAdES/RFC 3161/PDF 署名検証、オフライン公文書ビューア（WebMCP 連携） |
| `sorane-lsp` LSP 3.17 | `sorane-lsp --lint-profile gov-accessible` | 236 種フェンス補完・ホバー、`@policy:` / `[[prefix:id]]` / `:::requirement` / 変数定義ジャンプとリネーム、Semantic Tokens、CodeLens、`source.fixAll`、`workspace/executeCommand`、カスタムリクエスト、`didChangeWatchedFiles` |
| エディタ拡張 (`editors/`) | `editors/zed`（＋`.zed/tasks.json`）、`editors/vscode` | Zed / VS Code 向け構文ハイライト・JSON Schema 検証・LSP 連携・同期プレビュー |
| WebAssembly (`@sorane/mark`) | `renderJson`, `export_ai_markdown_json`, `extract_specs_json`, `build_spec_graph_json`, `verify_decision_tables_json`, `diff_specs_json`, `export_law_xml`, `diff_laws_to_amendment_yaml`, `lintJson`, `<sorane-mark>` | コア＋遅延モジュール分割ロード、ブラウザ Shadow DOM レンダリング |
