---
title: soraneMark 改善ロードマップ（v1.2 – v1.x）
description: v1.1.0 以降の sorane-mark において、周辺ツール（JSON Schema・LSP・sorane-preview・エディタ拡張）の追従、sorane-typeset / sorane-xml 連携の PDF/A-3 仕様書パイプライン、DX 強化、および中長期の保守性改善を段階的に進める実施計画。
lang: ja
section: Guides
---

# soraneMark 改善ロードマップ（v1.2 – v1.x）

[README](../README.md) · [v1.0 Stability & SemVer Policy](v1-stability-policy.md) · [CLI, Language Server, Live Preview, and Testing](tooling-cli-lsp-preview.md)

本書は、`sorane-mark` `v1.1.0` の完了を踏まえ、`v1.2.0` 以降の `1.x` 系列で取り組む改善項目をフェーズ単位で整理した実施計画です。

## 基本方針と優先順位

1. **SemVer `1.x` 安定性と安全不変条件の維持**: 公開 API の後方互換性、`#![forbid(unsafe_code)]`、コアレンダリングの I/O 隔離、および既存セキュリティ境界を損なわない。
2. **新規フェンス量産より既存機能の一貫性とエコシステム結合を優先**: すでに 169 種（別名込み 239 種）のフェンスを実装済みのため、周辺ツール（Schema・LSP・プレビュー・WASM・エディタ）の追従と `sorane-typeset` / `sorane-xml` / `sorane-pdf` 連携の完成度を最優先で引き上げる。
3. **小さく検証可能なフェーズ単位での着実な前進**: 各フェーズ・各タスクに完了条件と自動テストを定義し、1 から順に PR 単位で確実に完了させる。

## 全体スケジュールとフェーズ一覧

| Phase | 対象バージョン / 状態 | テーマ | 主な成果物 |
| --- | --- | --- | --- |
| Phase 1 | `v1.2.0`（完了 / #153） | v1.1.0 周辺ツール追従と整合性ギャップ解消 | JSON Schema 同期、`sorane-lsp` / VS Code 追従、`sorane-preview` の `src=` 解決、重複仕様ドキュメント整理 |
| Phase 2 | `v1.2.0`（完了 / #154） | Sorane エコシステム連携と出力パリティ強化 | `mark` → `typeset` → `xml`/`pdf` PDF/A-3 仕様バンドル直結、Typst / `DocumentIr` / WASM の v1.1.0 パリティ |
| Phase 3 | `v1.2.0`（完了 / #155） | 執筆体験（DX）と配布自動化 | VS Code / Zed 拡張のリリース自動化、LSP フォーマッタ & `standards` Quick Fix、実文書ドッグフーディング |
| Phase 4 | `v1.2.0`（完了 / #156） | 中長期の保守性とビルド時間最適化 | 内部ワークスペースクレート分割 ADR（Stage A 実施）、大規模 4 モジュール分割、ベンチマーク拡充 |

---

## Phase 1: v1.1.0 周辺ツール追従と整合性ギャップ解消

`v1.1.0` でライブラリ本体と `sorane-render` に導入された仕様書執筆機能（拡張クロスリファレンス・自動リスト・索引・傍注・規範区分・`standards` Lint・`src=` 埋込・`spec-suite`）を、周辺ツール全体で漏れなく扱える状態に揃えます。

### 1.1 JSON Schema の同期と `spec-suite.toml` スキーマ追加

- **対象**: `src/schema.rs`, `schemas/*.schema.json`, `editors/vscode/schemas/`, `src/bin/render/cli.rs`, `tests/schemas.rs`
- **実施内容**:
  - `LintOptions` スキーマの `profile` enum に `"standards"` を追加する。
  - `lint_rule_names()` に v1.1.0 で追加された 3 ルール（`informative-normative-keyword`, `open-spec-issue`, `rfc2119-boilerplate`）を登録し、`schemas/lint.schema.json` と `schemas/sorane-mark.toml.schema.json`（および `editors/vscode/schemas/` のコピー）を再生成・同期する。
  - `SchemaTarget::SpecSuite`（`sorane-render --schema spec-suite`）および `schemas/spec-suite.toml.schema.json` を追加し、`sorane-mark.toml.schema.json` 側でも埋め込み `[spec-suite]` / `[spec_suite]` セクションを許容して `SpecSuiteManifest::from_toml` と整合させる。
- **完了条件**: `tests/schemas.rs` に `standards` プロファイル・新ルール・`spec-suite` スキーマおよび `editors/vscode/schemas/sorane-mark.toml.schema.json` の同期テストを追加し、コミット済みスキーマとコード生成結果の一致を検証する。

### 1.2 `sorane-lsp` とエディタ拡張の v1.1.0 追従

