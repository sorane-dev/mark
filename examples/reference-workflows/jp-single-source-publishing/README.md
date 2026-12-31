---
title: Japanese Single-Source Publishing Reference Workflow
description: Publish accessible HTML, print-ready WebPub (sorane-typeset), and Strict-CSP 16:9 HTML slides from Japanese Markdown.
lang: ja
---

# Workflow 3: 日本語・公文書・スライド単一ソース出版

1 つの日本語 Markdown 資産から、以下を外部ブラウザ・Node・JVM なしで決定論的に生成します。

1. **印刷・PDF 組版向け WebPub バンドル**（`sorane-typeset` で PDF/A-2b・PDF/UA-1・EPUB 3.3 へ直結）
2. **アクセシブルなスタンドアロン HTML**（デジタル庁 DADS 準拠・ルビ・表結合・傍注・索引）
3. **Strict-CSP 16:9 HTML スライドデッキ**（プレゼン説明資料）

## コマンド例

```sh
# 1. WebPub / Vivliostyle 出版バンドル生成
sorane-render render --vivliostyle --out-dir dist/book manuscript/

# 2. スタンドアロン HTML 生成
sorane-render render --standalone --theme auto manuscript/01-policy.md > dist/policy.html

# 3. Strict-CSP 16:9 スライドデッキ生成
sorane-render slides --html --theme light --brand "Sorane Docs" --doc-id "PUB-2026-01" slides/briefing.md > dist/briefing.html
```
