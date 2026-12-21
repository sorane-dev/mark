// SPDX-License-Identifier: MIT OR Apache-2.0

//! Phase 13 integration tests: Pure Rust OpenType `MATH` table parsing, synthetic table
//! override verification (constants, italic correction, top accent attachment), fallback for
//! fonts without `MATH`, and end-to-end MathML PDF rendering + visual PNG verification.

use std::{fs, path::PathBuf, sync::Arc};

use hayro::{
    RenderCache, RenderSettings, hayro_interpret::InterpreterSettings, hayro_syntax::Pdf, render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_typeset::{
    font::{FontBundle, FontId, FontRole},
    layout::DrawItem,
    math::{
        MathEnv, MathPrimitive, OpenTypeMathTable, ResolvedMathMetrics, layout_math,
        parse_mathml_xml,
    },
    pdf::PdfOptions,
    render_html_to_pdf,
};

const DEJAVU_SANS: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf";
const DEJAVU_SERIF: &str = "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf";
const IPA_GOTHIC: &str = "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf";

/// Replace (or append) an SFNT table inside a standalone TTF/OTF font buffer.
fn patch_sfnt_table(font: &[u8], target_tag: [u8; 4], payload: &[u8]) -> Vec<u8> {
    let sfnt_version = u32::from_be_bytes([font[0], font[1], font[2], font[3]]);
    let num_tables = u16::from_be_bytes([font[4], font[5]]) as usize;

    let mut tables: Vec<([u8; 4], Vec<u8>)> = Vec::with_capacity(num_tables + 1);
    let mut replaced = false;
    for i in 0..num_tables {
        let rec = 12 + i * 16;
        let tag = [font[rec], font[rec + 1], font[rec + 2], font[rec + 3]];
        let offset =
            u32::from_be_bytes([font[rec + 8], font[rec + 9], font[rec + 10], font[rec + 11]])
                as usize;
        let length = u32::from_be_bytes([
            font[rec + 12],
            font[rec + 13],
            font[rec + 14],
            font[rec + 15],
        ]) as usize;
        if tag == target_tag {
            tables.push((tag, payload.to_vec()));
            replaced = true;
        } else {
            tables.push((tag, font[offset..offset + length].to_vec()));
        }
    }
    if !replaced {
        tables.push((target_tag, payload.to_vec()));
    }
    tables.sort_by_key(|(tag, _)| *tag);

    let nt = tables.len() as u16;
    let mut entry_selector = 0u16;
    let mut search_range = 16u16;
    while search_range * 2 <= nt * 16 {
        search_range *= 2;
        entry_selector += 1;
    }
    let range_shift = nt * 16 - search_range;

    let mut out = Vec::with_capacity(font.len() + payload.len() + 64);
    out.extend_from_slice(&sfnt_version.to_be_bytes());
    out.extend_from_slice(&nt.to_be_bytes());
    out.extend_from_slice(&search_range.to_be_bytes());
    out.extend_from_slice(&entry_selector.to_be_bytes());
    out.extend_from_slice(&range_shift.to_be_bytes());

    let dir_start = out.len();
    out.resize(dir_start + tables.len() * 16, 0);

    for (i, (tag, data)) in tables.iter().enumerate() {
        let off = out.len() as u32;
        let len = data.len() as u32;
        out.extend_from_slice(data);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        let mut csum = 0u32;
        let padded_len = (len as usize).div_ceil(4) * 4;
        for chunk in out[off as usize..off as usize + padded_len]
            .as_chunks::<4>()
            .0
        {
            csum = csum.wrapping_add(u32::from_be_bytes(*chunk));
        }
        let rec = dir_start + i * 16;
        out[rec..rec + 4].copy_from_slice(tag);
        out[rec + 4..rec + 8].copy_from_slice(&csum.to_be_bytes());
        out[rec + 8..rec + 12].copy_from_slice(&off.to_be_bytes());
        out[rec + 12..rec + 16].copy_from_slice(&len.to_be_bytes());
    }
    out
}

fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_be_bytes());
}

