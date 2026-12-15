# Diagrams, Charts, Maps, and Specifications Showcase

This example collects visual diagrams, statistical charts, maps, network
bitfields, API/security specifications, and structured data previews.

## Diagrams

```mermaid alt="Intake workflow flowchart"
flowchart LR
  Submit["Submit Form"] --> Validate["Validate"]
  Validate --> Approve["Approve"]
```

```plantuml alt="API sequence diagram"
@startuml
actor Client
participant "Gateway" as GW
Client -> GW: POST /requests
GW --> Client: 202 Accepted
@enduml
```

## Charts and Traces

```chart alt="Monthly request volume chart"
type: bar
title: Monthly Request Volume
categories: [Jan, Feb, Mar, Apr]
series:
  - Web: [120, 145, 160, 190]
  - API: [80, 95, 130, 175]
```

```chart alt="Quarterly delivery roadmap"
type: timeline
title: Release Roadmap
periods:
  - { label: Q1, section: Core, events: ["Parser", "MathML"] }
  - { label: Q2, section: Domain, events: ["Legal Fences", "Infra & Security"] }
```

```otel-trace preview alt="Distributed request trace waterfall"
spans:
  - { id: root, service: edge, name: "GET /portal", start_ms: 0, duration_ms: 48, status: ok }
  - { id: auth, parent: root, service: auth, name: "verify_jwt", start_ms: 4, duration_ms: 12, status: ok }
  - { id: db, parent: root, service: catalog-db, name: "SELECT services", start_ms: 18, duration_ms: 24, status: ok }
```

## Maps, Canvas, Packets, QR, and Link Cards

```geojson alt="Service office GeoJSON map" scale=true north=true
{
  "type": "FeatureCollection",
  "features": [
    {
      "type": "Feature",
      "properties": { "name": "Main Office", "marker-color": "#2563eb" },
      "geometry": { "type": "Point", "coordinates": [139.7671, 35.6812] }
    },
    {
      "type": "Feature",
      "properties": { "name": "Branch", "stroke": "#16a34a" },
      "geometry": { "type": "LineString", "coordinates": [[139.7671, 35.6812], [139.7003, 35.6895]] }
    }
  ]
}
```

```jsoncanvas alt="Review pipeline JSON Canvas"
{
  "nodes": [
    { "id": "grp", "type": "group", "x": -20, "y": -20, "width": 440, "height": 140, "label": "Pipeline", "color": "5" },
    { "id": "draft", "type": "text", "x": 0, "y": 10, "width": 160, "height": 80, "text": "Draft Authoring", "color": "#2563eb" },
    { "id": "pub", "type": "text", "x": 240, "y": 10, "width": 160, "height": 80, "text": "Static HTML + SVG", "color": "#16a34a" }
  ],
  "edges": [
    { "id": "e1", "fromNode": "draft", "fromSide": "right", "toNode": "pub", "toSide": "left", "label": "publish" }
  ]
}
```

```packet alt="Header bit layout packet diagram"
title: Compact Header
bits: 16
fields:
  - { name: Version, bits: 4 }
  - { name: Flags, bits: 4 }
  - { name: PayloadLen, bits: 8 }
```

```qr transparent=light alt="Sorane documentation QR code"
https://sorane.dev
```

```link
url: https://sorane.dev/mark
title: soraneMark Project
description: Rust & WebAssembly Markdown renderer with Sorane extensions
```

## Grammars, Specifications, and Structured Previews

```abnf preview alt="Identifier grammar railroad diagram"
ident = ALPHA *( ALPHA / DIGIT / "-" )
```

```openapi operation=listItems
openapi: 3.0.3
info:
  title: Catalog API
  version: "1.0"
paths:
  /items:
    get:
      operationId: listItems
      summary: List catalog items
      responses:
        "200":
          description: OK
```

```sql-ddl
CREATE TABLE accounts (
  id INT PRIMARY KEY,
  email TEXT NOT NULL
);
```

```sarif preview
{
  "version": "2.1.0",
  "runs": [{
    "tool": { "driver": { "name": "cargo-audit", "rules": [{ "id": "SEC001", "shortDescription": { "text": "Outdated crate" } }] } },
    "results": [{ "ruleId": "SEC001", "level": "warning", "message": { "text": "Upgrade dependency to patched version" } }]
  }]
}
```

```json preview title="Service Configuration"
{"service": "portal", "replicas": 3, "tls": true}
```

```csv preview title="Regional Counters"
Region,Open,Hours
Tokyo,true,09:00-17:00
Osaka,true,09:00-17:00
```
