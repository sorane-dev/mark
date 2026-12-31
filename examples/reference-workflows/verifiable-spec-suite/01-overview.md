---
title: Access Gateway Architecture & Normative Requirements
description: Core security invariants and token schema contract for the Access Gateway.
lang: en
spec-id: REF-GW-001
status: stable
maturity: standard
version: "1.0.0"
---

# Access Gateway Architecture {#gw-overview}

## Conformance {#conformance}

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD",
"SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this
document are to be interpreted as described in BCP 14 (RFC 2119, RFC 8174) when,
and only when, they appear in all capitals, as shown here.

## Request Verification Flow {#flow}

```mermaid alt="Client request traversing TLS termination, offline token verifier, and policy gate"
flowchart LR
    Client --> TLS[TLS 1.3 Termination]
    TLS --> Verifier[Offline Token Verifier]
    Verifier --> Policy[FEEL Policy Gate]
    Policy --> Backend[Protected API]
```

## Normative Requirements {#requirements}

:::normative
:::requirement{id=REQ-GW-TLS-001 level=MUST since=1.0.0}
The gateway MUST reject plaintext HTTP requests and enforce TLS 1.3 on all
external listeners.
:::

:::requirement{id=REQ-GW-OFFLINE-002 level=MUST since=1.0.0}
Token verification MUST complete deterministically in memory without outbound
network calls on the request hot path.
:::
:::

## Token Claim Contract {#token-contract}

```json-schema preview src="schemas/token.schema.json"
```
