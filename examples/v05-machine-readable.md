---
title: v0.5 機械可読仕様・クラウド・AI エージェント記述サンプル
description: OSCAL・CSAF VEX・SLSA・Akoma Ntoso・CSVW・JSON-LD・Arazzo・OpenSLO・CloudEvents・A2A Agent Card・MCP Tools・AI BOM を統合した実行可能サンプル。
lang: ja
section: Examples
---

# v0.5 機械可読仕様・クラウド・AI エージェント記述サンプル

このドキュメントは `sorane-mark` v0.5 で追加された 12 種類の機械可読仕様ブロックと、`--ai-markdown`・`--theme auto`（`<picture>` 自動切替）の動作を 1 ファイルで確認できる実行可能ショーケースです。

:::toc

## 1. コンプライアンス・SBOM・サプライチェーン

### 1.1 NIST OSCAL セキュリティ計画 (`oscal preview`)

```oscal preview
{
  "catalog": {
    "uuid": "11111111-1111-4111-8111-111111111111",
    "metadata": {
      "title": "基盤セキュリティ標準カタログ",
      "version": "1.0.0",
      "oscal-version": "1.1.2"
    },
    "controls": [
      {
        "id": "ac-1",
        "title": "アクセス制御方針と手続",
        "params": [{ "id": "ac-1_prm_1", "label": "見直し周期" }]
      }
    ]
  }
}
```

### 1.2 OASIS CSAF 2.0 VEX アドバイザリ (`csaf preview`)

```csaf preview
{
  "document": {
    "category": "csaf_vex",
    "csaf_version": "2.0",
    "title": "依存ライブラリ影響評価",
    "publisher": { "category": "vendor", "name": "Sorane Security Team" },
    "tracking": {
      "id": "SA-2026-001",
      "status": "final",
      "version": "1",
      "current_release_date": "2026-12-01T00:00:00Z"
    }
  },
  "product_tree": {
    "full_product_names": [
      { "product_id": "MARK-05", "name": "sorane-mark 0.5.0" }
    ]
  },
  "vulnerabilities": [
    {
      "cve": "CVE-2026-0001",
      "product_status": { "known_not_affected": ["MARK-05"] },
      "flags": [
        { "label": "component_not_present", "product_ids": ["MARK-05"] }
      ]
    }
  ]
}
```

### 1.3 SLSA v1 ビルド来歴 (`slsa preview`)

```slsa preview
{
  "_type": "https://in-toto.io/Statement/v1",
  "subject": [
    {
      "name": "sorane-render-linux-x86_64.tar.gz",
      "digest": { "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" }
    }
  ],
  "predicateType": "https://slsa.dev/provenance/v1",
  "predicate": {
    "buildDefinition": {
      "buildType": "https://actions.github.io/buildtypes/workflow/v1",
      "resolvedDependencies": []
    },
    "runDetails": {
      "builder": { "id": "https://github.com/slsa-framework/github-actions-builder" }
    }
  }
}
```

## 2. 行政法令・オープンデータ・API ワークフロー

### 2.1 Akoma Ntoso 3.0 国際標準立法 XML (`akoma-ntoso preview`)

```akoma-ntoso preview
<akomaNtoso>
  <act name="act">
    <meta>
      <identification source="#sorane">
        <FRBRWork>
          <FRBRthis value="/akn/jp/act/2026/10/!main"/>
          <FRBRuri value="/akn/jp/act/2026/10"/>
          <FRBRdate date="2026-04-01" name="enacted"/>
        </FRBRWork>
      </identification>
    </meta>
    <preface>
      <p><docTitle>デジタル手続標準化モデル法</docTitle></p>
    </preface>
    <body>
      <article eId="art_1">
        <num>第一条</num>
        <heading>目的</heading>
        <paragraph eId="art_1__para_1">
          <content><p>この規程は、行政文書の機械可読性確保に関する基本事項を定める。</p></content>
        </paragraph>
      </article>
    </body>
  </act>
</akomaNtoso>
```

### 2.2 W3C CSV on the Web (`csvw preview`)

```csvw preview
{
  "@context": "http://www.w3.org/ns/csvw",
  "url": "services.csv",
  "dc:title": "公開サービス一覧データ",
  "tableSchema": {
    "columns": [
      { "name": "service_id", "datatype": "string", "required": true },
      { "name": "availability", "datatype": "decimal", "required": true }
    ],
    "primaryKey": "service_id"
  }
}
```

### 2.3 W3C JSON-LD 1.1 (`json-ld preview`)

```json-ld preview
{
  "@context": {
    "dcat": "http://www.w3.org/ns/dcat#",
    "dcterms": "http://purl.org/dc/terms/"
  },
  "@id": "https://data.example.org/catalog/services",
  "@type": "dcat:Catalog",
  "dcterms:title": { "ja": "行政オープンデータカタログ", "en": "Open Government Data Catalog" }
}
```

