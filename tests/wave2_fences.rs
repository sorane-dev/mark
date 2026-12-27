// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "standard-fences")]

use sorane_mark::{RenderOptions, Renderer, Theme, extract_specs, render, render_fence_svg};

#[test]
fn gitlab_ci_wireguard_and_ssh_config_render_audit_and_diagram() {
    let md = r#"
```gitlab-ci preview
stages:
  - build
  - test
variables:
  API_TOKEN: "plain-secret-value"
build_app:
  stage: build
  image: rust:latest
  script:
    - cargo build
test_app:
  stage: test
  image: rust:1.96
  needs:
    - build_app
    - nonexistent_job
  only:
    - main
  script:
    - cargo test
```

```wireguard preview source=full
[Interface]
PrivateKey = AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=
Address = 10.0.0.1/24
ListenPort = 51820

# Office Gateway
[Peer]
PublicKey = BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB=
PresharedKey = CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=
AllowedIPs = 0.0.0.0/0
Endpoint = vpn.example.org:51820
PersistentKeepalive = 25
```

```ssh-config preview
Host prod-bastion
  HostName 198.51.100.10
  User ops
  ForwardAgent yes
  StrictHostKeyChecking no
  Ciphers aes128-cbc
```
"#;
    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);

    // GitLab CI
    assert!(doc.html.contains("build_app"));
    assert!(doc.html.contains("Hardcoded secret variable"));
    assert!(doc.html.contains("Unpinned job container image"));
    assert!(doc.html.contains("Undefined needs dependency"));
    assert!(doc.html.contains("Legacy only/except syntax"));
    assert!(!doc.html.contains("plain-secret-value"));

    // WireGuard
    assert!(doc.html.contains("Office Gateway"));
    assert!(doc.html.contains("PrivateKey present in WireGuard config"));
    assert!(doc.html.contains("Full-tunnel default route"));
    assert!(
        !doc.html
            .contains("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
    );
    assert!(
        !doc.html
            .contains("CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC=")
    );

    // SSH Config
    assert!(doc.html.contains("prod-bastion"));
    assert!(doc.html.contains("SSH agent forwarding enabled"));
    assert!(doc.html.contains("Host key verification disabled"));
    assert!(doc.html.contains("Legacy/weak SSH cryptography"));

    // SVG diagram layouts for gitlab-ci and wireguard
    let gl_svg = render_fence_svg(
        "stages: [build, test]\nbuild: { stage: build, script: [echo ok] }\ntest: { stage: test, needs: [build], script: [echo ok] }\n",
        "gitlab-ci preview layout=diagram",
    )
    .unwrap()
    .unwrap();
    assert!(gl_svg.svg.contains("<svg"));
    assert!(gl_svg.svg.contains("build"));

    let wg_svg = render_fence_svg(
        "[Interface]\nAddress = 10.0.0.1/24\n[Peer]\nPublicKey = AAA\nAllowedIPs = 10.0.0.2/32\n",
        "wireguard preview layout=diagram",
    )
    .unwrap()
    .unwrap();
    assert!(wg_svg.svg.contains("<svg"));
    assert!(wg_svg.svg.contains("Local Interface"));
}

#[test]
fn otel_collector_and_prom_rules_render_audit_and_diagram() {
    let md = r#"
```otel-collector preview
receivers:
  otlp: {}
  unused_recv: {}
processors:
  batch: {}
exporters:
  otlphttp:
    endpoint: http://collector.internal:4318
    tls:
      insecure: true
service:
  pipelines:
    traces:
      receivers: [otlp]
      processors: [batch]
      exporters: [otlphttp, missing_exp]
```

```prom-rules preview
groups:
  - name: api-slo
    rules:
      - alert: HighErrorRate
        expr: rate(http_requests_total{status=~"5.."}[5m]) > 0.05
      - record: job:http_requests:rate5m
        expr: sum(rate(http_requests_total[5m])) by (job)
```
"#;
    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("Missing memory_limiter processor"));
    assert!(doc.html.contains("Undefined exporter in pipeline"));
    assert!(doc.html.contains("Insecure exporter TLS disabled"));
    assert!(doc.html.contains("Unused receiver"));
    assert!(doc.html.contains("HighErrorRate"));
    assert!(doc.html.contains("Alert missing severity label"));
    assert!(
        doc.html
            .contains("Alert missing summary/description annotation")
    );

    let otel_svg = render_fence_svg(
        "receivers: { otlp: {} }\nprocessors: { memory_limiter: {}, batch: {} }\nexporters: { otlp: {} }\nservice:\n  pipelines:\n    traces: { receivers: [otlp], processors: [memory_limiter, batch], exporters: [otlp] }\n",
        "otel-collector preview layout=diagram",
    )
    .unwrap()
    .unwrap();
    assert!(otel_svg.svg.contains("<svg"));
    assert!(otel_svg.svg.contains("memory_limiter"));
}

