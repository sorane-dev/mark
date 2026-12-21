---
title: 認証アラートに関するインシデント報告
description: 架空のインシデントを使った時系列、影響範囲、根拠の記載例
lang: ja
tlp: CLEAR
---

# 認証アラートに関するインシデント報告

**共有区分** TLP:CLEAR

## 概要と影響

**事案 ID** IR-2026-014　 **報告日** 2026-12-16　 **状態** 封じ込めと復旧確認済み

例示ポータルの認証アラートを受け、運用担当がテストアカウント１件を一時停止した。サービス停止はなかった（[E-06](#sec:evidence)）。顧客データへのアクセスは、下表に示す監査記録の範囲内では確認されていない。この報告書は架空の事例を使った記載例。

| 項目 | 範囲と結果 |
| --- | --- |
| サービス | 例示ポータル・認証基盤。停止 0 分（状態監視、09:00–10:00 JST） |
| アカウント | 調査対象 1 件のうち停止措置 1 件。対象はテストアカウント |
| 顧客データ | 例示ポータルの監査記録でアクセスを確認せず（09:00–10:00 JST）。他サービスおよび対象時間帯の外は調査対象外 |
| 現在の状態 | 対象アカウントは停止を継続。09:42 JST に別のテストアカウントで正常な認証を確認（[E-04](#sec:evidence)） |

### 調査対象の構成

```d2 caption="調査対象のシステム" alt="例示ポータルは認証基盤に依存し、運用窓口は認証基盤から通知を受ける。"
direction: right
portal: 例示ポータル {width: 126}
auth: 認証基盤 {width: 104}
ops: 運用窓口 {width: 104}
portal -> auth: 認証
auth -> ops: アラート
```

:::pagebreak

## 発見から復旧までの時系列

[監査ログのアラート](#event-PUB-02)で発見した。原記録の時刻は日本標準時（UTC+09:00）。図の行は発生順で、行間は経過時間を表さない。

```incident format=csv layout=diagram table=true lang=ja title="対応記録" caption="対応の時系列" alt="認証基盤と運用の二つのレーンで、発生・検知・封じ込め・復旧を順に示す。詳細は図の下の表を参照。"
time,system,phase,summary,certainty,precision,id,evidence
2026-12-14T09:42:00+09:00,運用,復旧,別アカウントで認証確認,確認済み,分,PUB-04,E-04
2026-12-14T09:12:00+09:00,認証基盤,発生,通常と異なる認証を観測,推定,約1分,PUB-01,E-01
2026-12-14T09:14:30+09:00,運用,検知,監査アラートを受信,確認済み,秒,PUB-02,E-02
2026-12-14T09:19:00+09:00,認証基盤,封じ込め,対象アカウントを停止,確認済み,分,PUB-03,E-03
```

:::pagebreak

## 根拠台帳 {#sec:evidence}

時刻は 2026-12-14 JST。採取時刻は報告用の記録を取り出した時刻。

| ID | 取得元 | 対象時点・期間 | 採取時刻 |
| --- | --- | --- | --- |
| E-01 | 認証基盤の監査ログ集計 | 09:12 頃の認証記録 | 10:05 |
| E-02 | 運用通知の受信記録 | 09:14:30 | 10:06 |
| E-03 | アカウント停止の変更履歴 | 09:19 | 10:08 |
| E-04 | 運用の動作確認記録 | 09:42 | 10:10 |
| E-05 | テスト端末の DNS 観測ログ | 09:12、対象ドメインの観測 1 件 | 10:12 |
| E-06 | ポータルのアクセス監査記録・状態監視 | 09:00–10:00 | 10:15 |

## 対応判断 {#sec:decisions}

| 判断 | 根拠と理由 |
| --- | --- |
| [09:19 JST・対象アカウントを一時停止](#event-PUB-03) | [E-01・E-02](#sec:evidence)。通常と異なる認証と監査アラートを確認し、追加調査中の利用を止めた。変更操作は E-03 に記録 |
| [09:42 JST・サービスの稼働を確認](#event-PUB-04) | [E-04](#sec:evidence)。別アカウントで認証が成功した。調査対象のアカウントは停止を継続 |

## 再発防止策 {#follow-up}

| ID | 対応 | 担当 | 期限 | 状態 | 完了条件 |
| --- | --- | --- | --- | --- | --- |
| A01 | アラートの通知経路と引き継ぎ手順を点検 | 運用 | 2026-12-22 | 未着手 | 訓練通知を一次担当が受領し、代替担当への引き継ぎまで記録 |
| A02 | テストアカウントの利用と停止手順を見直す | 認証基盤 | 2026-12-25 | 未着手 | 管理台帳を照合し、停止後も別アカウントで正常に認証できることを確認 |

:::pagebreak

## 対応経過

```mermaid caption="検知から復旧確認まで" alt="認証基盤のアラートを運用担当が受領し、対応チケットに判断を記録。認証基盤から復旧確認結果を受領する。"
sequenceDiagram
    participant A as 認証基盤
    participant O as 運用担当
    participant R as 対応記録
    A->>O: 監査アラート
    O->>R: 対応判断を記録
    O->>A: 対象アカウントを停止
    A-->>O: 復旧確認結果
```

## 観測と分析の関係 {#stix-evidence}

テスト端末の DNS 観測ログ [E-05](#sec:evidence) から、09:12 JST のドメイン観測を確認した。分析担当はこの観測を調査対象の指標に結び付け、照合結果を追加調査の材料にした。アカウントを停止した判断は [対応判断](#sec:decisions) に記載する。

[O-01](#sec:stix-appendix) は観測 1 件、[I-01](#sec:stix-appendix) は調査対象のドメイン指標、[S-01](#sec:stix-appendix) は両者を関連付けた記録 1 件を示す。

```d2 caption="観測・関連付け・指標" alt="S-01 は O-01 を根拠となる観測として参照し、I-01 を関連付けた指標として参照する。"
direction: right
sighting: S-01　Sighting {width: 180}
observation: O-01　観測データ {width: 176}
indicator: I-01　調査対象の指標 {width: 176}
sighting -> observation: 根拠となる観測
sighting -> indicator: 関連付けた指標
```

:::pagebreak

## 付録　STIX 2.1 参照表 {#sec:stix-appendix}

| 参照番号 | 種別 | 正式な STIX ID |
| --- | --- | --- |
| O-01 | Observed Data | observed-data--da4284ce-eecf-4d3b-843e-a873e8a0f4cd |
| I-01 | Indicator | indicator--f7520ad2-90e7-4378-a088-6400e3a77910 |
| S-01 | Sighting | sighting--139ee9ca-089d-4b1c-9ac2-619afa04c345 |
| V-01 | Domain Name | domain-name--e45d5cdf-279f-4823-8bd5-d5cbd852fc52 |

公開用の合成データ。以下の時刻は UTC。

```stix preview layout=tree
{
  "type": "bundle",
  "id": "bundle--94ac8c75-3dc1-46d3-8960-e032b71c2188",
  "objects": [
    {
      "type": "indicator", "spec_version": "2.1",
      "id": "indicator--f7520ad2-90e7-4378-a088-6400e3a77910",
      "created": "2026-12-14T00:15:00Z", "modified": "2026-12-14T00:15:00Z",
      "name": "調査対象ドメイン", "pattern_type": "stix",
      "pattern": "[domain-name:value = 'login-check.example']",
      "valid_from": "2026-12-14T00:15:00Z"
    },
    {
      "type": "domain-name", "spec_version": "2.1",
      "id": "domain-name--e45d5cdf-279f-4823-8bd5-d5cbd852fc52",
      "value": "login-check.example"
    },
    {
      "type": "observed-data", "spec_version": "2.1",
      "id": "observed-data--da4284ce-eecf-4d3b-843e-a873e8a0f4cd",
      "created": "2026-12-14T00:16:00Z", "modified": "2026-12-14T00:16:00Z",
      "first_observed": "2026-12-14T00:12:00Z", "last_observed": "2026-12-14T00:12:00Z",
      "number_observed": 1, "object_refs": ["domain-name--e45d5cdf-279f-4823-8bd5-d5cbd852fc52"]
    },
    {
      "type": "sighting", "spec_version": "2.1",
      "id": "sighting--139ee9ca-089d-4b1c-9ac2-619afa04c345",
      "created": "2026-12-14T00:17:00Z", "modified": "2026-12-14T00:17:00Z",
      "sighting_of_ref": "indicator--f7520ad2-90e7-4378-a088-6400e3a77910",
      "observed_data_refs": ["observed-data--da4284ce-eecf-4d3b-843e-a873e8a0f4cd"],
      "count": 1
    }
  ]
}
```

:::internal-only

## 社内向けの補足

チケット参照は `TRAINING-IR-PRIVATE-001`。架空の値で、外部共有版の検査に使える。

```postmortem format=jsonl layout=diagram lang=ja source=full caption="社内記録の付記" alt="対応中に社内チケットの保管先を確認した時刻"
{"datetime":"2026-12-14T09:21:00+09:00","message":"社内チケット保管先","evidence":"TRAINING-IR-PRIVATE-001","system":"運用"}
```

:::
