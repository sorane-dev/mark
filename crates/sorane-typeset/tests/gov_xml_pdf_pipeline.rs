// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{fs, sync::Arc};

use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_gov_xml::{
    PureRustXslt1Engine, SandboxOptions, XsltOptions, inspect, render_official_package,
};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    pdf::PdfOptions,
    render_html_to_pdf,
};

fn load_test_fonts() -> FontBundle {
    let mut bundle = FontBundle::new();
    for (role, path) in [
        (
            FontRole::Regular,
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ),
        (
            FontRole::Bold,
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ),
        (
            FontRole::Mono,
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        ),
        (
            FontRole::CjkFallback,
            "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
        ),
    ] {
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("failed reading font {path}: {e}"));
        bundle.add_font(role, bytes, 0).unwrap();
    }
    bundle
}

fn count_non_white_pixels(pixmap: &hayro::vello_cpu::Pixmap) -> usize {
    pixmap
        .data()
        .iter()
        .filter(|px| px.r < 250 || px.g < 250 || px.b < 250)
        .count()
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn build_zip(entries: &[(&[u8], &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, body) in entries {
        let offset = out.len() as u32;
        let crc = crc32(body);
        let flags: u16 = 0x0800;
        let name_len = name.len() as u16;
        let size = body.len() as u32;

        out.extend_from_slice(&[0x50, 0x4B, 0x03, 0x04]);
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(body);

        cd.extend_from_slice(&[0x50, 0x4B, 0x01, 0x02]);
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&flags.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&crc.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&size.to_le_bytes());
        cd.extend_from_slice(&name_len.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(name);
    }
    let cd_offset = out.len() as u32;
    let cd_size = cd.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&cd);
    out.extend_from_slice(&[0x50, 0x4B, 0x05, 0x06]);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

const PRINT_CSS: &str = r#"
@page { size: A4; margin: 18mm; }
body { font-size: 10pt; line-height: 1.5; }
h1 { font-size: 15pt; margin: 0 0 8pt 0; }
table { border-collapse: collapse; width: 100%; margin-top: 8pt; }
th, td { border: 1px solid #444; padding: 4pt 6pt; }
.num { text-align: right; }
"#;

#[test]
fn egov_xslt_form_renders_to_deterministic_pdf() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<?xml-stylesheet type="text/xsl" href="notice.xsl"?>
<公文書>
  <通知書名称>標準報酬月額決定通知書</通知書名称>
  <到達番号>2026122200001234</到達番号>
  <明細><項目>健康保険</項目><金額>320000</金額></明細>
  <明細><項目>厚生年金</項目><金額>320000</金額></明細>
</公文書>"#;
    let xsl = r#"<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="html"/>
  <xsl:template match="/公文書">
    <html lang="ja"><body>
      <h1><xsl:value-of select="通知書名称"/></h1>
      <p>到達番号: <xsl:value-of select="到達番号"/></p>
      <table>
        <thead><tr><th>No.</th><th>項目</th><th>金額</th></tr></thead>
        <tbody>
          <xsl:for-each select="明細">
            <tr>
              <td><xsl:number value="position()" format="01"/></td>
              <td><xsl:value-of select="項目"/></td>
              <td class="num"><xsl:value-of select="format-number(金額, '#,##0')"/>円</td>
            </tr>
          </xsl:for-each>
        </tbody>
      </table>
    </body></html>
  </xsl:template>
</xsl:stylesheet>"#;

    let zip_bytes = build_zip(&[
        (b"notice.xml", xml.as_bytes()),
        (b"notice.xsl", xsl.as_bytes()),
    ]);
    let engine = PureRustXslt1Engine::new();
    let pkg = render_official_package(
        &zip_bytes,
        &engine,
        &XsltOptions::default(),
        &SandboxOptions::default(),
    )
    .expect("render official package");
    let html = &pkg.documents[0].sanitized_html.html;

    let fonts = load_test_fonts();
    let opts = PdfOptions::default();
    let (tree_a, pdf_a) =
        render_html_to_pdf(html, &[PRINT_CSS], &fonts, &opts).expect("render PDF pass A");
    let (_, pdf_b) =
        render_html_to_pdf(html, &[PRINT_CSS], &fonts, &opts).expect("render PDF pass B");

    assert!(pdf_a.starts_with(b"%PDF-"));
    assert!(!tree_a.pages.is_empty());
    assert_eq!(pdf_a, pdf_b, "PDF output should be deterministic");

    let pixmap = rasterize_page(&pdf_a, 0, 1.0);
    assert!(
        count_non_white_pixels(&pixmap) > 500,
        "expected non-blank PDF page"
    );
}

fn rasterize_page(pdf_bytes: &[u8], page_index: usize, scale: f32) -> hayro::vello_cpu::Pixmap {
    let pdf = Pdf::new(Arc::new(pdf_bytes.to_vec())).expect("hayro should parse PDF");
    let pages = pdf.pages();
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let rs = RenderSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
        ..Default::default()
    };
    render(&pages[page_index], &cache, &interp, &rs)
}

#[test]
fn structured_gov_document_summary_html_renders_to_pdf() {
    let law_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<Law Era="Reiwa" Year="6" LawType="Act">
  <LawNum>令和六年法律第一号</LawNum>
  <LawBody>
    <LawTitle>架空行政手続法</LawTitle>
    <MainProvision>
      <Article Num="1">
        <ArticleCaption>（目的）</ArticleCaption>
        <ArticleTitle>第一条</ArticleTitle>
        <Paragraph Num="1">
          <ParagraphSentence><Sentence>行政手続の電子化を推進する。</Sentence></ParagraphSentence>
        </Paragraph>
      </Article>
    </MainProvision>
  </LawBody>
</Law>"#
        .as_bytes();
    let tax_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<TEG800 xmlns="http://xml.e-tax.nta.go.jp/XSD/kyotsu">
  <syomeisyoNo>LIFE-2026-01</syomeisyoNo>
  <koujoGaku>80000</koujoGaku>
</TEG800>"#
        .as_bytes();

    let fonts = load_test_fonts();
    let opts = PdfOptions::default();

    for xml in [law_xml, tax_xml] {
        let doc = inspect(xml).expect("inspect official XML");
        let html = format!(
            "<!doctype html><html lang=\"ja\"><body>{}</body></html>",
            doc.to_html()
        );
        let (tree, pdf_bytes) =
            render_html_to_pdf(&html, &[PRINT_CSS], &fonts, &opts).expect("render summary PDF");
        assert!(pdf_bytes.starts_with(b"%PDF-"));
        assert!(!tree.pages.is_empty());

        let pixmap = rasterize_page(&pdf_bytes, 0, 1.0);
        assert!(
            count_non_white_pixels(&pixmap) > 500,
            "expected non-blank PDF page for {}",
            doc.title
        );
    }
}
