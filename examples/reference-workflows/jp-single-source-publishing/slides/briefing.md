---
title: デジタル手続ガイドライン 概要説明資料
description: Strict-CSP 16:9 HTML スライドデッキとして出力する説明資料。
lang: ja
---

# デジタル手続ガイドライン

単一ソース・オフライン決定論による公文書・技術文書パブリッシング

---

## 解決する課題

- 公開版と庁内版の二重管理による**誤公開・更新漏れ**の防止
- ブラウザ・外部 API 非依存による**閉域網での再現可能ビルド**
- 人間（HTML/PDF）・CI（SARIF）・AI（RAG チャンク）への**同時出力**

---

## 生成パイプライン

```mermaid alt="単一原稿から 3 系統の出力を同時に生成する図"
flowchart LR
    MD[単一 Markdown] --> Core[sorane-mark]
    Core --> Web[HTML / Slides]
    Core --> Print[PDF/A + UA]
    Core --> AI[llms.txt / RAG]
```
