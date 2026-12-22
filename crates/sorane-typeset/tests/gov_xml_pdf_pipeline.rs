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

#[test]
fn moj_cadastral_map_and_edinet_printable_html_render_to_pdf() {
    let moj_map_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<地図 xmlns="http://www.moj.go.jp/MINJI/tizu/v1">
  <地図名>霞が関テスト地図</地図名>
  <市区町村名>千代田区</市区町村名>
  <座標系>公共座標9系</座標系>
  <空間属性>
    <GM_Point id="P1"><GM_Point.position><DirectPosition><X>100</X><Y>200</Y></DirectPosition></GM_Point.position></GM_Point>
    <GM_Point id="P2"><GM_Point.position><DirectPosition><X>100</X><Y>220</Y></DirectPosition></GM_Point.position></GM_Point>
    <GM_Point id="P3"><GM_Point.position><DirectPosition><X>115</X><Y>220</Y></DirectPosition></GM_Point.position></GM_Point>
    <GM_Point id="P4"><GM_Point.position><DirectPosition><X>115</X><Y>200</Y></DirectPosition></GM_Point.position></GM_Point>
    <GM_Curve id="C1"><GM_Curve.segment><GM_LineStringSegment><GM_LineStringSegment.controlPoint><GM_PointArray.column><GM_Position.indirect><GM_PointRef idref="P1"/></GM_Position.indirect></GM_PointArray.column><GM_PointArray.column><GM_Position.indirect><GM_PointRef idref="P2"/></GM_Position.indirect></GM_PointArray.column><GM_PointArray.column><GM_Position.indirect><GM_PointRef idref="P3"/></GM_Position.indirect></GM_PointArray.column><GM_PointArray.column><GM_Position.indirect><GM_PointRef idref="P4"/></GM_Position.indirect></GM_PointArray.column><GM_PointArray.column><GM_Position.indirect><GM_PointRef idref="P1"/></GM_Position.indirect></GM_PointArray.column></GM_LineStringSegment.controlPoint></GM_LineStringSegment></GM_Curve.segment></GM_Curve>
    <GM_Surface id="S1"><GM_Surface.patch><GM_Polygon><GM_Polygon.boundary><GM_SurfaceBoundary><GM_SurfaceBoundary.exterior><GM_Ring><GM_CompositeCurve.generator idref="C1"/></GM_Ring></GM_SurfaceBoundary.exterior></GM_SurfaceBoundary></GM_Polygon.boundary></GM_Polygon></GM_Surface.patch></GM_Surface>
  </空間属性>
  <主題属性>
    <筆 id="H1"><大字名>霞が関</大字名><地番>1-1</地番><形状 idref="S1"/></筆>
  </主題属性>
</地図>"#
        .as_bytes();

    let edinet_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<xbrli:xbrl
  xmlns:xbrli="http://www.xbrl.org/2003/instance"
  xmlns:iso4217="http://www.xbrl.org/2003/iso4217"
  xmlns:jpdei_cor="http://disclosure.edinet-fsa.go.jp/taxonomy/jpdei/2023-11-01/jpdei_cor"
  xmlns:jppfs_cor="http://disclosure.edinet-fsa.go.jp/taxonomy/jppfs/2023-11-01/jppfs_cor">
  <xbrli:context id="CYD">
    <xbrli:entity><xbrli:identifier scheme="http://disclosure.edinet-fsa.go.jp">E99999-000</xbrli:identifier></xbrli:entity>
    <xbrli:period><xbrli:startDate>2025-04-01</xbrli:startDate><xbrli:endDate>2026-03-31</xbrli:endDate></xbrli:period>
  </xbrli:context>
  <xbrli:unit id="JPY"><xbrli:measure>iso4217:JPY</xbrli:measure></xbrli:unit>
  <jpdei_cor:DocumentTypeDEI contextRef="CYD">有価証券報告書</jpdei_cor:DocumentTypeDEI>
  <jpdei_cor:FilerNameInJapaneseDEI contextRef="CYD">株式会社そらね</jpdei_cor:FilerNameInJapaneseDEI>
  <jppfs_cor:NetSales contextRef="CYD" unitRef="JPY">1250000000</jppfs_cor:NetSales>
</xbrli:xbrl>"#
        .as_bytes();

    let fonts = load_test_fonts();
    let opts = PdfOptions::default();

    for xml in [moj_map_xml, edinet_xml] {
        let doc = inspect(xml).expect("inspect XML");
        let html = doc.to_printable_html();
        let (tree_a, pdf_a) =
            render_html_to_pdf(&html, &[], &fonts, &opts).expect("render printable PDF pass A");
        let (_, pdf_b) =
            render_html_to_pdf(&html, &[], &fonts, &opts).expect("render printable PDF pass B");

        assert!(pdf_a.starts_with(b"%PDF-"));
        assert!(!tree_a.pages.is_empty());
        assert_eq!(
            pdf_a, pdf_b,
            "PDF output should be deterministic for {}",
            doc.title
        );

        let pixmap = rasterize_page(&pdf_a, 0, 1.0);
        assert!(
            count_non_white_pixels(&pixmap) > 500,
            "expected non-blank printable PDF page for {}",
            doc.title
        );
    }
}

