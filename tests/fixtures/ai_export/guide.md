---
title: Public Administration Spec Guide
description: Machine-readable guide for external partners and AI agents.
section: Guides
vars:
  release: "0.5"
---

# Ignored Title

:::internal-only
Internal triage checklist: DO NOT PUBLISH.
:::

:::redacted
Confidential token rotation key.
:::

:::info[Compliance Note]
Always validate outputs against schema {{vars.release}}.
:::

{{include:snippets/notice.md}}

本ガイドは{機械可読|きかいかどく}な文書公開のための手順{++および追加案内++}{--および廃止事項--}です。

:::tabs
:::tab[CLI] active
Run `sorane-render --ai-markdown guide.md`.
:::
:::tab[HTTP]
Send `Accept: text/markdown` to the preview endpoint.
:::
:::

:::columns 2
:::column
Left column guidance.
:::
:::column
Right column checklist.
:::
:::

```policy
- id: POL-01
  title: Machine Readable Docs
  status: adopted
```

```rust
pub fn render_example() -> &'static str {
    "soraneMark"
}
```
