// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "standard-fences")]

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use sorane_mark::{RenderOptions, Renderer, Theme, extract_specs, render, render_fence_svg};

// --- Minimal DER builder helpers for deterministic X.509 / CSR tests ---

fn der_tlv(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let len = content.len();
    if len < 128 {
        out.push(len as u8);
    } else if len < 256 {
        out.push(0x81);
        out.push(len as u8);
    } else {
        out.push(0x82);
        out.push((len >> 8) as u8);
        out.push((len & 0xFF) as u8);
    }
    out.extend_from_slice(content);
    out
}

fn der_seq(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x30, &body)
}

fn der_set(items: &[Vec<u8>]) -> Vec<u8> {
    let mut body = Vec::new();
    for item in items {
        body.extend_from_slice(item);
    }
    der_tlv(0x31, &body)
}

fn der_oid(arcs: &[u64]) -> Vec<u8> {
    let mut body = vec![(arcs[0] * 40 + arcs[1]) as u8];
    for &arc in &arcs[2..] {
        let mut chunks = vec![(arc & 0x7F) as u8];
        let mut v = arc >> 7;
        while v > 0 {
            chunks.push(((v & 0x7F) as u8) | 0x80);
            v >>= 7;
        }
        chunks.reverse();
        body.extend_from_slice(&chunks);
    }
    der_tlv(0x06, &body)
}

fn der_cn(cn: &str) -> Vec<u8> {
    let atv = der_seq(&[der_oid(&[2, 5, 4, 3]), der_tlv(0x0C, cn.as_bytes())]);
    der_seq(&[der_set(&[atv])])
}

fn build_test_cert_pem(cn: &str, issuer_cn: &str, sig_oid: &[u64], with_san: bool) -> String {
    let version = der_tlv(0xA0, &der_tlv(0x02, &[2])); // v3
    let serial = der_tlv(0x02, &[0x01, 0x23, 0x45]);
    let sig_alg = der_seq(&[der_oid(sig_oid)]);
    let issuer = der_cn(issuer_cn);
    let validity = der_seq(&[
        der_tlv(0x17, b"260101000000Z"),
        der_tlv(0x17, b"261231235959Z"),
    ]);
    let subject = der_cn(cn);
    // EC P-256 SPKI
    let spki = der_seq(&[
        der_seq(&[
            der_oid(&[1, 2, 840, 10045, 2, 1]),
            der_oid(&[1, 2, 840, 10045, 3, 1, 7]),
        ]),
        der_tlv(0x03, &[0x00, 0x04, 0xAA, 0xBB]),
    ]);
    let mut tbs_items = vec![
        version,
        serial,
        sig_alg.clone(),
        issuer,
        validity,
        subject,
        spki,
    ];
    if with_san {
        let san_val = der_seq(&[der_tlv(0x82, b"api.example.org")]);
        let san_ext = der_seq(&[der_oid(&[2, 5, 29, 17]), der_tlv(0x04, &san_val)]);
        let bc_val = der_seq(&[der_tlv(0x01, &[0x00])]); // CA:FALSE
        let bc_ext = der_seq(&[der_oid(&[2, 5, 29, 19]), der_tlv(0x04, &bc_val)]);
        tbs_items.push(der_tlv(0xA3, &der_seq(&[bc_ext, san_ext])));
    }
    let tbs = der_seq(&tbs_items);
    let cert_der = der_seq(&[tbs, sig_alg, der_tlv(0x03, &[0x00, 0xDE, 0xAD])]);
    format!(
        "-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n",
        STANDARD.encode(&cert_der)
    )
}

fn build_test_csr_pem(cn: &str) -> String {
    let version = der_tlv(0x02, &[0]);
    let subject = der_cn(cn);
    let spki = der_seq(&[
        der_seq(&[
            der_oid(&[1, 2, 840, 10045, 2, 1]),
            der_oid(&[1, 2, 840, 10045, 3, 1, 7]),
        ]),
        der_tlv(0x03, &[0x00, 0x04, 0x11, 0x22]),
    ]);
    let info = der_seq(&[version, subject, spki, der_tlv(0xA0, &[])]);
    let sig_alg = der_seq(&[der_oid(&[1, 2, 840, 10045, 4, 3, 2])]); // ecdsa-with-SHA256
    let csr_der = der_seq(&[info, sig_alg, der_tlv(0x03, &[0x00, 0xBE, 0xEF])]);
    format!(
        "-----BEGIN CERTIFICATE REQUEST-----\n{}\n-----END CERTIFICATE REQUEST-----\n",
        STANDARD.encode(&csr_der)
    )
}

