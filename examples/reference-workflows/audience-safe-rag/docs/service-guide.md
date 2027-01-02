---
title: 電子申請サポート窓口ガイド
description: 公開向け案内と庁内・社内運用手順を単一ソースで管理するリファレンス文書。
lang: ja
audience: internal
---

# 電子申請サポート窓口ガイド {#top}

:::toc

## 利用者向け案内 {#public-guide}

本サービスは 24 時間オンライン申請を受け付けています[^hours]。
一次受付の連絡先メモ: [redacted: 庁内直通 03-5555-0199（障害エスカレーション用）]

| 申請区分 | 標準処理期間 | 手数料 |
| --- | --- | --- |
| 新規申請 | 5 営業日 | 無料 |
| 更新申請 | 3 営業日 | 無料 |
| 再発行 | 7 営業日 | 500 円 |

## 環境設定サンプル（シークレット自動マスク） {#env-sample}

```dotenv preview
SERVICE_NAME=portal-gateway
SESSION_TTL_SECONDS=1800
ADMIN_API_KEY=sorane_demo_secret_token_9876543210
```

:::internal-only
## 庁内障害対応ランブック（非公開） {#internal-runbook}

障害発生時は内部管理コンソール `https://ops.internal.example` でキュー滞留数を確認し、
オンコール担当者へ通知してください。この見出しと本文は `--profile public` の HTML・TOC・RAG チャンクから完全に除外されます。
:::

[^hours]: 定期メンテナンス（毎月第 3 日曜 02:00–05:00）を除きます。
