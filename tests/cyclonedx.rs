// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "specifications")]

use sorane_mark::render_fence;

const SOURCE: &str = r#"{
  "bomFormat": "CycloneDX", "specVersion": "1.6", "version": 9,
  "metadata": {"component": {"type": "application", "name": "Portal"}},
  "components": [
    {"type": "library", "name": "HiddenLib", "version": "1.1", "bom-ref": "library"},
    {"type": "cryptographic-asset", "name": "TLS <example>", "bom-ref": "tls",
      "cryptoProperties": {"assetType": "protocol", "protocolProperties": {"type": "tls", "version": "1.3"}},
      "properties": [{"name": "鍵交換グループ", "value": "X25519MLKEM768"}, {"name": "認証署名", "value": "ecdsa_secp256r1_sha256"}]}
  ],
  "dependencies": [{"ref": "library", "provides": ["tls"]}],
  "properties": [{"name":"internal-note","value":"not rendered unless source is requested"}]
}"#;

fn preview(info: &str) -> String {
    render_fence(SOURCE, info).unwrap().unwrap()
}

#[test]
fn expands_one_selected_asset_and_preserves_named_fields() {
    let html = preview("cyclonedx preview view=crypto");
    assert!(html.contains(r#"<figure class="cyclonedx-preview">"#));
    assert!(html.contains(r#"<details class="cyclonedx-section" open>"#));
    assert!(html.contains(
        r#"<details class="cyclonedx-entry" open><summary>TLS &lt;example&gt;</summary>"#
    ));
    assert!(html.contains("<dt>Protocol version</dt><dd>1.3</dd>"));
    assert!(html.contains("<dt>鍵交換グループ</dt><dd>X25519MLKEM768</dd>"));
    assert!(html.contains("<dt>認証署名</dt><dd>ecdsa_secp256r1_sha256</dd>"));
    assert!(html.contains("<dt>BOM revision</dt><dd>9</dd>"));
    for excluded in [
        "<td>",
        "<dt>OID</dt>",
        "HiddenLib",
        "Subject version",
        "Original JSON",
    ] {
        assert!(!html.contains(excluded), "unexpected {excluded}");
    }
}

#[test]
fn keeps_multiple_sections_collapsible_without_including_the_raw_bom() {
    let html = preview("cyclonedx preview");
    assert_eq!(
        html.matches(r#"<details class="cyclonedx-section">"#)
            .count(),
        3
    );
    assert!(html.contains("<summary>HiddenLib</summary>"));
    assert!(html.contains("<dt>Relation</dt><dd>provides</dd>"));
    assert!(!html.contains("internal-note"));
}

#[test]
fn shows_full_source_only_when_selected() {
    let folded = preview("cyclonedx preview view=crypto source=full");
    assert!(
        folded.contains(r#"<details class="cyclonedx-source"><summary>Original JSON</summary>"#)
    );
    assert!(folded.contains("internal-note"));
    let source = preview("cyclonedx preview layout=json");
    assert!(source.contains(r#"<pre tabindex="0"><code class="language-json">{"#));
    assert!(source.contains("TLS &lt;example&gt;"));
    assert!(source.contains("HiddenLib"));
    assert!(!source.contains("<details"));
    assert!(!source.contains("<example>"));
}

#[test]
fn table_layout_preserves_the_existing_columns_and_selector() {
    let html = preview("cyclonedx preview view=crypto layout=table");
    assert_eq!(html.matches("<table").count(), 2);
    assert!(html.contains("<th scope=\"col\">OID</th>"));
    assert!(html.contains("<td>TLS &lt;example&gt;</td><td>protocol</td><td>tls · 1.3</td>"));
    assert!(!html.contains("HiddenLib"));
    assert!(
        render_fence(SOURCE, "cyclonedx preview layout=bogus")
            .unwrap()
            .is_err()
    );
}

#[test]
fn rejects_invalid_source_attribute() {
    assert!(
        render_fence(SOURCE, "cyclonedx preview source=bogus")
            .unwrap()
            .is_err()
    );
}
