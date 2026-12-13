## 受付メッセージの構文

```abnf preview rule=Desk-Message alt="受付メッセージの構文図"
Desk-Message = %s"Desk" [ "-" 2*4DIGIT ]
desk-message =/ %i"archive" %x2F 1*ALPHA
unused = "another rule"
```

## 受付通知

```asyncapi preview operation=sendNotice
asyncapi: "3.1.0"
info:
  title: 受付イベント
  version: "1.0.0"
defaultContentType: application/json
channels:
  desk/notice:
    address: desks/{deskId}/notices
    description: 公開する受付通知
    messages:
      Notice:
        $ref: "#/components/messages/Notice"
operations:
  sendNotice:
    action: send
    channel:
      $ref: "#/channels/desk~1notice"
    messages:
      - $ref: "#/channels/desk~1notice/messages/Notice"
  receiveNotice:
    action: receive
    channel:
      $ref: "#/channels/desk~1notice"
components:
  messages:
    Notice:
      name: DeskNotice
      summary: 公開通知
      headers:
        type: object
        properties:
          requestId:
            type: string
      payload:
        $ref: "#/components/schemas/NoticePayload"
      examples:
        - name: 開庁の案内
          payload:
            body: "<script>受付開始</script>"
  schemas:
    NoticePayload:
      type: object
      required: [body]
      properties:
        body:
          type: string
          description: 受付通知の本文
```

## 窓口データの列

```table-schema preview title="窓口データ辞書"
{
  "missingValues": ["", "-"],
  "fields": [
    {"name":"desk_id","title":"窓口 ID","type":"integer","constraints":{"required":true,"minimum":1}},
    {"name":"name","title":"名称","description":"読みやすい公開名"},
    {"name":"area","title":"地域","categories":["東","西"],"missingValues":["未設定"]}
  ],
  "primaryKey":"desk_id",
  "uniqueKeys":[["area","name"]],
  "foreignKeys":[{"fields":"area","reference":{"resource":"areas","fields":"area_code"}}]
}
```

## 使用部品と暗号資産

```cyclonedx preview
{
  "bomFormat":"CycloneDX",
  "specVersion":"1.6",
  "version":1,
  "metadata":{"component":{"type":"application","name":"窓口アプリ","version":"2","bom-ref":"app"}},
  "components":[
    {"type":"library","name":"DeskLib","version":"1.1","bom-ref":"lib","licenses":[{"expression":"MIT OR Apache-2.0"}]},
    {"type":"cryptographic-asset","name":"SHA-256","bom-ref":"hash","description":"整合性確認",
     "cryptoProperties":{"assetType":"algorithm","algorithmProperties":{"primitive":"hash","parameterSetIdentifier":"SHA-256","cryptoFunctions":["digest"]}}}
  ],
  "dependencies":[{"ref":"app","dependsOn":["lib"]},{"ref":"lib","provides":["hash"]}]
}
```

## 公開 RDF の制約

```turtle preview view=shacl lang=ja-JP
@prefix ex: <https://example.org/> .
@prefix sh: <http://www.w3.org/ns/shacl#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .

ex:DeskShape a sh:NodeShape ;
  sh:name "Service desk"@en, "公開窓口"@ja ;
  sh:targetClass ex:Desk ;
  sh:property ex:DeskName, [
    sh:name "連絡先"@ja ;
    sh:path ( ex:contact [sh:alternativePath (ex:email ex:phone)] ) ;
    sh:nodeKind sh:Literal
  ] .

ex:DeskName a sh:PropertyShape ;
  sh:path ex:name ;
  sh:minCount 1 ;
  sh:maxCount 1 ;
  sh:datatype xsd:string ;
  sh:in ( "市役所" "出張所" ) ;
  sh:description "公開する名称 <script>例</script>"@ja .
```
