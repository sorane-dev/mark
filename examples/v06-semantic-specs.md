---
title: オンライン申請ポータル 意味構造仕様パッケージ (v0.6)
description: JSON-LD、規範要求ディレクティブ、型付き相互参照、法令、決定表 FEEL 検証、Rego/Cedar、行政仕様ブロック、多言語対訳を統合した実行可能サンプル。
lang: ja
author: soraneMark Team
date: 2026-12-18
updated: 2026-12-18
---

# オンライン申請ポータル 意味構造仕様パッケージ

本サンプルは、法令・要求仕様・決定表・認可ポリシー・申請フォーム・オープンデータ・DPIA・公共調達・多言語対訳を 1 ファイルで相互参照し、抽出 IR（`sorane-mark/specs/v1`）・依存グラフ・FEEL 検証・HTML 印刷組版・JSON-LD 埋め込みを一貫して実行する v0.6 のエンドツーエンド例です。

関連する根拠条文は [[law:art-1]]、中核要求は [[req:REQ-AUTH-01]]、申請画面は [[screen:FORM-RESIDENT]]、公開カタログは [[dataset:DS-PERMITS]]、セキュリティ統制は [[ctrl:CTRL-KMS]]、リスクは [[threat:THREAT-LEAK]]、調達記録は [[ref:ocds-portal-001]]、対訳条項は [[ref:seg-purpose]] を参照してください。

## 1. 根拠法令と規範要求

```egov-law preview
title: デジタル申請手続モデル法
law_num: 令和8年法律第1号
articles:
  - eid: art-1
    num: "1"
    caption: （目的）
    title: 第一条
    paragraphs:
      - num: "1"
        text: 行政手続のオンライン申請は、機械可読な仕様および透明な審査基準に基づき運用する。
```

:::requirement{id=REQ-AUTH-01 level=MUST basis=law:art-1}
システムは、オンライン申請の受付時に多要素認証を完了していない通信を直ちに拒否しなければならない。
:::

## 2. 実行可能ルールと認可ポリシー

### 2.1 手数料判定の決定表 (FEEL 検証対象)

```decision-table id=DT-FEE
title: 申請手数料区分
hit_policy: UNIQUE
inputs: [age, tier]
outputs: [decision]
rules:
  - id: R-CHILD
    when: ["< 18", "-"]
    then: [exempt]
  - id: R-VIP
    when: [">= 18", "\"VIP\", \"GOLD\""]
    then: [reduced]
  - id: R-STD
    when: ["[18..120]", "not(\"VIP\", \"GOLD\")"]
    then: [standard]
test_cases:
  - id: TC-EXEMPT
    inputs: [15, "BASIC"]
    expected: [exempt]
  - id: TC-REDUCED
    inputs: { age: 30, tier: "GOLD" }
    expected: reduced
  - id: TC-STD
    inputs: [45, "BASIC"]
    expected: [standard]
```

### 2.2 OPA Rego 認可ポリシー

```rego preview
package authz.portal

default allow := false

allow if {
  input.authenticated == true
  input.mfa == true
  input.role == "applicant"
}
```

### 2.3 AWS Cedar 認可ポリシー

```cedar preview
@id("POL-PORTAL-SUBMIT")
permit(
  principal,
  action == Action::"SubmitApplication",
  resource
) when {
  context.mfa == true
};
```

## 3. 行政仕様・ガバナンス・調達

### 3.1 申請フォーム仕様 (`form-spec`)

```form-spec
id: FORM-RESIDENT
title: 住民登録オンライン申請フォーム
agency: デジタル手続推進室
basis: ["req:REQ-AUTH-01"]
fields:
  - id: applicant_name
    label: 申請者氏名
    type: text
    required: true
    pii: true
    retention: 5 years
    legal_basis: law:art-1
  - id: fee_tier
    label: 手数料区分
    type: select
    required: true
    options: ["BASIC", "GOLD", "VIP"]
```

### 3.2 データカタログ (`dcat`)

```dcat
title: 自治体オープンデータカタログ
publisher: デジタル手続推進室
license: https://creativecommons.org/licenses/by/4.0/
contactPoint: opendata@example.go.jp
datasets:
  - id: DS-PERMITS
    title: 許認可申請件数データセット
    conformsTo: ["req:REQ-AUTH-01"]
    distributions:
      - title: CSV 形式公開ファイル
        accessURL: https://example.go.jp/permits.csv
        mediaType: text/csv
```

### 3.3 データ保護影響評価 (`dpia`)

```dpia
title: オンライン申請ポータル DPIA
legal_basis: ["law:art-1"]
dpo: dpo@example.go.jp
review_date: 2026-10-01
risks:
  - id: THREAT-LEAK
    title: 申請データの外部漏えい
    impact: high
    mitigation: KMS による保存時暗号化と最小権限制御
    refs: ["req:REQ-AUTH-01"]
controls:
  - id: CTRL-KMS
    title: KMS 暗号化制御
    status: active
```

### 3.4 公共調達リリース (`ocds`)

```ocds
ocid: ocds-portal-001
buyer:
  name: デジタル手続推進室
tender:
  id: T-2026-01
  title: オンライン申請ポータル改修
  status: complete
  procurementMethod: open
  value: { amount: 10000000, currency: JPY }
awards:
  - id: AW-01
    status: active
    value: { amount: 9500000, currency: JPY }
    suppliers:
      - name: サンプルシステム株式会社
contracts:
  - id: CT-01
    awardID: AW-01
    status: active
    value: { amount: 9500000, currency: JPY }
```

## 4. 多言語対訳 (`bilingual`)

```bilingual
title: モデル法 目的条項（日英対訳）
languages:
  - code: ja
    label: 日本語
  - code: en
    label: English
segments:
  - id: seg-purpose
    heading: 第一条 / Article 1
    ja: 行政手続のオンライン申請は、機械可読な仕様および透明な審査基準に基づき運用する。
    en: Online administrative applications operate under machine-readable specifications and transparent review criteria.
    status: verified
```
