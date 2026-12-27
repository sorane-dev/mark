---
title: デジタル ID・PQC・セキュリティ・運用設計書ショーケース
description: EBNF/CDDL 文法図、X.509/SD-JWT/COSE/DID/VC、security.txt/OSV/Sigma/AWS IAM、GitLab CI/GitHub Actions/Compose/K8s/WireGuard/OTel Collector の構成図、SSH/Prom rules、OpenAPI Overlay/OpenRPC、VPAT を網羅した実行可能サンプル。
lang: ja
author: soraneMark Team
date: 2026-12-27
updated: 2026-12-27
---

# デジタル ID・PQC・セキュリティ・運用設計書ショーケース

本サンプルは、標準化プロトコル（EBNF / CDDL）、PKI・デジタルアイデンティティ（X.509 / SD-JWT / COSE / DID / VC）、セキュリティ運用（`security.txt` / OSV / Sigma / AWS IAM）、インフラ・CI/CD・可観測性（GitLab CI / GitHub Actions / Docker Compose / Kubernetes / WireGuard / SSH / OpenTelemetry Collector / Prometheus Rules）、API 拡張（OpenAPI Overlay / OpenRPC）、アクセシビリティ適合報告（VPAT / ACR）を 1 ファイルでプレビュー・静的監査・SVG 図示する総合例です。

## 1. 標準プロトコル文法とスキーマ（EBNF / CDDL）

### 1.1 EBNF 鉄道図 (`ebnf preview`)

```ebnf preview rule=credential_uri alt="Credential URI の EBNF 構文図"
credential_uri = "did:" , method , ":" , id_char , { id_char } ;
method ::= [a-z0-9]+ ;
id_char ::= [a-zA-Z0-9] | "." | "-" | "_" ;
```

### 1.2 CDDL スキーマ表と依存関係図 (`cddl preview`)

```cddl preview
wallet-envelope = {
  version: uint,
  issuer: uri,
  payload: credential-body,
}
credential-body = {
  subject: tstr .size (1..128),
  claims: [ + claim-item ],
}
claim-item = (
  key: tstr,
  value: any,
)
```

```cddl preview layout=diagram alt="CDDL 型依存関係図" caption="CDDL ルール依存関係 SVG"
wallet-envelope = {
  version: uint,
  payload: credential-body,
}
credential-body = {
  claims: [ + claim-item ],
}
claim-item = ( key: tstr, value: any )
```

## 2. PKI・PQC・デジタルアイデンティティ（X.509 / SD-JWT / COSE / DID / VC）

### 2.1 X.509 証明書検査 (`x509 preview`)

```x509 preview
-----BEGIN CERTIFICATE-----
MIHhMIHKoAMCAQICBCAmEicwCwYJYIZIAWUDBAMSMB0xGzAZBgNVBAMMElNvcmFu
ZSBQUUMgUm9vdCBDQTAeFw0yNjAxMDEwMDAwMDBaFw0yNjEyMzEyMzU5NTlaMCAx
HjAcBgNVBAMMFXdhbGxldC5zb3JhbmUuZXhhbXBsZTAbMBMGByqGSM49AgEGCCqG
SM49AwEHAwQABKq7ozIwMDAMBgNVHRMEBTADAQEAMCAGA1UdEQQZMBeCFXdhbGxl
dC5zb3JhbmUuZXhhbXBsZTALBglghkgBZQMEAxIDBQDerb7v
-----END CERTIFICATE-----
```

### 2.2 SD-JWT 選択的開示検査 (`sd-jwt preview`)

```sd-jwt preview
eyJhbGciOiJFUzI1NiIsInR5cCI6ImRjK3NkLWp3dCJ9.eyJpc3MiOiJodHRwczovL2lzc3Vlci5zb3JhbmUuZXhhbXBsZSIsInN1YiI6ImRpZDp3ZWI6aG9sZGVyLnNvcmFuZS5leGFtcGxlIiwidmN0IjoiaHR0cHM6Ly9jcmVkZW50aWFscy5zb3JhbmUuZXhhbXBsZS9yZXNpZGVudC1jYXJkL3YxIiwiaWF0IjoxNzY3MjI1NjAwLCJleHAiOjE3OTg3NjE2MDAsIl9zZF9hbGciOiJzaGEtMjU2IiwiX3NkIjpbIkNkSFdRSjE5TmxZS0F3UDU1R3dDNzJNUk1Kc3JYZElJWnF1cS13d0kyYTQiXX0.MEUCIQDxSampleSignaturePlaceholder~WyIyR0xDNDJzS1F2ZUNmR1ppQlBOVEZnIiwiZ2l2ZW5fbmFtZSIsIkhhbmFrbyJd~
```

### 2.3 CBOR CWT / COSE_Sign1 検査 (`cwt preview`)

```cwt preview
d83dd28444a1013830a10444707163315827a201781d68747470733a2f2f6973737565722e736f72616e652e6578616d706c65041a6b36ec8044cafebabe
```

### 2.4 W3C DID Document と Verifiable Credential (`did preview` / `vc preview`)