- **対象**: `src/bin/lsp/`, `editors/vscode/syntaxes/sorane-mark.tmLanguage.json`, `tests/lsp.rs`, `tests/editor_integration.rs`
- **実施内容**:
  - `CROSSREF_TOKEN`（`navigation/scan.rs`）、`semantic_tokens.rs`、および TextMate 文法（`sorane-mark.tmLanguage.json`）を拡張し、`@lst:` / `@algo:` / `@def:` / `@ex:` と `[term]{.index ...}` / `[note]{.sidenote}` / 名前付き脚注ストリーム（`[^note:id]` 等）を認識・ハイライトする。
  - `completions.rs` のディレクティブ補完一覧に `normative`, `informative`, `non-normative`, `example`, `issue`, `algorithm`, `sidenote`, `index`, `list-of-figures`, `list-of-tables`, `list-of-requirements`, `list-of-issues` を追加する。
  - `hover_def.rs` / `navigation/` の `@xref` 定義ジャンプ・補完・参照検索をワークスペース横断（章間 `@xref`）へ拡張する。
  - フェンス属性 `src="path"` に対して、相対パス補完・定義ジャンプ（`textDocument/definition` / `documentLink`）・ルート外参照や欠損ファイルの診断に対応する。
- **完了条件**: 新規構文・章間 `@xref`・フェンス `src=` に対する LSP 結合テストと TextMate 検証テストが通過する。

### 1.3 `sorane-preview` の v1.1.0 追従

- **対象**: `src/bin/preview/`, `src/bin/shared/`
- **実施内容**:
  - `sorane-render` と共通のルート制限付き `FsAssetResolver` を `src/bin/shared/` へ抽出し、`sorane-preview` レンダリング前に `resolve_document_assets` を適用する。
  - `--watch` モードで、本文・`include` に加えて `src=` で参照された外部ファイル（YAML/JSON/ABNF 等）の変更監視にも対応する。
  - CLI オプション `--allow-safe-html` を `sorane-preview` に追加し、`sorane-render` とのフラグ整合性を揃える。
  - 複数章構成や `spec-suite.toml` を渡した際の簡易章切替プレビュー（サイドバー／ナビゲーション）を検討・実装する。
- **完了条件**: `sorane-preview` のユニットテストおよびブラウザプレビューテストで、`src=` 埋込表示・変更検知・ルート外パス拒否が確認できる。

### 1.4 分離済みドキュメントの整理

- **対象**: `docs/css-typesetting-spec.md`, `docs/llms.txt`, `README.md`
- **実施内容**:
  - `sorane-dev/typeset` へ分離された `docs/css-typesetting-spec.md` の古いコピーを整理し、正本（`sorane-dev/typeset`）への明確な案内ドキュメントまたはリンクへ一本化する。
  - `docs/llms.txt` を再生成し、`tests/docs_validation.rs` の全検証が通る状態を維持する。
- **完了条件**: `cargo test --test docs_validation` が警告ゼロで通過する。

---

## Phase 2: Sorane エコシステム連携と出力パリティ強化

`sorane-typeset v1.2.0` と `sorane-xml v1.2.0` / `sorane-pdf` の機能群と直結させ、Markdown 単体のレンダラを超えた「検証可能な仕様書パブリッシング基盤」として仕上げます。

### 2.1 `mark` → `typeset` → `xml` / `pdf` の PDF/A-3 仕様バンドル直結

- **対象**: `src/export/spec_suite.rs`, `src/bin/render/spec_suite.rs`, `src/bin/preview/pdf_export.rs`, `src/bin/preview/args.rs`
- **実施内容**:
  - 既存の `SpecSuiteManifest`（`pdf_standard` / `attachments` / `components[].schemas`）を拡張し、`validate()` で `components[].schemas` の相対パス検証を追加する。
  - `run_spec_suite` で `spec-ir.json`・宣言済み `schemas` / `attachments`・および `src=` 経由で取り込んだ外部ファイルを `out_dir` 配下へ安全にステージングし、SHA-256 ダイジェスト・MIME Type・関連種別（`Data` / `Source` / `Alternative`）・`sorane-typeset --attach` 引数を含む構造化エントリを `spec-suite.json` に出力する。
  - `sorane-preview` の PDF エクスポートに `--pdf-standard`（`pdf-a2b`, `pdf-a3b`, `pdf-a3b-ua1`, `pdf-a4`, `pdf-ua1`, `pdf-x4`）と自動添付転送（`sorane-typeset --attach`）を追加する。
  - `mark` 生成 HTML + 添付マニフェスト → `sorane-typeset` PDF/A-3b+UA-1 生成 → `sorane-xml` / `sorane-pdf` での `/EmbeddedFiles` 認識・ハッシュ検証までの一貫シナリオを確認する。
- **完了条件**: 添付マニフェストの JSON 契約テストと、`sorane-preview` / `spec-suite` でのステージングおよび引数転送テストが通過する。

### 2.2 Typst・`DocumentIr`（`soraneDocs`）の v1.1.0 パリティ

