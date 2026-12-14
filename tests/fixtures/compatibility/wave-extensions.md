# Wave 1-3 Extensions Compatibility Fixture

## Charts

```chart
type: calendar
title: Daily Activity
start_date: 2026-04-01
end_date: 2026-04-07
days:
  - { date: 2026-04-01, value: 3 }
  - { date: 2026-04-03, value: 7 }
  - { date: 2026-04-06, value: 5 }
```

```chart
type: stat
title: Service KPIs
cards:
  - { label: Requests, value: 1240, delta: 8.5, sparkline: [10, 12, 11, 14] }
  - { label: Latency, value: 42, unit: ms }
```

```chart
type: polar-bar
title: Quarterly Load
categories: [Q1, Q2, Q3, Q4]
series:
  - API: [24, 38, 31, 45]
```

```chart
type: waterfall
title: Cash Flow
steps:
  - { label: Start, value: 100 }
  - { label: Income, value: 50 }
  - { label: Cost, value: -30 }
  - { label: Net, value: 0, total: true }
```

```chart
type: wordcloud
title: Topic Weights
seed: 42
words:
  - { name: rust, value: 90 }
  - { name: wasm, value: 70 }
  - { name: markdown, value: 60 }
```

## Diagrams and Traces

```sql-ddl diagram source=full
CREATE TABLE users (id INT PRIMARY KEY, email TEXT);
CREATE TABLE orders (id INT PRIMARY KEY, user_id INT REFERENCES users(id));
```

```openapi diagram source=full
{"openapi":"3.0.3","paths":{"/items":{"get":{"responses":{"200":{"description":"OK"}}}}},"components":{"schemas":{"Item":{"type":"object","properties":{"id":{"type":"string"},"count":{"type":"integer"}}}}}}
```

```packet
title: Frame Prefix
bits: 16
fields:
  - { name: Version, bits: 4 }
  - { name: Flags, bits: 4 }
  - { name: Length, bits: 8 }
```

```bitfield
packet-beta
title Register Map
bits 8
0-1: "MODE"
2-7: "COUNT"
```

```otel-trace preview
{
  "resourceSpans": [{
    "resource": { "attributes": [{ "key": "service.name", "value": { "stringValue": "edge" } }] },
    "scopeSpans": [{
      "spans": [{
        "traceId": "0af7651916cd43dd8448eb211c80319c",
        "spanId": "span-root",
        "name": "GET /items",
        "kind": 2,
        "startTimeUnixNano": "1710000000000000000",
        "endTimeUnixNano": "1710000000050000000",
        "status": { "code": 1 }
      }]
    }]
  }]
}
```

## Security, Config, DevOps, and Protocols

```sarif preview
{"version":"2.1.0","runs":[{"tool":{"driver":{"name":"Scanner","version":"1.0"}},"results":[{"ruleId":"RULE-1","level":"warning","message":{"text":"Unused variable"}}]}]}
```

```spdx preview
{"spdxVersion":"SPDX-2.3","dataLicense":"CC0-1.0","SPDXID":"SPDXRef-DOCUMENT","name":"demo-app","packages":[{"name":"mark","SPDXID":"SPDXRef-mark","versionInfo":"0.1.0","licenseConcluded":"MIT"}]}
```

```vex preview
{"@context":"https://openvex.dev/ns/v0.2.0","@id":"https://example.org/vex/demo","author":"Security","statements":[{"vulnerability":{"name":"CVE-2026-1000"},"products":[{"@id":"pkg:cargo/demo@0.1.0"}],"status":"fixed","action_statement":"Patched"}]}
```

```http-exchange preview
GET /healthz HTTP/1.1
Host: api.example.org

HTTP/1.1 200 OK
Content-Type: text/plain

ok
```

```jwt preview
eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCIsImtpZCI6ImsxIn0.eyJzdWIiOiJ1c2VyLTQyIiwiaWF0IjoxNzA0MDY3MjAwLCJleHAiOjE3MDQwNzA4MDB9.c2ln
```

```cron preview from=2026-01-01T00:00 count=2
CRON_TZ=UTC
*/15 * * * * /usr/local/bin/poll
@weekly /usr/local/bin/compact
```

```dotenv preview
APP_ENV=production
API_TOKEN=EXAMPLE_MASKED_TOKEN
```

```prometheus preview
# TYPE http_latency_seconds histogram
http_latency_seconds_bucket{le="0.1"} 4
http_latency_seconds_bucket{le="+Inf"} 5
http_latency_seconds_sum 0.42
http_latency_seconds_count 5
# TYPE legacy_counter untyped
legacy_counter 12
```

```json-patch preview
{"target":{"role":"guest"},"patch":[{"op":"replace","path":"/role","value":"admin"}]}
```

```github-actions preview
name: CI
on: [push]
permissions: read-all
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@11d5960a326750d5838078e36cf38b85af677262
      - run: cargo test
```

```docker-compose preview
services:
  app:
    image: ghcr.io/sorane-dev/demo:latest
    ports: ["8080:8080"]
```

```graphql preview
"""Registered user"""
type User {
  id: ID!
  """Recent items"""
  items(limit: Int = 10): [String!]!
}
query FetchUser($id: ID!) {
  user(id: $id) { id }
}
```

```rss preview
<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0"><channel><title>Updates</title><link>https://example.org</link><item><title>v1.0</title><link>https://example.org/v1</link></item></channel></rss>
```
