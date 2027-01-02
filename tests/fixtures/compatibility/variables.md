---
audience: external
vars:
  edition:
    name: 日本語版
    number: 7
  ready: true
...

:::toc

# {{vars.edition.name}}

回次は {{ edition.number }}、公開準備は {{ready}}。未知の {{missing}}。

:::internal-only
# PRIVATE
:::

```json preview
{"edition": "{{edition.name}}", "ready": {{vars.ready}}}
```