- **対象**: `src/export/typst.rs`, `src/document_ir.rs`, `tests/sorane_docs_integration.rs`, `tests/multi_output.rs`
- **実施内容**:
  - `export_typst` に v1.1.0 構文（`:::normative` / `:::informative` / `:::example` / `:::issue` / `:::algorithm`、`[term]{.index}` / `[note]{.sidenote}`、`:::list-of-*` / `:::index`、名前付き脚注ストリーム、および `error-codes` / `limits` / `compat-matrix` / `glyph-table` フェンス）の適切な出力を追加する。
  - `DocumentIr`（`DocumentBlock` / `DocumentInline`）に、SemVer `1.x` の `#[non_exhaustive]` 契約を守りつつ v1.1.0 構造要素を追加し、`soraneDocs` とのラウンドトリップ互換性を高める。
- **完了条件**: 既存の `public_api_v1_contract` を維持したまま、v1.1.0 構文の Typst / `DocumentIr` テストが通過する。

### 2.3 `@sorane/mark` WebAssembly と `<sorane-mark>` パリティ

- **対象**: `src/wasm.rs`, `wasm/loader.mjs`, `wasm/loader.d.mts`, `wasm/element.mjs`, `wasm/element.d.mts`, `scripts/test-wasm-package-meta.mjs`
- **実施内容**:
  - WASM エクスポートへ `export_xml2rfc_v3`・`fence_catalog_markdown`・`lint_rules_markdown` 等の v1.1.0 API を追加し、JS ローダーおよび TypeScript 型定義のパリティ検査を通す。
  - `<sorane-mark>` Custom Element に `allow-safe-html` / `sectionize` / `footnotes` 属性を追加する。
  - 分割 WASM の gzip サイズ予算（`core` / 各モジュール）を超過しないことを CI で担保する。
- **完了条件**: WASM ビルド・パリティ検査・サイズ予算チェックがすべて緑で通過する。

---

## Phase 3: 執筆体験（DX）と配布自動化

機能面の充実を実際の執筆・導入のしやすさへ転換します。

### 3.1 エディタ拡張のリリース自動化

- **対象**: `.github/workflows/release.yml`, `editors/vscode/`, `editors/zed/`
- **実施内容**:
  - タグリリース時に VS Code 拡張（`.vsix`）をビルドして GitHub Releases へ自動添付するジョブを追加し、Marketplace / Open VSX 公開にも対応可能な構成にする。
  - VS Code 拡張から GitHub Releases のプラットフォーム別 `sorane-lsp` バイナリを検出・案内または取得する導線を整備する。
  - Zed 拡張（`editors/zed`）のバージョン同期と配布手順を整備する。

### 3.2 LSP フォーマッタと `standards` Quick Fix

- **対象**: `src/bin/lsp/`, `src/analysis/lint/`
- **実施内容**:
  - `sorane-lsp` に `textDocument/formatting`（フロントマター整形・見出し前後空行・フェンス属性順・テーブル整形の安全な正規化）を追加する。
  - `actions.rs` / `fix_lint` に `standards` プロファイル向け Quick Fix（`rfc2119-boilerplate` の定型文挿入等）を追加する。

### 3.3 実文書でのドッグフーディング

- **対象**: `sorane-dev/pqc`・`sorane.dev`・Sorane 仕様書群
- **実施内容**:
  - 実運用の仕様書・技術文書群に対して `sorane-render --spec-suite`、`--lint-profile standards`、および `sorane-typeset` を適用し、発見された構文・組版・LSP の細かな摩擦をフィードバック修正する。

---

## Phase 4: 中長期の保守性とビルド時間最適化

急ぎの対応ではないものの、今後の機能保守とダウンストリーム（`typeset` / `sites` / `docs`）のビルド体験を見据えた構造改善です。

### 4.1 内部ワークスペースクレート分割の検討と段階実施

- **狙い**: 現在 `sorane-mark` 単一クレートに約 13 万行が同居しており、依存クレート側のコンパイル時間とインクリメンタルビルド負荷が高くなりやすい。
- **方針**: 公開クレート `sorane-mark` は SemVer `1.x` 互換の facade として完全維持しつつ、内部を `sorane-mark-core`（パーサ・基本レンダリング・メタデータ・分析）と任意フェンス群クレートへ段階的に切り出す設計（[ADR-001: Internal Workspace Crate Split Evaluation](adr-001-internal-workspace-crate-split.md)）を策定・評価する。

### 4.2 大規模モジュール分割とベンチマーク拡充

- **対象**: `src/document_ir.rs`, `src/analysis/spec_extract.rs`, `src/spec/law.rs`, `src/myst/emit.rs`, `benches/render_bench.rs`
- **実施内容**:
  - 1,000 行超の主要モジュールを責務単位でサブモジュール分割し、可読性と並列コンパイル効率を改善する。
  - `benches/render_bench.rs` に大規模仕様書・多章 `spec-suite`・`extract_specs` / `build_spec_graph` のベンチマークを追加し、性能退行を定量監視できるようにする。

---

## 本ロードマップの非目標（Non-Goals）

- 実利用の需要を伴わない新規フェンス言語の網羅的追加。
- `v1.0.0` で確定した安定公開 API（[v1.0 Stability & SemVer Policy](v1-stability-policy.md)）に対する破壊的変更。
- コアライブラリ内への暗黙的なファイルシステム I/O・ネットワークアクセス・`unsafe` コードの導入。