### 2.4 OpenAPI Arazzo 1.0 ワークフロー表と SVG フロー図 (`arazzo preview`)

```arazzo preview
arazzo: "1.0.1"
info:
  title: 決済認証ワークフロー
  version: "1.0.0"
sourceDescriptions:
  - name: checkout
    url: https://api.example.org/checkout.yaml
workflows:
  - workflowId: pay-flow
    summary: トークン発行と決済確定
    steps:
      - stepId: issueToken
        operationId: checkout.createToken
      - stepId: captureOrder
        operationId: checkout.capturePayment
```

```arazzo preview layout=diagram alt="Arazzo 決済フロー図" caption="テーマ色追従の Arazzo ワークフロー図"
arazzo: "1.0.1"
info:
  title: 決済認証ワークフロー
  version: "1.0.0"
sourceDescriptions:
  - name: checkout
    url: https://api.example.org/checkout.yaml
workflows:
  - workflowId: pay-flow
    steps:
      - stepId: issueToken
        operationId: checkout.createToken
      - stepId: captureOrder
        operationId: checkout.capturePayment
```

## 3. クラウド信頼性・イベント・AI エージェント相互運用

### 3.1 OpenSLO v1 サービス目標 (`openslo preview`)

```openslo preview
apiVersion: openslo/v1
kind: Service
metadata:
  name: checkout-api
  displayName: 決済 API
spec:
  description: 注文決済処理サービス
---
apiVersion: openslo/v1
kind: SLI
metadata:
  name: checkout-success-rate
spec:
  ratioMetric:
    counter: true
    good:
      metricSource:
        type: Prometheus
    total:
      metricSource:
        type: Prometheus
---
apiVersion: openslo/v1
kind: SLO
metadata:
  name: checkout-availability
spec:
  service: checkout-api
  indicatorRef: checkout-success-rate
  budgetingMethod: Occurrences
  timeWindow:
    - duration: 28d
      isRolling: true
  objectives:
    - displayName: 可用性 99.9%
      target: 0.999
```

### 3.2 CNCF CloudEvents 1.0 (`cloudevents preview`)

```cloudevents preview
{
  "specversion": "1.0",
  "id": "evt-0001",
  "source": "https://checkout.example.org/orders",
  "type": "org.example.order.confirmed",
  "subject": "order/ord-100",
  "time": "2026-12-01T10:00:00Z",
  "datacontenttype": "application/json",
  "traceparent": "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
  "data": { "orderId": "ord-100", "status": "confirmed" }
}
```

### 3.3 A2A エージェントカード (`a2a-card preview`)

```a2a-card preview
{
  "name": "Sorane Review Agent",
  "description": "文書構造とコンプライアンス仕様を検証するエージェント。",
  "url": "https://agents.example.org/a2a/reviewer",
  "version": "1.0.0",
  "capabilities": { "streaming": true },
  "securitySchemes": {
    "oauth2": { "type": "oauth2", "description": "OAuth 2.1 認証" }
  },
  "skills": [
    {
      "id": "verify-specs",
      "name": "仕様ブロック検証",
      "description": "OSCAL・CSAF・OpenSLO の整合性を確認します。",
      "tags": ["compliance", "slo"]
    }
  ]
}
```

### 3.4 MCP ツール定義 (`mcp-tools preview`)

```mcp-tools preview
{
  "server": { "name": "sorane-docs-mcp", "version": "1.0.0", "protocolVersion": "2025-03-26" },
  "tools": [
    {
      "name": "search_sections",
      "description": "見出しパスを指定して仕様チャンクを検索します。",
      "annotations": { "readOnlyHint": true, "destructiveHint": false },
      "inputSchema": {
        "type": "object",
        "properties": { "query": { "type": "string", "description": "検索クエリ" } },
        "required": ["query"]
      }
    }
  ],
  "resources": [
    { "uri": "docs://index/llms.txt", "name": "Documentation Index", "mimeType": "text/markdown" }
  ]
}
```

### 3.5 AI Bill of Materials (`aibom preview`)

```aibom preview
{
  "bomFormat": "CycloneDX",
  "specVersion": "1.6",
  "version": 1,
  "metadata": {
    "component": { "type": "application", "name": "sorane-doc-assistant", "version": "1.0.0" }
  },
  "components": [
    {
      "type": "machine-learning-model",
      "name": "sorane-spec-classifier",
      "version": "1.2.0",
      "licenses": [{ "license": { "id": "Apache-2.0" } }],
      "modelCard": {
        "modelParameters": { "task": "Document Classification", "architectureFamily": "Transformer" },
        "quantitativeAnalysis": { "performanceMetrics": [{ "type": "f1", "value": "0.95" }] },
        "considerations": {
          "technicalLimitations": ["英語および日本語の技術文書を中心に評価済み。"]
        }
      }
    }
  ]
}
```
