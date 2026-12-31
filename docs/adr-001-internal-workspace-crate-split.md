---
title: "ADR-001: Internal Workspace Crate Split Evaluation"
lang: ja
status: proposed
date: 2026-12-29
---

# ADR-001: Internal Workspace Crate Split Evaluation

Back to [README](../README.md) · [v1.2–v1.x Roadmap](roadmap-v1.2.md) · [v1.0 Stability Policy](v1-stability-policy.md).

## Status

Proposed (v1.2 Phase 4.1)

## Context

`sorane-mark` は v1.1.0 時点で単一クレートに **245 ファイル・約 13.4 万行** を収容しています。モジュール別の行数内訳は以下のとおりです。

| 領域 | ファイル数 | 行数 | 構成比 |
| --- | ---: | ---: | ---: |
| `src/spec/`（仕様・セキュリティ・法務フェンス群） | 73 | 42,684 | 31.9% |
| `src/` ルート（パーサ・インライン・HTML・テーマ・Wasm 等） | 50 | 30,311 | 22.7% |
| `src/bin/`（`sorane-render` / `sorane-preview` / `sorane-lsp`） | 47 | 18,905 | 14.1% |
| `src/analysis/`（解析・Lint・仕様抽出・グラフ・差分） | 15 | 10,061 | 7.5% |
| `src/export/`（AI Markdown・Typst・Slides・Standards・Spec Suite） | 12 | 9,314 | 7.0% |
| `src/fence/`（フェンスレジストリ・PlantUML・Mermaid 等） | 20 | 9,266 | 6.9% |
| その他（`myst` / `highlight` / `chart` / `render` / `grammar` / `chunk` 等） | 28 | 13,107 | 9.8% |
| **合計** | **245** | **133,648** | **100.0%** |

単一クレート構成には以下の課題と強みの両方があります。

### 課題

- **インクリメンタルビルド負荷**: `src/spec/` や `src/fence/` の一部を編集するたびに `sorane-mark` ライブラリクレート全体（最大 13 万行）の型検査・コード生成が走り、特に `--all-features` や `sorane-lsp` / `sorane-preview` 開発時の待ち時間が増えやすい。
- **ダウンストリームのコンパイル単位**: `sorane-typeset`・`sorane-sites`・`sorane-docs` 等が `default-features = false` を利用しても、依然として単一クレートのコンパイル単位（1 CGU 群）に依存する。
- **責務境界の暗黙化**: 同一クレート内では `pub(crate)` で任意のモジュール間参照が可能なため、コア（パーサ・IR）と任意フェンス実装の依存逆転を防ぐには規律に頼る必要がある。

### 制約（絶対条件）

- **SemVer 1.x 完全互換**: [v1.0 Stability Policy](v1-stability-policy.md) に従い、公開クレート名 `sorane-mark`、トップレベル再エクスポート、Feature フラグ名（`standard-fences`, `diagrams`, `spec-core`, `specifications`, `wasm`, `lsp`, `preview-server` 等）、および `tests/public_api_v1_contract.rs` は一切破壊しない。
- **Wasm 分割ビルドの維持**: `wasm/build.sh` が生成する `core` + 11 分割モジュール構成および gzip サイズ予算（`core` ≤ 1.35 MB、各モジュール ≤ 5.5 MB）を維持する。
- **crates.io 公開の単純さ**: Trusted Publishing（`.github/workflows/publish.yml`）が単一コマンドまたは明確な順序で安全に公開でき、`cargo package --locked` が常に通ること。

## Decision

直ちにモノリシック分割へ踏み切るのではなく、**2 段階の段階的アーキテクチャ移行**を採用します。

### Stage A（v1.2 Phase 4.2 — 今フェーズで先行実施）: クレート内モジュール境界の明確化と大規模ファイル分割

ワークスペース分割の前に、まず単一クレート内で以下を完了し、将来のクレート抽出コストと結合度を最小化します。

1. **1,000 行超モジュールの責務別サブモジュール分割**:
   - `src/document_ir.rs`（型定義・ビルダー・ヘルパー分離）
   - `src/myst/emit.rs`（構造化仕様ディレクティブ群・標準コンテナ群の分離）
   - `src/analysis/spec_extract.rs`（抽出ディスパッチ・エンティティ別パーサ群の分離）
   - `src/spec/law.rs`（法務データモデル・e-Gov/Akoma Ntoso XML 出力・改正差分ロジックの分離）
2. **大規模仕様・多章ベンチマークによるベースライン確立**: `benches/render_bench.rs` に大規模仕様書・`parse_document`・`export_typst`・`extract_specs` / `build_spec_graph` を追加し、分割前後で性能退行がないことを定量監視する。

### Stage B（v1.3+ — 必要性が実測で確認された段階で実施）: 内部ワークスペースクレート分割（Facade パターン）

`sorane-mark` をルート Facade クレートとして維持しつつ、以下の内部クレート群へ段階的に切り出します。

