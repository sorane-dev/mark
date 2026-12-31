---
title: Access Policy Decision Logic
description: Executable-free FEEL decision table verified in CI with embedded test cases.
lang: en
spec-id: REF-GW-002
status: stable
maturity: standard
version: "1.0.0"
---

# Access Policy Decision Logic {#gw-policy}

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD",
"SHOULD NOT", "RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this
document are to be interpreted as described in BCP 14 (RFC 2119, RFC 8174) when,
and only when, they appear in all capitals, as shown here.

## Role & MFA Authorization Table {#authz-table}

:::normative
:::requirement{id=REQ-GW-MFA-003 level=MUST since=1.0.0}
Administrative callers MUST present an `mfa_verified = true` claim before
receiving an `allow` decision.
:::
:::

```decision-table id=DT-GW-AUTHZ
id: DT-GW-AUTHZ
title: Gateway Authorization Policy
hit_policy: FIRST
inputs: [role, mfa_verified]
outputs: [decision]
rules:
  - id: R-ADMIN-MFA
    when: ["\"admin\"", "true"]
    then: [allow]
  - id: R-ADMIN-DENY
    when: ["\"admin\"", "false"]
    then: [deny]
  - id: R-OPERATOR-MFA
    when: ["\"operator\"", "true"]
    then: [allow]
  - id: R-READER
    when: ["\"reader\"", "-"]
    then: [allow]
  - id: R-FALLBACK
    when: ["-", "-"]
    then: [deny]
test_cases:
  - id: TC-ADMIN-ALLOW
    inputs: { role: "admin", mfa_verified: true }
    expected: allow
  - id: TC-ADMIN-BLOCK
    inputs: { role: "admin", mfa_verified: false }
    expected: deny
  - id: TC-READER-ALLOW
    inputs: { role: "reader", mfa_verified: false }
    expected: allow
```
