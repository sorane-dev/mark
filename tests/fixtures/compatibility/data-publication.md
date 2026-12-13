## 数値データ

```chart alt="観測点の散布図"
type: scatter
title: 受付時間と処理件数
series:
  - 窓口: [[10, 2], [15, 4], [20, 5]]
```

```chart alt="所要時間のヒストグラム"
type: histogram
title: 所要時間の分布
bins: 4
series:
  - 分: [5, 6, 8, 9, 10, 12, 12, 15]
```

```chart alt="曜日別ヒートマップ"
type: heatmap
title: 受付件数の変化
categories: [月曜, 火曜, 水曜]
series:
  - 午前: [-4, -2, -1]
  - 午後: [-6, -3, -2]
```

```chart alt="拠点ごとの箱ひげ図"
type: boxplot
title: 拠点ごとの所要時間
categories: [北, 南]
series:
  - 分: [[1, 3, 5, 8, 11], [4, 5, 8, 10, 14]]
```

## 散策路

```gpx preview legend=true attribution="測量例" alt="散策路の地図"
<gpx version="1.1" creator="Sorane" xmlns="http://www.topografix.com/GPX/1/1">
  <wpt lat="35.690" lon="139.690"><name>集合場所</name></wpt>
  <trk><name>散策路</name>
    <trkseg>
      <trkpt lat="35.690" lon="139.690"><ele>45</ele></trkpt>
      <trkpt lat="35.695" lon="139.700"><ele>61</ele></trkpt>
    </trkseg>
    <trkseg>
      <trkpt lat="35.710" lon="139.715"><ele>78</ele></trkpt>
      <trkpt lat="35.715" lon="139.725"><ele>93</ele></trkpt>
    </trkseg>
  </trk>
</gpx>
```

## 公開日程

```icalendar preview from=2026-12-01 to=2027-01-01 timezone=Asia/Tokyo title="12月の案内予定"
BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Sorane//Publication example//JA
BEGIN:VEVENT
UID:meeting@example.org
DTSTAMP:20261101T090000Z
DTSTART;TZID=Asia/Tokyo:20261203T100000
DTEND;TZID=Asia/Tokyo:20261203T110000
RRULE:FREQ=WEEKLY;COUNT=4
EXDATE;TZID=Asia/Tokyo:20261210T100000
RDATE;TZID=Asia/Tokyo:20261212T100000
SUMMARY:公開説明会
LOCATION:第一会議室
END:VEVENT
BEGIN:VEVENT
UID:meeting@example.org
DTSTAMP:20261101T090000Z
RECURRENCE-ID;TZID=Asia/Tokyo:20261217T100000
DTSTART;TZID=Asia/Tokyo:20261217T120000
SUMMARY:公開説明会（変更）
END:VEVENT
BEGIN:VEVENT
UID:meeting@example.org
DTSTAMP:20261101T090000Z
RECURRENCE-ID;TZID=Asia/Tokyo:20261224T100000
STATUS:CANCELLED
END:VEVENT
BEGIN:VEVENT
UID:desk@example.org
DTSTAMP:20261101T090000Z
DTSTART;VALUE=DATE:20261224
DTEND;VALUE=DATE:20261226
SUMMARY:年末の窓口案内
END:VEVENT
END:VCALENDAR
```

## 受付の関係図

```jsoncanvas title="受付の関係図"
{
  "nodes": [
    {"id":"group","type":"group","x":-45,"y":0,"width":560,"height":185,"label":"受付の流れ","color":"5"},
    {"id":"start","type":"text","x":-10,"y":34,"width":190,"height":110,"text":"## 申請\n- 書類を送付\n- 受付番号を確認","color":"#276c81"},
    {"id":"desk","type":"text","x":280,"y":34,"width":190,"height":110,"text":"## 審査\n**担当者** が確認"}
  ],
  "edges":[{"id":"handoff","fromNode":"start","fromSide":"right","toNode":"desk","toSide":"left","label":"引き継ぎ"}]
}
```
