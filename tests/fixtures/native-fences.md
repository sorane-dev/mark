# 申請の設計

```mermaid alt="受付の業務フロー"
flowchart LR
  A["申請"] --> B["受付"]
```

```plantuml alt="受付のやりとり"
@startuml
actor Applicant as A
participant "窓口" as B
A -> B: 申請
B --> A: 受付番号
@enduml
```

```puml
@startuml
class Applicant {
  +name: String
}
class Application
Applicant --> Application
@enduml
```

```bpmn-yaml alt="受付の工程"
process: { id: intake, name: 受付 }
lanes:
  - { id: office, name: 窓口 }
nodes:
  - { id: start, type: startEvent, lane: office }
  - { id: desk, type: exclusiveGateway, name: 書類確認, lane: office, default: retry }
  - { id: finish, type: endEvent, lane: office }
  - { id: return, type: userTask, name: 差し戻し, lane: office }
flows:
  - { from: start, to: desk }
  - { from: desk, to: finish, name: 受理, condition: "missing < 1" }
  - { id: retry, from: desk, to: return, name: 取り直し }
```

```bpmn
<bpmn:definitions xmlns:bpmn="http://www.omg.org/spec/BPMN/20100524/MODEL"
  xmlns:bpmndi="http://www.omg.org/spec/BPMN/20100524/DI"
  xmlns:dc="http://www.omg.org/spec/DD/20100524/DC"
  xmlns:di="http://www.omg.org/spec/DD/20100524/DI">
  <bpmn:process id="intake">
    <bpmn:startEvent id="start" name="受付"/>
    <bpmn:userTask id="review" name="審査"/>
    <bpmn:sequenceFlow id="edge" sourceRef="start" targetRef="review"/>
  </bpmn:process>
  <bpmndi:BPMNDiagram>
    <bpmndi:BPMNPlane bpmnElement="intake">
      <bpmndi:BPMNShape bpmnElement="start"><dc:Bounds x="-10" y="40" width="36" height="36"/></bpmndi:BPMNShape>
      <bpmndi:BPMNShape bpmnElement="review"><dc:Bounds x="76" y="28" width="100" height="60"/></bpmndi:BPMNShape>
      <bpmndi:BPMNEdge bpmnElement="edge"><di:waypoint x="26" y="58"/><di:waypoint x="76" y="58"/></bpmndi:BPMNEdge>
    </bpmndi:BPMNPlane>
  </bpmndi:BPMNDiagram>
</bpmn:definitions>
```

```chart alt="月ごとの申請数"
type: column
title: 申請件数
categories: [1月, 2月]
series:
- 申請: [5, 8]
```

```dot
digraph { A [label="申請"]; A -> B; }
```

```d2
request: Request
desk: Desk
request -> desk: Submit
```

```dbml
Table applicant {
  id int [pk]
}
Table submission {
  id int [pk]
  applicant_id int [ref: > applicant.id]
}
```

```ascii-art
+-------+
| Start |---> End
+-------+
```

```wavedrom
{signal: [
  {name: 'clk', wave: 'p.....'},
  {name: 'req', wave: '01..0.'}
]}
```

```qr
https://example.org/intake
```

```svg alt="赤い矩形"
<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20"><rect width="30" height="20" fill="red"/></svg>
```

```link title="申請窓口"
https://example.org/intake
```

```openapi operation=submit
openapi: 3.1.0
info: {title: 受付API}
paths:
  /submit:
    post:
      operationId: submit
      summary: 受付を記録
      parameters:
        - {$ref: '#/components/parameters/Locale'}
      requestBody: {$ref: '#/components/requestBodies/Intake'}
      responses:
        '201': {$ref: '#/components/responses/Receipt'}
        '400': {$ref: 'https://example.invalid/api.yaml#/error'}
  /results:
    get: {operationId: list, summary: 非表示の操作}
components:
  parameters:
    Locale: {name: locale, in: query, schema: {type: string}}
  requestBodies:
    Intake:
      required: true
      content:
        application/json: {schema: {$ref: '#/components/schemas/Entry'}}
  responses:
    Receipt:
      description: 受付完了
      content:
        application/json: {schema: {$ref: '#/components/schemas/Entry'}}
  schemas:
    Entry: {$ref: '#/components/schemas/%E7%94%B3%E8%AB%8B~1ID'}
    '申請/ID': {type: object}
```

```json-schema
title: 受付状態
type: object
required: [status]
properties:
  status: {$ref: '#/$defs/status'}
  cycle: {$ref: '#/$defs/loop'}
$defs:
  status: {$ref: '#/$defs/actual'}
  actual: {type: string, enum: [accepted, rejected], description: 審査の状態}
  loop: {$ref: '#/$defs/loop'}
```

```gherkin tag=REQ_014
# language: ja
@REQ_014
機能: 申請受付

  シナリオ: 申請を提出
    前提 受付窓口が開いている
    もし 申請を提出する
    ならば 受付番号を受け取る
```

```decision-table
title: 受付の可否
hit_policy: FIRST
inputs: [本人確認, 書類]
outputs: [結果]
rules:
  - when: [true, true]
    then: [受付]
```

```dmn decision=intake
<definitions xmlns="https://www.omg.org/spec/DMN/20230324/MODEL/">
  <decision id="intake" name="受付">
    <decisionTable hitPolicy="FIRST">
      <input label="書類"/>
      <output name="結果"/>
      <rule><inputEntry><text>submitted</text></inputEntry><outputEntry><text>accept</text></outputEntry></rule>
    </decisionTable>
  </decision>
</definitions>
```

```traceability
title: 申請の追跡
requirements:
  - id: REQ_014
    title: 受付番号を付ける
    decisions: ["design.md#014"]
    tests: ["acceptance.feature#REQ_014"]
```

```structurizr view=Intake
{
  "model": {
    "people": [{"id": "1", "name": "申請者", "relationships": [
      {"id": "3", "sourceId": "1", "destinationId": "2", "description": "申請する"}
    ]}],
    "softwareSystems": [{"id": "2", "name": "受付システム"}]
  },
  "views": {"systemContextViews": [{"key": "Intake", "elements": [{"id": "1"}, {"id": "2"}]}]}
}
```

```sql-ddl dialect=sqlite table=application
CREATE TABLE application (id INTEGER PRIMARY KEY, receipt TEXT NOT NULL UNIQUE);
CREATE INDEX ix_receipt ON application(receipt);
CREATE TABLE unrelated (id INTEGER);
```

```browser html width=320 height=180 alt="受付フォームの例"
<style>
body { background: #f0f9ff; margin: 0; }
main { display: flex; gap: 12px; padding: 20px; }
button { padding: 8px; }
</style>
<main><label>Application <input value="A-001"></label><button>Send</button></main>
```

```raci
title: 受付の担当
tasks:
- task: 受付番号を発行する
  responsible: 窓口
  accountable: 審査担当
```

```csv
ID,窓口
001,受付
```