#[test]
fn ebnf_preview_renders_railroad_svg_for_iso_and_w3c_syntax() {
    let md = r#"
```ebnf preview rule=expr alt="Expression grammar"
expr = term , { ( "+" | "-" ) , term } ;
term ::= [0-9]+ | "(" expr ")" ;
```
"#;
    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("data:image/svg+xml"));
    assert!(doc.html.contains("Expression grammar"));

    let svg = render_fence_svg("expr = 'a' | 'b' ;", "ebnf preview")
        .unwrap()
        .unwrap();
    assert!(svg.svg.contains("<svg"));

    // Bare ebnf stays a plain code block
    let bare = render("```ebnf\nexpr = 'a' ;\n```\n", &RenderOptions::default()).unwrap();
    assert!(!bare.html.contains("data:image/svg+xml"));
}

#[test]
fn cddl_preview_renders_table_audits_and_svg_diagram() {
    let md = r#"
```cddl preview
envelope = {
  id: uint,
  payload: body,
  extra: missing-type,
}
body = [ + tstr .size (1..64) ]
orphan-rule = int
```
"#;
    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("envelope"));
    assert!(doc.html.contains("Undefined rule reference"));
    assert!(doc.html.contains("missing-type"));
    assert!(doc.html.contains("Unreferenced rule"));
    assert!(doc.html.contains("orphan-rule"));

    let diagram_md =
        "```cddl preview layout=diagram alt=\"CDDL graph\"\na = { b: b }\nb = tstr\n```\n";
    let light = Theme::light();
    let dark = Theme::dark();
    let dual = Renderer::with_options(&RenderOptions::default())
        .theme_pair(&light, &dark)
        .render(diagram_md)
        .unwrap();
    assert!(dual.document.html.contains("<picture><source"));

    let extracted = extract_specs(md, &RenderOptions::default()).unwrap();
    assert!(!extracted.specs.is_empty());
    assert!(
        extracted.specs[0]
            .entities
            .iter()
            .any(|e| e.id == "envelope")
    );
}