#[test]
fn openapi_overlay_openrpc_cose_and_vpat_render_and_audit() {
    // Construct a minimal CBOR CWT (Tag 61) wrapping COSE_Sign1 (Tag 18):
    // protected = bstr({1: -49}) -> ML-DSA-65
    // unprotected = {4: h'0102'}
    // payload = bstr({1: "https://issuer.example", 4: 1893456000})
    // signature = h'deadbeef'
    let mut prot_map = vec![0xA1, 0x01, 0x38, 0x30]; // map(1) { 1: -49 (negint 48 = 0x38 0x30) }
    let mut payload_map = vec![0xA2, 0x01]; // map(2), key 1
    let iss = b"https://issuer.example";
    payload_map.push(0x60 + iss.len() as u8);
    payload_map.extend_from_slice(iss);
    payload_map.push(0x04); // key 4 (exp)
    payload_map.push(0x1A); // uint32
    payload_map.extend_from_slice(&1_893_456_000u32.to_be_bytes());

    let mut cbor = vec![0xD8, 61, 0xD2, 0x84]; // Tag(61), Tag(18), Array(4)
    cbor.push(0x40 + prot_map.len() as u8);
    cbor.append(&mut prot_map);
    cbor.extend_from_slice(&[0xA1, 0x04, 0x42, 0x01, 0x02]); // unprotected {4: h'0102'}
    cbor.push(0x58);
    cbor.push(payload_map.len() as u8);
    cbor.extend_from_slice(&payload_map);
    cbor.extend_from_slice(&[0x44, 0xDE, 0xAD, 0xBE, 0xEF]); // signature
    let cose_hex: String = cbor.iter().map(|b| format!("{b:02x}")).collect();

    let md = format!(
        r#"
```openapi-overlay preview
overlay: "1.0.0"
info:
  title: Public Docs Trim
  version: "1.0.0"
extends: https://example.org/openapi.yaml
actions:
  - target: $.paths['/internal']
    remove: true
    description: Strip internal endpoint
  - target: paths.bad
    description: No-op missing update/remove
```

```openrpc preview
openrpc: "1.3.2"
info:
  title: Wallet JSON-RPC
  version: "1.0.0"
methods:
  - name: rpc.forbidden
    summary: Reserved name
    params:
      - name: id
        required: true
    result:
      name: ok
      schema:
        type: boolean
```

```cwt preview
{cose_hex}
```

```vpat
product: Sorane Portal
version: "2.0"
standard: JIS X 8341-3:2016 / WCAG 2.2 AA
report_date: "2026-12-27"
criteria:
  - id: "1.1.1"
    name: Non-text Content
    level: A
    conformance: Supports
    remarks: All diagrams include alt text.
  - id: "1.4.3"
    name: Contrast (Minimum)
    level: AA
    conformance: Does Not Support
```
"#
    );

    let doc = render(&md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);

    // OpenAPI Overlay
    assert!(doc.html.contains("Public Docs Trim"));
    assert!(doc.html.contains("Non-standard JSONPath target"));
    assert!(doc.html.contains("No-op action"));

    // OpenRPC
    assert!(doc.html.contains("Wallet JSON-RPC"));
    assert!(doc.html.contains("Reserved 'rpc.' method prefix"));
    assert!(doc.html.contains("Parameter missing schema"));

    // COSE / CWT
    assert!(doc.html.contains("ML-DSA-65"));
    assert!(doc.html.contains("Post-quantum COSE algorithm"));
    assert!(doc.html.contains("https://issuer.example"));
    assert!(doc.html.contains("2030-01-01"));

    // VPAT / ACR
    assert!(doc.html.contains("Sorane Portal"));
    assert!(doc.html.contains("1/2 Supports (50%)"));
    assert!(doc.html.contains("Level A/AA non-conformance"));
    assert!(doc.html.contains("Missing remarks for Does Not Support"));

    let extracted = extract_specs(&md, &RenderOptions::default()).unwrap();
    assert_eq!(extracted.specs.len(), 4);
}

#[test]
fn existing_infra_fences_support_layout_diagram_and_dual_theme() {
    let md = r#"
```github-actions preview layout=diagram alt="CI workflow DAG"
name: CI
on: [push]
jobs:
  lint:
    runs-on: ubuntu-latest
    steps:
      - run: cargo clippy
  test:
    runs-on: ubuntu-latest
    needs: [lint]
    steps:
      - run: cargo test
```

```docker-compose preview layout=diagram alt="Compose graph"
services:
  web:
    image: nginx:1.27
    ports: ["8080:80"]
    depends_on: [api]
  api:
    image: app:1.0
    depends_on: [db]
  db:
    image: postgres:16
```

```k8s preview layout=diagram alt="K8s topology"
apiVersion: networking.k8s.io/v1
kind: Ingress
metadata:
  name: web-ing
spec:
  rules:
    - http:
        paths:
          - path: /
            pathType: Prefix
            backend:
              service:
                name: web-svc
                port:
                  number: 80
---
apiVersion: v1
kind: Service
metadata:
  name: web-svc
spec:
  selector:
    app: web
---
apiVersion: apps/v1
kind: Deployment
metadata:
  name: web-deploy
spec:
  template:
    metadata:
      labels:
        app: web
    spec:
      containers:
        - name: web
          image: nginx:1.27
          envFrom:
            - configMapRef:
                name: web-cfg
---
apiVersion: v1
kind: ConfigMap
metadata:
  name: web-cfg
data:
  MODE: prod
```
"#;
    let light = Theme::light();
    let dark = Theme::dark();
    let dual = Renderer::with_options(&RenderOptions::default())
        .theme_pair(&light, &dark)
        .render(md)
        .unwrap();
    assert!(
        dual.document.diagnostics.is_empty(),
        "{:?}",
        dual.document.diagnostics
    );
    assert_eq!(dual.document.html.matches("<picture><source").count(), 3);
}