fn push_i16(buf: &mut Vec<u8>, v: i16) {
    buf.extend_from_slice(&v.to_be_bytes());
}

fn push_math_val(buf: &mut Vec<u8>, v: i16) {
    push_i16(buf, v);
    push_u16(buf, 0);
}

/// Build a valid synthetic OpenType `MATH` v1.0 table with extreme values so layout effects
/// are unmistakably observable.
fn build_synthetic_math_table(f_gid: u16, x_gid: u16) -> Vec<u8> {
    let header_len = 10u16;
    let constants_len = 214u16;
    let const_off = header_len;
    let glyph_info_off = const_off + constants_len;

    // MathGlyphInfo (8 bytes) + italics info (8 bytes) + cov1 (6 bytes) + accent info (8 bytes) + cov1 (6 bytes)
    let mut gi = Vec::new();
    let italics_rel = 8u16;
    let italics_tbl_len = 8u16 + 6u16;
    let accent_rel = italics_rel + italics_tbl_len;
    push_u16(&mut gi, italics_rel); // mathItalicsCorrectionInfoOffset
    push_u16(&mut gi, accent_rel); // mathTopAccentAttachmentOffset
    push_u16(&mut gi, 0); // extendedShapeCoverageOffset
    push_u16(&mut gi, 0); // mathKernInfoOffset

    // MathItalicsCorrectionInfo for f_gid => +400 design units
    push_u16(&mut gi, 8); // coverageOffset (right after count + 1 MathValueRecord)
    push_u16(&mut gi, 1); // italicsCorrectionCount
    push_math_val(&mut gi, 400);
    push_u16(&mut gi, 1); // Coverage format 1
    push_u16(&mut gi, 1); // glyphCount
    push_u16(&mut gi, f_gid);

    // MathTopAccentAttachment for x_gid => +900 design units
    push_u16(&mut gi, 8); // coverageOffset
    push_u16(&mut gi, 1); // topAccentAttachmentCount
    push_math_val(&mut gi, 900);
    push_u16(&mut gi, 1); // Coverage format 1
    push_u16(&mut gi, 1); // glyphCount
    push_u16(&mut gi, x_gid);

    let mut tbl = Vec::new();
    push_u16(&mut tbl, 1); // majorVersion
    push_u16(&mut tbl, 0); // minorVersion
    push_u16(&mut tbl, const_off);
    push_u16(&mut tbl, glyph_info_off);
    push_u16(&mut tbl, 0); // mathVariantsOffset

    // MathConstants (214 bytes)
    let c_start = tbl.len();
    tbl.resize(c_start + constants_len as usize, 0);
    let set_i16 = |b: &mut Vec<u8>, rel: usize, v: i16| {
        b[c_start + rel..c_start + rel + 2].copy_from_slice(&v.to_be_bytes());
    };
    set_i16(&mut tbl, 0, 75); // scriptPercentScaleDown
    set_i16(&mut tbl, 2, 55); // scriptScriptPercentScaleDown
    set_i16(&mut tbl, 12, 820); // axisHeight
    set_i16(&mut tbl, 36, 1100); // superscriptShiftUp
    set_i16(&mut tbl, 40, 950); // superscriptShiftUpCramped
    set_i16(&mut tbl, 144, 320); // fractionRuleThickness
    set_i16(&mut tbl, 196, 280); // radicalRuleThickness
    set_i16(&mut tbl, 212, 65); // radicalDegreeBottomRaisePercent

    tbl.extend_from_slice(&gi);
    tbl
}