```mermaid alt="Proposed internal workspace crate dependency graph with sorane-mark as SemVer 1.x facade"
flowchart TD
  Facade["sorane-mark (SemVer 1.x facade + wasm + bins)"]
  Core["sorane-mark-core (parser, myst, render, metadata, DocumentIr, lint)"]
  Spec["sorane-mark-spec (spec-core / spec-sql / spec-bdd fences, ~42k LOC)"]
  Diagrams["sorane-mark-diagrams (mermaid, charts, plantuml, grammars, maps)"]
  Facade --> Core
  Facade -. "optional: spec-core / specifications" .-> Spec
  Facade -. "optional: diagrams / plantuml / grammars / maps" .-> Diagrams
  Spec --> Core
  Diagrams --> Core
```

| 内部クレート | 主な移管対象 | 期待効果 |
| --- | --- | --- |
| `sorane-mark-core` | `src/render*`, `src/myst/`, `src/inline.rs`, `src/document_ir/`, `src/analysis/analyze.rs`, `src/analysis/lint*`, `src/theme*`, `src/export/{ai,typst,slides,webpub}` | `sorane-typeset` や軽量クライアントがコアのみを高速ビルド可能。`spec/` 変更時に再コンパイル不要 |
| `sorane-mark-spec` | `src/spec/`（73 ファイル・約 4.3 万行） | 最大コード領域を独立クレート化し、`cargo build` のクレート間並列コンパイルを解放 |
| `sorane-mark-diagrams` | `src/fence/`（Mermaid・PlantUML・Chart 等）, `src/chart/`, `src/grammar/`, `src/map/` | 図表系依存（`oxmaid`, `charts-rs`, `railroad`, `abnf`）を分離し、`spec` や `core` の再ビルドから隔離 |
| `sorane-mark`（既存） | 全公開 API の再エクスポート、`src/wasm.rs`、`src/bin/` | SemVer `1.x` 利用者への影響ゼロ。Feature 名・バイナリ名・`wasm/build.sh` を完全維持 |

### 実施判断基準（Stage B への移行トリガー）

以下のいずれかを満たした時点で Stage B を実行します。

1. `cargo check --all-features` のインクリメンタル再ビルド時間が開発マシン上で 15 秒を超過し、日常開発のボトルネックになる場合。
2. ダウンストリーム（`sorane-typeset`・`sorane-sites`）から `sorane-mark-core` 単体依存の明確な要請が生じた場合。
3. crates.io Trusted Publishing が複数クレート順序公開（`core` → `spec`/`diagrams` → `sorane-mark`）を自動処理できるよう `.github/workflows/publish.yml` を整備できた時点。

## Consequences

### Positive

- **破壊的変更ゼロ**: `sorane-mark` 1.x の公開 API・Feature フラグ・Wasm バンドル構造・JSON Schema を完全に維持できる。
- **即効性と低リスクの両立**: Stage A で大規模ファイル分割とベンチマーク整備を先に完了することで、crates.io 公開パイプラインの複雑化を避けつつ、可読性・レビュー性・Rust コンパイラのコード生成並列度を今すぐ改善できる。
- **将来の分割コスト最小化**: Stage A でモジュール境界を整理しておくことで、Stage B 実施時の移動差分が最小かつ安全になる。

### Negative / Trade-offs

- Stage B を実施する際は、crates.io への複数クレート公開順序管理（`sorane-mark-core` のインデックス反映待ち）と `Cargo.toml` バージョン同期対象が増える。
- `wasm/build.sh` の feature フラグ伝搬（`--features wasm-fences,spec-core` 等）が Facade 経由で正しく `sorane-mark-spec` / `sorane-mark-diagrams` へ渡ることを CI で追加検証する必要がある。

## v1.3 時点の Stage B 事前監査結果

v1.3.0 時点で実施した依存境界およびビルド時間の実測結果は以下のとおりです。

| 判断基準 / 監査項目 | 実測値・現状 | 判定 |
| --- | --- | --- |
| インクリメンタル再ビルド時間（基準: > 15s） | 約 5〜6 秒（CLI/テスト編集時） | トリガー未達（単一クレート維持が合理的） |
| `core` → `spec` 直接参照箇所 | 3 ファイル・4 箇所（`src/fence.rs`, `src/analysis/spec_extract.rs`, `src/chunk/text.rs`） | `tests/architecture_boundaries.rs` で増加を CI 禁止済み |
| `spec` → `analysis` 逆参照 | IR 契約型（`SpecBlockExtraction`, `ExtractedEntity`, `ExtractedFinding`, `entity_anchor_id`）および `analysis::security::enrich_finding_value` に集中 | Stage B 時は IR 契約型を `sorane-mark-core` 側へ残し、`extract_spec_block` 呼び出しのみ Facade 層へ引き上げることで循環ゼロに分離可能 |
| crates.io Trusted Publishing（`.github/workflows/publish.yml`） | 単一クレート `sorane-mark` のみ OIDC 登録済み | Stage B 実施前に crates.io 側での新規クレート初回登録と Trusted Publishing 設定が必要 |

当面は `default-features = false` および `wasm-lite` feature による軽量ビルドと、`tests/architecture_boundaries.rs` による境界監視を維持しつつ、上記トリガー到達時に最小差分で Stage B へ移行します。