```did preview
{
  "id": "did:web:issuer.sorane.example",
  "verificationMethod": [
    {
      "id": "did:web:issuer.sorane.example#key-1",
      "type": "JsonWebKey2020",
      "controller": "did:web:issuer.sorane.example",
      "publicKeyJwk": { "kty": "EC", "crv": "P-256", "x": "abc", "y": "def" }
    }
  ],
  "assertionMethod": ["did:web:issuer.sorane.example#key-1"],
  "service": [
    {
      "id": "did:web:issuer.sorane.example#status",
      "type": "StatusList2021",
      "serviceEndpoint": "https://issuer.sorane.example/status/1"
    }
  ]
}
```

```vc preview
{
  "@context": ["https://www.w3.org/ns/credentials/v2"],
  "id": "urn:uuid:7c9e6679-7425-40de-944b-e07fc1f90ae7",
  "type": ["VerifiableCredential", "ResidentCardCredential"],
  "issuer": "did:web:issuer.sorane.example",
  "validFrom": "2026-01-01T00:00:00Z",
  "validUntil": "2027-01-01T00:00:00Z",
  "credentialSubject": {
    "id": "did:web:holder.sorane.example",
    "municipality": "Chiyoda-ku"
  },
  "credentialStatus": {
    "id": "https://issuer.sorane.example/status/1#42",
    "type": "BitstringStatusListEntry"
  },
  "proof": {
    "type": "DataIntegrityProof",
    "cryptosuite": "ecdsa-rdfc-2019",
    "verificationMethod": "did:web:issuer.sorane.example#key-1"
  }
}
```

## 3. セキュリティ運用・脆弱性・クラウド IAM

### 3.1 RFC 9116 `security.txt` (`security-txt preview`)

```security-txt preview
Contact: mailto:security@sorane.example
Contact: https://sorane.example/security/report
Canonical: https://sorane.example/.well-known/security.txt
Policy: https://sorane.example/security/policy
Preferred-Languages: ja, en
Expires: 2027-12-31T23:59:59Z
```

### 3.2 OSV 脆弱性アドバイザリ (`osv preview`)

```osv preview
{
  "schema_version": "1.6.0",
  "id": "GHSA-2026-sorane-0001",
  "modified": "2026-12-20T00:00:00Z",
  "published": "2026-12-19T00:00:00Z",
  "summary": "Unbounded header recursion in sample parser",
  "aliases": ["CVE-2026-50001"],
  "severity": [
    { "type": "CVSS_V3", "score": "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:N/A:H" }
  ],
  "affected": [
    {
      "package": {
        "ecosystem": "crates.io",
        "name": "sample-parser",
        "purl": "pkg:cargo/sample-parser"
      },
      "ranges": [
        { "type": "SEMVER", "events": [{ "introduced": "0.1.0" }, { "fixed": "0.4.2" }] }
      ]
    }
  ]
}
```

### 3.3 Sigma 検知ルール (`sigma preview`)

```sigma preview
title: Unauthorized KMS Key Export Attempt
id: 9b1deb4d-3b7d-4bad-9bdd-2b0d7b3dcb6d
status: stable
level: high
author: Sorane SOC
date: 2026-12-20
tags:
  - attack.credential_access
  - attack.t1552.004
logsource:
  product: aws
  service: cloudtrail
detection:
  selection:
    eventSource: kms.amazonaws.com
    eventName:
      - ScheduleKeyDeletion
      - DisableKey
  condition: selection
falsepositives:
  - Planned key rotation maintenance window
```

### 3.4 AWS IAM ポリシー監査 (`aws-iam preview`)

```aws-iam preview
{
  "Version": "2012-10-17",
  "Id": "WalletSigningPolicy",
  "Statement": [
    {
      "Sid": "SignCredentialsOnly",
      "Effect": "Allow",
      "Action": ["kms:Sign", "kms:GetPublicKey"],
      "Resource": "arn:aws:kms:ap-northeast-1:123456789012:key/wallet-signing",
      "Condition": {
        "StringEquals": { "aws:RequestedRegion": "ap-northeast-1" }
      }
    }
  ]
}
```

## 4. CI/CD・インフラ構成図・ネットワーク・可観測性

### 4.1 GitLab CI パイプライン DAG (`gitlab-ci preview layout=diagram`)

```gitlab-ci preview layout=diagram alt="GitLab CI パイプライン依存関係図"
stages:
  - build
  - test
  - deploy
build_api:
  stage: build
  image: rust:1.96-slim
  script:
    - cargo build --release
test_unit:
  stage: test
  image: rust:1.96-slim
  needs: [build_api]
  script:
    - cargo test
deploy_prod:
  stage: deploy
  image: alpine:3.21
  needs: [test_unit]
  script:
    - ./scripts/deploy.sh
```

### 4.2 GitHub Actions・Docker Compose・Kubernetes 構成図 (`layout=diagram`)