#[test]
fn xslt_document_self_and_exsl_nodeset_zip_renders_to_pdf() {
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<?xml-stylesheet type="text/xsl" href="summary.xsl"?>
<公文書>
  <通知書名称>給付金内訳通知書</通知書名称>
  <明細 code="A"><数量>2</数量><単価>15000</単価></明細>
  <明細 code="B"><数量>1</数量><単価>5000</単価></明細>
</公文書>"#;
    let xsl = r#"<?xml version="1.0" encoding="UTF-8"?>
<xsl:stylesheet version="1.0"
  xmlns:xsl="http://www.w3.org/1999/XSL/Transform"
  xmlns:exsl="http://exslt.org/common"
  xmlns:tbl="urn:example:tbl">
  <xsl:output method="html"/>
  <tbl:items>
    <tbl:item code="A">基本給付</tbl:item>
    <tbl:item code="B">加算給付</tbl:item>
  </tbl:items>
  <xsl:template match="/公文書">
    <xsl:variable name="sub">
      <xsl:for-each select="明細">
        <Row><xsl:value-of select="数量 * 単価"/></Row>
      </xsl:for-each>
    </xsl:variable>
    <xsl:variable name="rows" select="exsl:node-set($sub)"/>
    <html lang="ja"><body>
      <h1><xsl:value-of select="通知書名称"/></h1>
      <table>
        <thead><tr><th>区分</th><th>金額</th></tr></thead>
        <tbody>
          <xsl:for-each select="明細">
            <xsl:variable name="c" select="@code"/>
            <tr>
              <td><xsl:value-of select="document('')//tbl:items/tbl:item[@code=$c]"/></td>
              <td class="num"><xsl:value-of select="format-number(数量 * 単価, '#,##0')"/>円</td>
            </tr>
          </xsl:for-each>
        </tbody>
      </table>
      <p>合計: <xsl:value-of select="format-number(sum($rows/Row), '#,##0')"/>円</p>
    </body></html>
  </xsl:template>
</xsl:stylesheet>"#;

    let zip_bytes = build_zip(&[
        (b"notice.xml", xml.as_bytes()),
        (b"summary.xsl", xsl.as_bytes()),
    ]);
    let pkg = render_official_package(
        &zip_bytes,
        &PureRustXslt1Engine::new(),
        &XsltOptions::default(),
        &SandboxOptions::default(),
    )
    .expect("render ZIP with document('') and exsl:node-set()");
    let html = &pkg.documents[0].sanitized_html.html;
    assert!(
        html.contains("基本給付") && html.contains("35,000円"),
        "{html}"
    );

    let fonts = load_test_fonts();
    let (tree, pdf_bytes) =
        render_html_to_pdf(html, &[PRINT_CSS], &fonts, &PdfOptions::default()).expect("render PDF");
    assert!(pdf_bytes.starts_with(b"%PDF-"));
    assert!(!tree.pages.is_empty());
    let pixmap = rasterize_page(&pdf_bytes, 0, 1.0);
    assert!(count_non_white_pixels(&pixmap) > 500);
}
