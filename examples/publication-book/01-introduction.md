---
title: "第1章 単一ソース執筆とエディタ連携"
lang: ja
---

# 第1章 単一ソース執筆とエディタ連携

本章では、`sorane-mark.toml` を起点とした単一ソース執筆と、Zed / VS Code などのエディタ連携ワークフローを紹介します。`emit_source_lines` を有効にすると各ブロックに `data-source-line` が付与され、プレビュー画面とカーソル位置を同期できます[^sync]。

## 1.1 エディタ拡張とスキーマ検証

`sorane-lsp` は Semantic Tokens、CodeLens、`source.fixAll`、`workspace/executeCommand` を提供します。さらに `schemas/` の Draft 2020-12 JSON Schema により、`sorane-mark.toml` や `options.json` の入力補完・検証が行えます。

```sh
# ワークスペース連携のライブプレビューを起動
sorane-preview --editor-sync --workspace examples/publication-book \
  examples/publication-book/01-introduction.md

# Vivliostyle / Web Publication バンドルを一括生成
sorane-render --vivliostyle --out-dir dist-book examples/publication-book
```

[^sync]: `sorane-preview` の SSE エンドポイント（`GET /events`）と `POST /sync` により、未保存バッファのオーバーレイ更新とスクロール同期が動作します。
