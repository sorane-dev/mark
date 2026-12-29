---
title: Pure Rust CSS Paged Media 組版仕様（sorane-typeset へ移行）
description: Pure Rust CSS Paged Media 組版サブセット仕様は専用リポジトリ sorane-dev/typeset で管理されています。正本ドキュメントと sorane-mark 側の連携ガイドへの案内。
lang: ja
section: Reference
---

# Pure Rust CSS Paged Media 組版仕様（sorane-typeset へ移行）

[README](../README.md) · [CLI, Language Server, Live Preview, and Testing](tooling-cli-lsp-preview.md) · [Editions, Publication Markup, and References](editions-and-publication.md)

Pure Rust CSS Paged Media 組版エンジン（`sorane-typeset` / `@sorane/typeset`）および CSS Paged Media サブセット仕様の正本は、`sorane-mark` `v0.15.0` でのクレート分離以降、専用リポジトリ [`sorane-dev/typeset`](https://github.com/sorane-dev/typeset) で保守されています。

## 正本ドキュメント（`sorane-dev/typeset`）

- [CSS Paged Media 組版サブセット仕様（正本）](https://github.com/sorane-dev/typeset/blob/main/docs/css-typesetting-spec.md): 対応 CSS プロパティ、論理座標系・多パス収束設計、縦書き JLREQ・2D MathML・PDF/A-2b / PDF/A-3b / PDF/A-4 / PDF/UA-1 / PDF/X-4 対応状況、および `soraneDocs` 互換マトリクス。
- [`sorane-typeset` クレート & CLI README](https://github.com/sorane-dev/typeset/blob/main/crates/sorane-typeset/README.md): CLI フラグ（`--pdf-standard`, `--attach`, `--cmyk-profile` 等）、Rust API、およびフォント設定。
- [日本語法令組版見本（`examples/legislation`）](https://github.com/sorane-dev/typeset/blob/main/examples/legislation/README.md): 単一改正原稿からの五点セット生成、縦書き段組、新旧対照表の実例。

## `sorane-mark` 側で提供する組版連携

`sorane-mark` 本体では、以下の組版向け HTML / マニフェスト生成およびプレビュー連携を引き続き提供しています。

- `sorane-render --standalone` / `--vivliostyle` / `--webpub` / `--spec-suite`: `@page`・見開き・`target-counter()`・脚注インライン化・章間クロスリファレンス・`publication.json` / `spec-suite.json` の出力。
- `sorane-preview`: `sorane-typeset` バイナリを呼び出すライブ PDF エクスポート（`GET /<token>/export.pdf`）およびレイアウトチェック。
- 詳細は [CLI, Language Server, Live Preview, and Testing](tooling-cli-lsp-preview.md) を参照してください。