#[test]
fn opentype_math_parses_dejavu_sans_and_serif_tables() {
    for path in [DEJAVU_SANS, DEJAVU_SERIF] {
        let mut bundle = FontBundle::new();
        let bytes = fs::read(path).unwrap();
        let fid = bundle.add_font(FontRole::Regular, bytes, 0).unwrap();
        let tbl = OpenTypeMathTable::from_font(&bundle, fid)
            .unwrap_or_else(|| panic!("expected MATH table in {path}"));

        assert_eq!(tbl.constants.script_percent_scale_down, 80);
        assert_eq!(tbl.constants.script_script_percent_scale_down, 60);
        assert!(tbl.constants.axis_height_em > 0.2);
        assert!(tbl.constants.fraction_rule_thickness_em > 0.02);
        assert!(tbl.constants.radical_rule_thickness_em > 0.02);
        assert!(
            !tbl.vert_variants.is_empty(),
            "expected vertical variants in {path}"
        );
        assert!(
            !tbl.horiz_variants.is_empty(),
            "expected horizontal variants in {path}"
        );

        let metrics = ResolvedMathMetrics::resolve(Some(&tbl), 12.0, true, false);
        assert!(metrics.from_opentype_table);
        assert!((metrics.script_scale - 0.80).abs() < 0.001);
        assert!((metrics.script_script_scale - 0.60).abs() < 0.001);
    }

    // Font without MATH table returns None and falls back cleanly.
    let mut ja = FontBundle::new();
    let ja_fid = ja
        .add_font(FontRole::Regular, fs::read(IPA_GOTHIC).unwrap(), 0)
        .unwrap();
    assert!(OpenTypeMathTable::from_font(&ja, ja_fid).is_none());
    let fallback = ResolvedMathMetrics::resolve(None, 12.0, false, false);
    assert!(!fallback.from_opentype_table);
    let frac = parse_mathml_xml(r#"<math><mfrac><mi>a</mi><mi>b</mi></mfrac></math>"#).unwrap();
    let boxed = layout_math(&frac, &MathEnv::default(), &ja);
    assert!(boxed.width_pt > 0.0);
}

#[test]
fn opentype_math_synthetic_table_overrides_constants_italics_and_accents() {
    let base_bytes = fs::read(DEJAVU_SANS).unwrap();
    let mut std_bundle = FontBundle::new();
    let std_fid = std_bundle
        .add_font(FontRole::Regular, base_bytes.clone(), 0)
        .unwrap();
    let f_gid = std_bundle.glyph_id_for_char(std_fid, 'f').unwrap();
    let x_gid = std_bundle.glyph_id_for_char(std_fid, 'x').unwrap();

    let synth_math = build_synthetic_math_table(f_gid, x_gid);
    let patched_bytes = patch_sfnt_table(&base_bytes, *b"MATH", &synth_math);
    let mut patched_bundle = FontBundle::new();
    let patched_fid = patched_bundle
        .add_font(FontRole::Regular, patched_bytes, 0)
        .unwrap();

    let patched_tbl = OpenTypeMathTable::from_font(&patched_bundle, patched_fid)
        .expect("patched font must expose synthetic MATH table");
    assert_eq!(patched_tbl.constants.script_percent_scale_down, 75);
    assert!((patched_tbl.italics_correction_em(f_gid).unwrap() - (400.0 / 2048.0)).abs() < 0.001);
    assert!(
        (patched_tbl.top_accent_attachment_em(x_gid).unwrap() - (900.0 / 2048.0)).abs() < 0.001
    );

    let env = MathEnv {
        base_font_size_pt: 12.0,
        display_style: true,
        ..MathEnv::default()
    };

    // 1. Fraction rule thickness & axis height
    let frac_node =
        parse_mathml_xml(r#"<math display="block"><mfrac><mi>a</mi><mi>b</mi></mfrac></math>"#)
            .unwrap();
    let std_frac = layout_math(&frac_node, &env, &std_bundle);
    let pat_frac = layout_math(&frac_node, &env, &patched_bundle);
    let frac_line = |b: &sorane_typeset::math::MathBox| {
        b.primitives
            .iter()
            .find_map(|p| match p {
                MathPrimitive::Line { y1, width_pt, .. } => Some((*y1, *width_pt)),
                _ => None,
            })
            .expect("fraction bar line")
    };
    let (std_y, std_w) = frac_line(&std_frac);
    let (pat_y, pat_w) = frac_line(&pat_frac);
    assert!(
        pat_w > std_w + 1.0,
        "synthetic MATH fractionRuleThickness should thicken bar: std={std_w}, pat={pat_w}"
    );
    assert!(
        pat_y < std_y - 0.5,
        "synthetic MATH axisHeight should raise bar: std={std_y}, pat={pat_y}"
    );

    // 2. Radical rule thickness
    let rad_node = parse_mathml_xml(r#"<math><msqrt><mi>x</mi></msqrt></math>"#).unwrap();
    let std_rad = layout_math(&rad_node, &env, &std_bundle);
    let pat_rad = layout_math(&rad_node, &env, &patched_bundle);
    let rad_stroke = |b: &sorane_typeset::math::MathBox| {
        b.primitives
            .iter()
            .find_map(|p| match p {
                MathPrimitive::Path {
                    stroke: Some((_, w)),
                    ..
                } => Some(*w),
                _ => None,
            })
            .expect("radical stroke")
    };
    assert!(
        rad_stroke(&pat_rad) > rad_stroke(&std_rad) + 0.8,
        "synthetic MATH radicalRuleThickness should thicken vinculum: std={}, pat={}",
        rad_stroke(&std_rad),
        rad_stroke(&pat_rad)
    );

    // 3. Superscript shift up + italics correction on f^2
    let sup_node = parse_mathml_xml(r#"<math><msup><mi>f</mi><mn>2</mn></msup></math>"#).unwrap();
    let std_sup = layout_math(&sup_node, &env, &std_bundle);
    let pat_sup = layout_math(&sup_node, &env, &patched_bundle);
    let find_run = |b: &sorane_typeset::math::MathBox, needle: &str| {
        b.primitives
            .iter()
            .find_map(|p| match p {
                MathPrimitive::TextRun {
                    x,
                    baseline_y,
                    text,
                    ..
                } if text == needle => Some((*x, *baseline_y)),
                _ => None,
            })
            .expect("text run")
    };
    let (std_2x, std_2y) = find_run(&std_sup, "2");
    let (pat_2x, pat_2y) = find_run(&pat_sup, "2");
    assert!(
        pat_2x > std_2x + 1.5,
        "synthetic italicsCorrection should push superscript right: std={std_2x}, pat={pat_2x}"
    );
    assert!(
        pat_2y < std_2y - 0.5,
        "synthetic superscriptShiftUp should raise superscript: std={std_2y}, pat={pat_2y}"
    );
    assert!(
        (pat_2y - (-1100.0 / 2048.0 * 12.0)).abs() < 0.01,
        "expected exact superscriptShiftUp (-6.445pt), got {pat_2y}"
    );

    // 4. Top accent attachment on x̂
    let acc_node =
        parse_mathml_xml(r#"<math><mover accent="true"><mi>x</mi><mo>^</mo></mover></math>"#)
            .unwrap();
    let std_acc = layout_math(&acc_node, &env, &std_bundle);
    let pat_acc = layout_math(&acc_node, &env, &patched_bundle);
    let (std_hat_x, _) = find_run(&std_acc, "^");
    let (pat_hat_x, _) = find_run(&pat_acc, "^");
    assert!(
        (pat_hat_x - std_hat_x).abs() > 0.5,
        "synthetic topAccentAttachment should shift accent horizontally: std={std_hat_x}, pat={pat_hat_x}"
    );

    // Also ensure FontId(0) matches patched_fid so check is explicit.
    assert_eq!(patched_fid, FontId(0));
}

#[test]
fn opentype_math_end_to_end_pdf_and_visual_check() {
    let mut fonts = FontBundle::new();
    fonts
        .add_font(FontRole::Regular, fs::read(DEJAVU_SERIF).unwrap(), 0)
        .unwrap();
    fonts
        .add_font(FontRole::Bold, fs::read(DEJAVU_SANS).unwrap(), 0)
        .unwrap();
    fonts
        .add_font(FontRole::CjkFallback, fs::read(IPA_GOTHIC).unwrap(), 0)
        .unwrap();

    let html = r#"<!doctype html><html lang="en"><head><style>
@page { size: A5; margin: 16mm; }
body { font-size: 10.5pt; line-height: 1.5; }
h1 { font-size: 14pt; margin-bottom: 8pt; }
p { margin-bottom: 6pt; }
</style></head><body>
<h1>OpenType MATH Showcase</h1>
<p>Quadratic formula:</p>
<math display="block">
  <mi>x</mi><mo>=</mo>
  <mfrac>
    <mrow><mo>−</mo><mi>b</mi><mo>±</mo><msqrt><mrow><msup><mi>b</mi><mn>2</mn></msup><mo>−</mo><mn>4</mn><mi>a</mi><mi>c</mi></mrow></msqrt></mrow>
    <mrow><mn>2</mn><mi>a</mi></mrow>
  </mfrac>
</math>
<p>Display summation and integral with limits:</p>
<math display="block">
  <munderover><mo>∑</mo><mrow><mi>k</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover>
  <mfrac><mn>1</mn><msup><mi>k</mi><mn>2</mn></msup></mfrac>
  <mo>=</mo>
  <msubsup><mo>∫</mo><mn>0</mn><mi>∞</mi></msubsup>
  <msup><mi>e</mi><mrow><mo>−</mo><msup><mi>x</mi><mn>2</mn></msup></mrow></msup>
  <mspace width="0.2em"/><mi>d</mi><mi>x</mi>
</math>
<p>Accents, roots, binomials, and 3×3 matrix:</p>
<math display="block">
  <mover accent="true"><mi>x</mi><mo>^</mo></mover><mo>+</mo>
  <mroot><mrow><mn>1</mn><mo>+</mo><msup><mi>f</mi><mn>2</mn></msup></mrow><mn>3</mn></mroot><mo>,</mo>
  <mspace width="0.6em"/>
  <mfenced><mtable>
    <mtr><mtd><mn>1</mn></mtd><mtd><mn>2</mn></mtd><mtd><mn>3</mn></mtd></mtr>
    <mtr><mtd><mn>4</mn></mtd><mtd><mn>5</mn></mtd><mtd><mn>6</mn></mtd></mtr>
    <mtr><mtd><mn>7</mn></mtd><mtd><mn>8</mn></mtd><mtd><mn>9</mn></mtd></mtr>
  </mtable></mfenced>
  <mspace width="0.6em"/>
  <mfenced><mfrac linethickness="0"><mi>n</mi><mi>k</mi></mfrac></mfenced>
</math>
</body></html>"#;

    let (tree_a, pdf_a) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    let (_, pdf_b) = render_html_to_pdf(html, &[], &fonts, &PdfOptions::default()).unwrap();
    assert_eq!(pdf_a, pdf_b, "OpenType MATH PDF must be byte-identical");

    let notdef_count = tree_a
        .pages
        .iter()
        .flat_map(|p| p.items.iter())
        .filter(|ti| match &ti.item {
            DrawItem::TextRun { glyphs, .. } => glyphs.iter().any(|g| g.glyph_id == 0),
            _ => false,
        })
        .count();
    assert_eq!(notdef_count, 0, "expected zero .notdef glyphs in showcase");

    let pdf = Pdf::new(Arc::new(pdf_a)).expect("parse PDF");
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let settings = RenderSettings {
        x_scale: 2.0,
        y_scale: 2.0,
        bg_color: WHITE,
        ..Default::default()
    };
    let out_dir = std::env::var_os("SORANE_AUDIT_PNG_DIR").map(PathBuf::from);
    for (idx, page) in pdf.pages().iter().enumerate() {
        let png = render(page, &cache, &interp, &settings)
            .into_png()
            .expect("encode PNG");
        if let Some(dir) = &out_dir {
            fs::create_dir_all(dir).expect("create SORANE_AUDIT_PNG_DIR");
            fs::write(dir.join(format!("opentype_math_p{}.png", idx + 1)), &png)
                .expect("write PNG");
        }
    }
}