```github-actions preview layout=diagram alt="GitHub Actions ジョブ依存関係図"
name: Release Checks
on: [push]
jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - run: cargo clippy -- -D warnings
  test:
    runs-on: ubuntu-latest
    needs: [lint]
    steps:
      - run: cargo test
  package:
    runs-on: ubuntu-latest
    needs: [test]
    steps:
      - run: ./wasm/build.sh dist/
```

```docker-compose preview layout=diagram alt="Docker Compose サービス依存関係図"
services:
  gateway:
    image: nginx:1.27
    ports: ["8443:443"]
    depends_on: [wallet-api]
  wallet-api:
    image: sorane/wallet-api:1.2.0
    depends_on: [postgres]
  postgres:
    image: postgres:16-alpine
```

```k8s preview layout=diagram alt="Kubernetes 4層トポロジ図"
apiVersion: networking.k8s.io/v1
kind: Ingress
metadata:
  name: wallet-ingress
spec:
  rules:
    - http:
        paths:
          - path: /
            pathType: Prefix
            backend:
              service:
                name: wallet-svc
                port:
                  number: 443
---
apiVersion: v1
kind: Service
metadata:
  name: wallet-svc
spec:
  selector:
    app: wallet-api
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: wallet-deploy
spec:
  template:
    metadata:
      labels:
        app: wallet-api
    spec:
      containers:
        - name: api
          image: sorane/wallet-api:1.2.0
          envFrom:
            - configMapRef:
                name: wallet-config
---
apiVersion: v1
kind: ConfigMap
metadata:
  name: wallet-config
data:
  LOG_LEVEL: info
```

### 4.3 WireGuard トポロジと SSH クライアント設定 (`wireguard preview` / `ssh-config preview`)

```wireguard preview layout=diagram alt="WireGuard トンネルトポロジ図"
[Interface]
PrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=
Address = 10.20.0.1/24
ListenPort = 51820

# Tokyo Management Bastion
[Peer]
PublicKey = BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=
PresharedKey = CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=
AllowedIPs = 10.20.0.10/32
Endpoint = bastion.sorane.example:51820
PersistentKeepalive = 25
```

```ssh-config preview
Host wallet-bastion
  HostName 198.51.100.20
  User ops
  Port 2222
  IdentityFile ~/.ssh/id_ed25519
  IdentitiesOnly yes
```

### 4.4 OpenTelemetry Collector パイプラインと Prometheus ルール (`otel-collector preview` / `prom-rules preview`)

```otel-collector preview layout=diagram alt="OpenTelemetry Collector パイプライン図"
receivers:
  otlp: {}
processors:
  memory_limiter: {}
  batch: {}
exporters:
  otlphttp:
    endpoint: https://otel.sorane.example:4318
service:
  pipelines:
    traces:
      receivers: [otlp]
      processors: [memory_limiter, batch]
      exporters: [otlphttp]
```

```prom-rules preview
groups:
  - name: wallet-slo
    rules:
      - alert: WalletIssuanceLatencyHigh
        expr: histogram_quantile(0.99, rate(issuance_duration_seconds_bucket[5m])) > 0.5
        for: 5m
        labels:
          severity: warning
        annotations:
          summary: Credential issuance p99 latency exceeds 500ms
```

## 5. API 拡張とアクセシビリティ適合報告（OpenAPI Overlay / OpenRPC / VPAT）

### 5.1 OpenAPI Overlay と OpenRPC (`openapi-overlay preview` / `openrpc preview`)

```openapi-overlay preview
overlay: "1.0.0"
info:
  title: Public Portal Redaction Overlay
  version: "1.0.0"
extends: https://wallet.sorane.example/openapi.yaml
actions:
  - target: $.paths['/internal/metrics']
    remove: true
    description: Remove internal metrics endpoint from public docs
  - target: $.info
    update:
      x-audience: external
    description: Mark specification as external edition
```

```openrpc preview
openrpc: "1.3.2"
info:
  title: Wallet Signing RPC
  version: "1.0.0"
methods:
  - name: wallet.issueCredential
    summary: Issue an SD-JWT or COSE verifiable credential
    params:
      - name: subjectDid
        required: true
        schema:
          type: string
    result:
      name: token
      schema:
        type: string
    errors:
      - code: -32001
        message: Unauthorized issuer
```

### 5.2 アクセシビリティ適合性報告 (`vpat`)

```vpat
product: Sorane Wallet Portal
version: "2.0.0"
standard: JIS X 8341-3:2016 / WCAG 2.2 AA
report_date: "2026-12-27"
criteria:
  - id: "1.1.1"
    name: 非テキストコンテンツ
    level: A
    conformance: Supports
    remarks: すべての SVG 図表に alt 属性と構造化キャプションを付与済み。
  - id: "1.4.3"
    name: コントラスト（最低限）
    level: AA
    conformance: Supports
    remarks: DADS v2 ライト・ダーク両テーマで 4.5:1 以上を検証済み。
  - id: "2.4.7"
    name: フォーカスの可視化
    level: AA
    conformance: Supports
    remarks: キーボード操作時のフォーカスリングを全要素に適用済み。
```
