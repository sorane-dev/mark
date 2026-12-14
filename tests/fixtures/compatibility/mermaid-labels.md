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
