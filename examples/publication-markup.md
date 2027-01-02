---
title: 公開手続ガイドライン（出版マークアップ総合サンプル）
audience: external
manual_profile: student
lang: ja
citation_style: ieee
vars:
  release:
    version: "0.3.0"
    date: "2026-12-16"
---

# 申請手続ガイド（v{{vars.release.version}}）

公開日: {{release.date}}。本書は {電子申請|でんししんせい} と紙申請の[併用期間]{.em}における標準案内です。窓口番号 [12]{.tcy} 番では ==予約票== と ++本人確認書類++ を提示してください（化学式例: H~2~O、指数表記: 10^3^、操作キー: <kbd>Ctrl</kbd>+<kbd>S</kbd>）。

:::toc

## 申請の流れ {#sec:flow}

全体の構成は @fig:overview、手数料の計算式は @eq:fee、期限一覧は @tbl:deadlines を参照してください。文献参照も利用できます [@knuth1984, p. 99; @sorane2026]。

申請フロー図：受付から交付まで {#fig:overview}

手数料計算式（基本料 $b$ と件数 $n$）：

$$T = b + 200 \times n$$ {#eq:fee}

申請区分ごとの締切一覧 {#tbl:deadlines}

| 区分 <!-- colspan:2 --> | 期限 | 備考 |
| --- | --- | --- |
| オンライン | 年末最終開庁日 <!-- vmerge:start --> | 原則即日受理 |
| 窓口持参 | <!-- vmerge:continue --> | 17時締切 |

## コールアウト・折りたたみ・脚注

:::note+[手数料の減免要件]
要件に該当する場合は [申請の流れ](#sec:flow) の前に確認してください[^waiver]。
:::

::::details 操作手順と注意事項
:::tip[入力ミス防止]
送信前に `[[#申請の流れ|申請の流れ]]` で入力項目を再確認できます。
:::
::::

## エディション制御・変更履歴・定型ブロック

:::handout
配布版にはこの手順案内と回答欄が含まれます。
:::

:::notes
発表者メモ：質疑応答では窓口混雑時間帯も補足する（handout には非出力）。
:::

:::internal-only
内部確認欄：監査用コード `INTERNAL-ONLY-SAMPLE` は `audience: external` で省略されます。
:::

受付窓口の場所: [redacted: バックオフィス3階B室]

:::answer
申請書に記入する標準コードの例。
:::

変更履歴（CriticMarkup 既定 `accept` モード）: {--旧案内窓口--}{++統合サポート窓口++} へ{++担当者: 受付時間は 9:00〜17:00 に変更++}お問い合わせください。

```prompt title="申請内容のチェック用プロンプト"
提出前の申請書について、申請者氏名・連絡先・添付書類番号の欠落がないか確認してください。
```

```diff preview title="窓口案内の改定差分"
--- before.txt
+++ after.txt
@@ -1 +1 @@
-受付時間: 10:00-16:00
+受付時間: 09:00-17:00
```

```vtt preview title="自動音声ガイダンス文字起こし"
WEBVTT

00:01.000 --> 00:04.500
<v 案内係>申請番号をお手元にご用意のうえ、お待ちください。</v>
```

## レイアウト・手順・定義・コード属性

:::lead
複数環境向けの導入手順・比較カード・定義リスト・行ハイライト付きコード例を、すべて標準 Markdown 拡張だけで記述できます。
:::

:::columns 2 ratio=2:1
:::column
:::steps 申請から受理までの手順
1. 事前要件と添付書類を確認する。
2. オンラインまたは窓口から提出する。
3. 受付番号を控え、審査完了通知を待つ。
:::
:::
:::column
```rust{2,4} title="src/submit.rs" linenos
pub fn submit(id: &str) -> bool {
    let normalized = id.trim();
    if normalized.is_empty() { return false; }
    verify_signature(normalized)
}
```
:::
:::

:::cards 2
:::card[オンライン提出]
24 時間受付。受付番号が即時発行されます。
:::
:::card[窓口提出]
平日 9:00〜17:00。原本確認が必要な手続向けです。
:::
:::

:::tabs
:::tab[CLI 申請] active
```sh
sorane-render --profile internal --out-dir dist/ docs/
```
:::
:::tab[API 連携]
`POST /v1/applications` へ JSON ペイロードを送信します。
:::
:::

受付番号
:   提出時に発行される 12 桁の照会番号。

提出期限
:   原則として対象年度末の最終開庁日 17:00 まで。

[^waiver]: 減免対象の確認には別途証明書が必要です。

## 参考文献

::: bibliography

```bibtex
@book{knuth1984, author={Knuth, Donald E.}, title={The TeXbook}, year={1984}}
@misc{sorane2026, author={Sorane Project}, title={soraneMark Publication Guide}, year={2026}}
```
