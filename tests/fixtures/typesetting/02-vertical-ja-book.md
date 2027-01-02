---
title: 縦書き日本語組版 Conformance フィクスチャ
author: soraneMark Contributors
lang: ja
writing_mode: vertical
size: JIS-B5
margin: 20mm 18mm
---

# 縦書き組版テスト

ルビ記法3種: {漢字|かんじ}、{漢字|かんじ}、{東京駅|とうきょうえき}。

圏点記法: [重要]{.em}、[傍点]{.em}。

縦中横記法: [25]{.tcy}日、[令和7]{.tcy}年。

異体字シーケンス（IVS）保持: 葛󠄀飾区、葛󠄁城市、渡邉󠄀。

「……本当に――そうなのか！？」と、彼女は（静かに）呟いた。脚注テスト[^v1]。

[^v1]: 縦書き本文の脚注テキスト。

:::pagebreak right

## 右ページ開始と横書きアイランド

```rust
let mode = "vertical-rl";
```

| 項目 | 値 |
| --- | --- |
| 書字方向 | vertical-rl |

```svg alt="縦書き中横書きSVG"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 40" width="120" height="40">
  <rect x="2" y="2" width="116" height="36" fill="#f3f4f6" stroke="#374151"/>
  <text x="60" y="24" text-anchor="middle" font-size="11" fill="#111">SVG Island</text>
</svg>
```

:::pagebreak left

左ページ開始の結び段落。
