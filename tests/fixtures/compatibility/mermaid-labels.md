# 入力状況

```mermaid
xychart-beta
    title "月別受付件数"
    x-axis [4月, 5月, 6月]
    y-axis "件数" 0 --> 30
    bar [8, 12, 19]
```

```mermaid
xychart
    x-axis [受付前, 確認中, 受付済み]
    line [3, 2, 14]
```

```mermaid
requirementDiagram
requirement receipt {
    id: FORM-01
    text: 受付番号を発行すること
    risk: low
    verifymethod: test
}
element portal {
    type: module
}
portal - satisfies -> receipt
```

```mermaid
sankey
受付,確認中,2
受付,処理済み,14
確認中,"再確認, 必要",1
確認中,処理済み,1
```

```mermaid
gantt
    title 受付日程
    dateFormat YYYY-MM-DD
    todayMarker off
    section 手続
        募集期間 :open, 2026-11-01, 4d
        結果通知 :after open, 2d
```

```mermaid
flowchart TD
    A@{ shape: sm-circ, label: "開始" }
    B@{ shape: fork, label: "分岐" }
    C@{ shape: hourglass, label: "照合" }
    D@{ shape: bolt, label: "送信" }
    E@{ shape: f-circ, label: "合流" }
    F@{ shape: framed-circle, label: "終了" }
    A --> B
    B --> C
    B --> D
    C --> E
    D --> E
    E --> F
```