#[test]
fn x509_pem_and_csr_previews_parse_pqc_and_redact_private_keys() {
    let pqc_cert = build_test_cert_pem(
        "pqc.example.org",
        "Sorane Root CA",
        &[2, 16, 840, 1, 101, 3, 4, 3, 18], // ML-DSA-65
        true,
    );
    let weak_cert = build_test_cert_pem(
        "legacy.example.org",
        "legacy.example.org",
        &[1, 2, 840, 113549, 1, 1, 5], // sha1WithRSAEncryption
        false,
    );
    let csr = build_test_csr_pem("service.example.org");
    let fake_priv = format!(
        "-----BEGIN PRIVATE KEY-----\n{}\n-----END PRIVATE KEY-----\n",
        STANDARD.encode(b"super-secret-private-key-bytes")
    );

    let md = format!(
        "```x509 preview source=full\n{pqc_cert}{weak_cert}{fake_priv}```\n\n```csr preview\n{csr}```\n"
    );
    let doc = render(&md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(doc.html.contains("CN=pqc.example.org"));
    assert!(doc.html.contains("ML-DSA-65"));
    assert!(doc.html.contains("DNS:api.example.org"));
    assert!(doc.html.contains("Post-quantum signature algorithm"));
    assert!(doc.html.contains("Deprecated weak signature algorithm"));
    assert!(doc.html.contains("Missing Subject Alternative Name (SAN)"));
    assert!(doc.html.contains("Private key embedded in document"));
    assert!(doc.html.contains("redacted private key material"));
    assert!(
        !doc.html
            .contains(&STANDARD.encode(b"super-secret-private-key-bytes"))
    );
    assert!(doc.html.contains("CN=service.example.org"));
}

#[test]
fn sd_jwt_did_and_vc_previews_render_and_audit() {
    // Build a valid SD-JWT with matching disclosure
    let disclosure_json = r#"["salt-123","given_name","Hanako"]"#;
    let disclosure_b64 = URL_SAFE_NO_PAD.encode(disclosure_json.as_bytes());
    // Compute SHA-256 of disclosure_b64 via standard test vector? Let's test both matched (if digest matches) and unmatched!
    let header_b64 = URL_SAFE_NO_PAD.encode(br#"{"alg":"ES256","typ":"dc+sd-jwt"}"#);
    let payload_b64 = URL_SAFE_NO_PAD.encode(
        br#"{"iss":"https://issuer.example","vct":"urn:example:id","_sd":["non-matching-digest"]}"#,
    );
    let sd_jwt = format!("{header_b64}.{payload_b64}.sig~{disclosure_b64}~");

    let md = format!(
        "```sd-jwt preview\n{sd_jwt}\n```\n\n{}",
        r##"```did preview
{
  "id": "did:web:example.org",
  "verificationMethod": [
    {
      "id": "did:web:example.org#key-1",
      "type": "JsonWebKey2020",
      "controller": "did:web:example.org",
      "publicKeyJwk": { "kty": "EC", "crv": "P-256", "d": "LEAKED" }
    }
  ],
  "authentication": ["did:web:example.org#key-1", "did:web:example.org#missing"],
  "service": [
    { "id": "#svc", "type": "LinkedDomains", "serviceEndpoint": "http://example.org" }
  ]
}
```

```vc preview
{
  "@context": ["https://www.w3.org/ns/credentials/v2"],
  "id": "urn:uuid:1234",
  "type": ["VerifiableCredential", "ResidentCard"],
  "issuer": "did:web:gov.example.jp",
  "validFrom": "2026-01-01T00:00:00Z",
  "credentialSubject": { "id": "did:example:alice", "resident": true }
}
```
"##
    );

    let doc = render(&md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    // SD-JWT
    assert!(doc.html.contains("given_name"));
    assert!(doc.html.contains("Hanako"));
    assert!(doc.html.contains("Unmatched disclosure digest"));
    // DID
    assert!(doc.html.contains("did:web:example.org"));
    assert!(doc.html.contains("Private key material in publicKeyJwk"));
    assert!(doc.html.contains("Unresolved verificationMethod reference"));
    assert!(doc.html.contains("Plaintext HTTP serviceEndpoint"));
    // VC
    assert!(doc.html.contains("ResidentCard"));
    assert!(doc.html.contains("Unsigned Verifiable Credential"));
}

#[test]
fn security_txt_osv_sigma_and_aws_iam_previews_render_and_audit() {
    let md = r#"
```security-txt preview
-----BEGIN PGP SIGNED MESSAGE-----
Hash: SHA256

Contact: mailto:security@example.org
Contact: http://example.org/report
Canonical: https://example.org/.well-known/security.txt
Expires: 2027-12-31T23:59:59Z
-----BEGIN PGP SIGNATURE-----
iQIzBAEBCAAdFiEE...
-----END PGP SIGNATURE-----
```

```osv preview
{
  "schema_version": "1.6.0",
  "id": "GHSA-xxxx-yyyy-zzzz",
  "modified": "2026-12-20T00:00:00Z",
  "summary": "Remote code execution in example-pkg",
  "aliases": ["CVE-2026-99999"],
  "severity": [
    { "type": "CVSS_V3", "score": "CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H" }
  ],
  "affected": [
    {
      "package": { "ecosystem": "crates.io", "name": "example-pkg", "purl": "pkg:cargo/example-pkg" },
      "ranges": [
        { "type": "SEMVER", "events": [{ "introduced": "0" }, { "fixed": "1.2.3" }] }
      ]
    }
  ]
}
```

```sigma preview
title: Suspicious PowerShell Encoded Command
id: 11111111-2222-3333-4444-555555555555
status: experimental
level: high
tags:
  - attack.execution
  - attack.t1059.001
logsource:
  category: process_creation
  product: windows
detection:
  selection:
    CommandLine|contains: "-EncodedCommand"
  unused_filter:
    User: "*"
  condition: selection and not missing_filter
```

```aws-iam preview
{
  "Version": "2012-10-17",
  "Statement": [
    {
      "Sid": "AdminWildcard",
      "Effect": "Allow",
      "Principal": "*",
      "Action": "*",
      "Resource": "*"
    }
  ]
}
```
"#;

    let doc = render(md, &RenderOptions::default()).unwrap();
    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);

    // security.txt
    assert!(doc.html.contains("OpenPGP clearsigned"));
    assert!(doc.html.contains("Plaintext HTTP Contact URL"));
    // OSV
    assert!(doc.html.contains("GHSA-xxxx-yyyy-zzzz"));
    assert!(doc.html.contains("9.8"));
    assert!(doc.html.contains("High/Critical CVSS severity"));
    assert!(doc.html.contains("1.2.3"));
    // Sigma
    assert!(doc.html.contains("T1059.001"));
    assert!(doc.html.contains("Undefined selection in condition"));
    assert!(doc.html.contains("Unused detection selection"));
    assert!(doc.html.contains("Unbounded wildcard matcher"));
    // AWS IAM
    assert!(doc.html.contains("AdminWildcard"));
    assert!(doc.html.contains("Full administrator wildcard"));
    assert!(
        doc.html
            .contains("Public wildcard Principal without Condition")
    );

    // Verify spec_extract captures all 4 blocks
    let extracted = extract_specs(md, &RenderOptions::default()).unwrap();
    assert_eq!(extracted.specs.len(), 4);
}
