// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "sorane-mark")]

use sorane_gov_xml::GovXmlFenceRenderer;
use sorane_mark::{DiagnosticKind, RenderExtensions, RenderOptions, render_with_extensions};

#[cfg(feature = "xslt")]
use sorane_gov_xml::MemoryResourceResolver;

#[test]
fn renders_gov_xml_fences_via_sorane_mark_extension() {
    let md = concat!(
        "# 公文書プレビュー\n\n",
        "```egov-xml source=full\n",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<公文書><通知書名称>決定通知書</通知書名称><発行機関>日本年金機構</発行機関></公文書>\n",
        "```\n\n",
        "```jp-pint layout=svg\n",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<Invoice xmlns=\"urn:oasis:names:specification:ubl:schema:xsd:Invoice-2\" ",
        "xmlns:cbc=\"urn:oasis:names:specification:ubl:schema:xsd:CommonBasicComponents-2\">",
        "<cbc:CustomizationID>urn:peppol:pint:billing-1@jp-1</cbc:CustomizationID>",
        "<cbc:ID>INV-99</cbc:ID>",
        "<cbc:DocumentCurrencyCode>JPY</cbc:DocumentCurrencyCode>",
        "</Invoice>\n",
        "```\n\n",
        "```etax\n",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<DATA xmlns=\"http://xml.e-tax.nta.go.jp/XSD/kyotsu\" VR=\"1.0\"><IT/></DATA>\n",
        "```\n\n",
        "```jma-xml\n",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<Report xmlns=\"http://xml.kishou.go.jp/jmaxml1/\"><Control><Title>警報テスト</Title></Control></Report>\n",
        "```\n\n",
        "```rust\n",
        "fn main() {}\n",
        "```\n\n",
        "```egov-xml\n",
        "<broken>\n",
        "```\n",
    );

    let renderer = GovXmlFenceRenderer::new();
    let mut ext = RenderExtensions::new().before_builtin(renderer);
    let doc = render_with_extensions(md, &RenderOptions::default(), &mut ext).unwrap();

    assert!(doc.html.contains("sorane-gov-doc"));
    assert!(doc.html.contains("決定通知書"));
    assert!(doc.html.contains("sorane-gov-source-disclosure"));
    assert!(doc.html.contains("<figure class=\"sorane-gov-svg\"><svg "));
    assert!(doc.html.contains("INV-99"));
    assert!(doc.html.contains("e-Tax"));
    assert!(doc.html.contains("警報テスト"));
    assert!(doc.html.contains("language-rust"));
    assert!(
        doc.diagnostics
            .iter()
            .any(|d| d.kind == DiagnosticKind::InvalidFence)
    );
}

#[cfg(feature = "xslt")]
#[test]
fn renders_layout_form_as_sandboxed_iframe() {
    let mut resolver = MemoryResourceResolver::new();
    resolver.insert(
        "notice.xsl",
        r#"<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="html"/>
  <xsl:template match="/公文書">
    <html><body><h1><xsl:value-of select="通知書名称"/></h1></body></html>
  </xsl:template>
</xsl:stylesheet>"#,
    );

    let md = concat!(
        "```egov-xml layout=form xsl=notice.xsl\n",
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n",
        "<公文書><通知書名称>XSLT帳票テスト</通知書名称></公文書>\n",
        "```\n",
    );

    let renderer = GovXmlFenceRenderer::new().with_resolver(&resolver);
    let mut ext = RenderExtensions::new().before_builtin(renderer);
    let doc = render_with_extensions(md, &RenderOptions::default(), &mut ext).unwrap();

    assert!(doc.diagnostics.is_empty(), "{:?}", doc.diagnostics);
    assert!(
        doc.html
            .contains(r#"<iframe class="sorane-gov-form-frame""#)
    );
    assert!(
        doc.html
            .contains(r#"sandbox="allow-same-origin allow-modals""#)
    );
    assert!(doc.html.contains(r#"data-quirks-mode="true""#));
}
