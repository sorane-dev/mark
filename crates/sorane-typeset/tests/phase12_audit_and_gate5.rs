// SPDX-License-Identifier: MIT OR Apache-2.0

//! Gate 5: Pure Rust PDF text extraction (`/ToUnicode` CMap + `/ActualText` IVS recovery),
//! `FragmentTree` geometry invariants, and dogfooding audit across real long-form documents.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use hayro::{
    RenderCache, RenderSettings,
    hayro_interpret::InterpreterSettings,
    hayro_syntax::{
        Pdf,
        content::ops::TypedInstruction,
        object::{Dict, Object, Stream, String as PdfString},
        page::Page,
    },
    render,
    vello_cpu::color::palette::css::WHITE,
};
use sorane_mark::{
    FootnoteMode, HeadingIds, RenderOptions, StandaloneOptions, WritingMode, render_standalone,
};
use sorane_typeset::{
    font::{FontBundle, FontRole},
    layout::{DrawItem, FragmentTree, SemanticTag},
    pdf::PdfOptions,
    render_html_to_pdf,
};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("resolve repo root")
}

fn load_deterministic_fonts() -> FontBundle {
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
            FontRole::Italic,
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Oblique.ttf",
        ),
        (
            FontRole::BoldItalic,
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-BoldOblique.ttf",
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
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("read font {path}: {e}"));
        bundle
            .add_font(role, bytes, 0)
            .unwrap_or_else(|e| panic!("load font {path}: {e}"));
    }
    bundle
}

#[derive(Default)]
struct ToUnicodeCMap {
    map_1b: HashMap<u8, String>,
    map_2b: HashMap<u16, String>,
    prefer_2b: bool,
}

impl ToUnicodeCMap {
    fn decode_bytes(&self, bytes: &[u8]) -> String {
        let mut out = String::new();
        let mut i = 0usize;
        while i < bytes.len() {
            if (self.prefer_2b || !self.map_2b.is_empty()) && i + 1 < bytes.len() {
                let code = u16::from_be_bytes([bytes[i], bytes[i + 1]]);
                if let Some(s) = self.map_2b.get(&code) {
                    out.push_str(s);
                    i += 2;
                    continue;
                }
            }
            if let Some(s) = self.map_1b.get(&bytes[i]) {
                out.push_str(s);
                i += 1;
            } else if self.prefer_2b && i + 1 < bytes.len() {
                // Unknown 2-byte CID: skip pair cleanly without misaligning following glyphs.
                i += 2;
            } else {
                if bytes[i].is_ascii_graphic() || bytes[i] == b' ' {
                    out.push(bytes[i] as char);
                }
                i += 1;
            }
        }
        out
    }
}

fn parse_hex_bytes(token: &str) -> Option<Vec<u8>> {
    let hex = token.strip_prefix('<')?.strip_suffix('>')?.trim();
    if hex.is_empty() || !hex.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    let b = hex.as_bytes();
    for pair in b.as_chunks::<2>().0 {
        let s = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some(out)
}

fn decode_utf16be(bytes: &[u8]) -> String {
    let data = bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes);
    let units: Vec<u16> = data
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    char::decode_utf16(units)
        .map(|r| r.unwrap_or('\u{FFFD}'))
        .collect()
}

fn decode_pdf_string_text(s: &PdfString<'_>) -> String {
    let raw = s.as_bytes();
    if raw.starts_with(&[0xFE, 0xFF]) {
        decode_utf16be(raw)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    }
}

fn next_hex_tokens(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(start) = rest.find('<') {
        let after = &rest[start..];
        let Some(end) = after.find('>') else {
            break;
        };
        out.push(&after[..=end]);
        rest = &after[end + 1..];
    }
    out
}

fn parse_tounicode_cmap(data: &[u8]) -> ToUnicodeCMap {
    let mut cmap = ToUnicodeCMap::default();
    let text = String::from_utf8_lossy(data);
    let mut mode = 0u8; // 0 = none, 1 = bfchar, 2 = bfrange

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.ends_with("beginbfchar") {
            mode = 1;
            continue;
        }
        if trimmed.ends_with("beginbfrange") {
            mode = 2;
            continue;
        }
        if trimmed == "endbfchar" || trimmed == "endbfrange" {
            mode = 0;
            continue;
        }

        match mode {
            1 => {
                let toks = next_hex_tokens(trimmed);
                if toks.len() >= 2
                    && let (Some(src), Some(dst)) =
                        (parse_hex_bytes(toks[0]), parse_hex_bytes(toks[1]))
                {
                    let decoded = decode_utf16be(&dst);
                    if src.len() == 2 {
                        cmap.prefer_2b = true;
                        cmap.map_2b
                            .insert(u16::from_be_bytes([src[0], src[1]]), decoded);
                    } else if src.len() == 1 {
                        cmap.map_1b.insert(src[0], decoded);
                    }
                }
            }
            2 => {
                let toks = next_hex_tokens(trimmed);
                if toks.len() >= 3
                    && let (Some(start_b), Some(end_b)) =
                        (parse_hex_bytes(toks[0]), parse_hex_bytes(toks[1]))
                {
                    let is_array = trimmed.contains('[');
                    if start_b.len() == 2 && end_b.len() == 2 {
                        cmap.prefer_2b = true;
                        let start = u16::from_be_bytes([start_b[0], start_b[1]]);
                        let end = u16::from_be_bytes([end_b[0], end_b[1]]);
                        if is_array {
                            for (offset, dst_tok) in toks[2..].iter().enumerate() {
                                let code = start.saturating_add(offset as u16);
                                if code > end {
                                    break;
                                }
                                if let Some(dst) = parse_hex_bytes(dst_tok) {
                                    cmap.map_2b.insert(code, decode_utf16be(&dst));
                                }
                            }
                        } else if let Some(base_dst) = parse_hex_bytes(toks[2]) {
                            let units: Vec<u16> = base_dst
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                                .collect();
                            if !units.is_empty() {
                                for code in start..=end {
                                    let delta = code - start;
                                    let mut cur = units.clone();
                                    let last = cur.len() - 1;
                                    cur[last] = cur[last].wrapping_add(delta);
                                    let s: String = char::decode_utf16(cur)
                                        .map(|r| r.unwrap_or('\u{FFFD}'))
                                        .collect();
                                    cmap.map_2b.insert(code, s);
                                }
                            }
                        }
                    } else if start_b.len() == 1 && end_b.len() == 1 {
                        let start = start_b[0];
                        let end = end_b[0];
                        if is_array {
                            for (offset, dst_tok) in toks[2..].iter().enumerate() {
                                let code = start.saturating_add(offset as u8);
                                if code > end {
                                    break;
                                }
                                if let Some(dst) = parse_hex_bytes(dst_tok) {
                                    cmap.map_1b.insert(code, decode_utf16be(&dst));
                                }
                            }
                        } else if let Some(base_dst) = parse_hex_bytes(toks[2]) {
                            let units: Vec<u16> = base_dst
                                .as_chunks::<2>()
                                .0
                                .iter()
                                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                                .collect();
                            if !units.is_empty() {
                                for code in start..=end {
                                    let delta = u16::from(code - start);
                                    let mut cur = units.clone();
                                    let last = cur.len() - 1;
                                    cur[last] = cur[last].wrapping_add(delta);
                                    let s: String = char::decode_utf16(cur)
                                        .map(|r| r.unwrap_or('\u{FFFD}'))
                                        .collect();
                                    cmap.map_1b.insert(code, s);
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    cmap
}

fn load_font_cmap(page: &Page<'_>, font_name: &[u8]) -> Option<ToUnicodeCMap> {
    let name = hayro::hayro_syntax::object::Name::new(font_name)?;
    let font_dict: Dict<'_> = page.resources().get_font(&name)?;
    let stream: Stream<'_> = font_dict.get(b"ToUnicode")?;
    let decoded = stream.decoded().ok()?;
    Some(parse_tounicode_cmap(&decoded))
}

fn extract_pdf_text_pages(pdf_bytes: &[u8]) -> Vec<String> {
    let pdf = Pdf::new(Arc::new(pdf_bytes.to_vec())).expect("parse valid PDF");
    let mut out_pages = Vec::new();

    for page in pdf.pages().iter() {
        let mut cmaps: HashMap<Vec<u8>, Option<ToUnicodeCMap>> = HashMap::new();
        let mut active_font: Option<Vec<u8>> = None;
        let mut mc_stack: Vec<bool> = Vec::new(); // true if frame set ActualText
        let mut actual_text_depth = 0usize;
        let mut page_text = String::new();

        let mut ops = page.typed_operations();
        while let Some(op) = ops.next() {
            match op {
                TypedInstruction::TextFont(tf) => {
                    let fname = tf.0.as_ref().to_vec();
                    cmaps
                        .entry(fname.clone())
                        .or_insert_with(|| load_font_cmap(page, &fname));
                    active_font = Some(fname);
                }
                TypedInstruction::BeginMarkedContent(_) => {
                    mc_stack.push(false);
                }
                TypedInstruction::BeginMarkedContentWithProperties(bmc) => {
                    let mut pushed_actual = false;
                    if let Object::Dict(dict) = bmc.1
                        && let Some(actual) = dict.get::<PdfString<'_>>(b"ActualText")
                    {
                        page_text.push_str(&decode_pdf_string_text(&actual));
                        actual_text_depth += 1;
                        pushed_actual = true;
                    }
                    mc_stack.push(pushed_actual);
                }
                TypedInstruction::EndMarkedContent(_) => {
                    if mc_stack.pop().unwrap_or(false) {
                        actual_text_depth = actual_text_depth.saturating_sub(1);
                    }
                }
                TypedInstruction::ShowText(st) => {
                    if actual_text_depth == 0 {
                        let raw = st.0.as_bytes();
                        if let Some(Some(cmap)) = active_font.as_ref().and_then(|f| cmaps.get(f)) {
                            page_text.push_str(&cmap.decode_bytes(raw));
                        } else {
                            page_text.push_str(&String::from_utf8_lossy(raw));
                        }
                    }
                }
                TypedInstruction::ShowTexts(arr) if actual_text_depth == 0 => {
                    let cmap_opt = active_font
                        .as_ref()
                        .and_then(|f| cmaps.get(f))
                        .and_then(Option::as_ref);
                    for elem in arr.0.iter::<Object<'_>>() {
                        if let Object::String(s) = elem {
                            let raw = s.as_bytes();
                            if let Some(cmap) = cmap_opt {
                                page_text.push_str(&cmap.decode_bytes(raw));
                            } else {
                                page_text.push_str(&String::from_utf8_lossy(raw));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        out_pages.push(page_text);
    }

    out_pages
}

fn assert_fragment_tree_invariants(label: &str, tree: &FragmentTree) {
    assert!(!tree.pages.is_empty(), "{label}: expected >= 1 page");

    let mut notdef_runs = 0usize;
    let mut margin_x_over = Vec::new();
    let mut margin_y_over = Vec::new();
    let mut text_overlaps = Vec::new();
    let mut svg_text_overlaps = Vec::new();

    for (pi, page) in tree.pages.iter().enumerate() {
        let pno = pi + 1;
        let cx0 = page.margin_pt.left;
        let cx1 = page.size.width_pt - page.margin_pt.right;
        let cy1 = page.size.height_pt - page.margin_pt.bottom;

        let mut text_boxes = Vec::new();
        let mut svg_boxes = Vec::new();

        for ti in &page.items {
            match &ti.item {
                DrawItem::Svg { rect, .. } => {
                    svg_boxes.push((rect.x, rect.y, rect.x + rect.w, rect.y + rect.h));
                }
                DrawItem::TextRun {
                    x,
                    baseline_y,
                    font_size_pt,
                    text,
                    glyphs,
                    advance_pt,
                    rotation_deg,
                    ..
                } => {
                    if glyphs.iter().any(|g| g.glyph_id == 0) {
                        notdef_runs += 1;
                    }
                    if matches!(ti.tag, SemanticTag::Artifact) {
                        continue;
                    }
                    let is_vert_upright = glyphs.iter().any(|g| g.y_advance_pt.abs() > 0.1);
                    if !is_vert_upright && rotation_deg.abs() < 1.0 {
                        if *x + *advance_pt > cx1 + 4.0 {
                            margin_x_over.push((pno, *x + *advance_pt - cx1, text.clone()));
                        }
                        if *baseline_y > cy1 + 6.0 {
                            margin_y_over.push((pno, *baseline_y - cy1, text.clone()));
                        }
                        if *advance_pt > 1.0 {
                            let bx0 = *x + 0.5;
                            let by0 = *baseline_y - *font_size_pt * 0.72;
                            let bx1 = *x + *advance_pt - 0.5;
                            let by1 = *baseline_y + *font_size_pt * 0.18;
                            if bx1 > bx0 && by1 > by0 {
                                text_boxes.push((bx0, by0, bx1, by1, text.clone()));
                            }
                        }
                    } else if is_vert_upright {
                        if *x < cx0 - 6.0 || *x > cx1 + 6.0 {
                            margin_x_over.push((pno, *x - cx0, text.clone()));
                        }
                        if *baseline_y + *advance_pt > cy1 + 18.0 {
                            margin_y_over.push((
                                pno,
                                *baseline_y + *advance_pt - cy1,
                                text.clone(),
                            ));
                        }
                    }
                }
                _ => {}
            }
        }

        for i in 0..text_boxes.len() {
            let (ax0, ay0, ax1, ay1, ref at) = text_boxes[i];
            for (bx0, by0, bx1, by1, bt) in &text_boxes[i + 1..] {
                let ox = ax1.min(*bx1) - ax0.max(*bx0);
                let oy = ay1.min(*by1) - ay0.max(*by0);
                if ox > 2.5 && oy > 2.5 {
                    text_overlaps.push((pno, ox, oy, at.clone(), bt.clone()));
                }
            }
            for &(sx0, sy0, sx1, sy1) in &svg_boxes {
                let ox = ax1.min(sx1) - ax0.max(sx0);
                let oy = ay1.min(sy1) - ay0.max(sy0);
                if ox > 3.0 && oy > 3.0 {
                    svg_text_overlaps.push((pno, ox, oy, at.clone()));
                }
            }
        }
    }

    assert_eq!(notdef_runs, 0, "{label}: found {notdef_runs} .notdef runs");
    assert!(
        margin_x_over.is_empty(),
        "{label}: horizontal margin overflow: {:?}",
        &margin_x_over[..margin_x_over.len().min(5)]
    );
    assert!(
        margin_y_over.is_empty(),
        "{label}: vertical margin overflow: {:?}",
        &margin_y_over[..margin_y_over.len().min(5)]
    );
    assert!(
        text_overlaps.is_empty(),
        "{label}: text/text overlap: {:?}",
        &text_overlaps[..text_overlaps.len().min(5)]
    );
    assert!(
        svg_text_overlaps.is_empty(),
        "{label}: svg/text overlap: {:?}",
        &svg_text_overlaps[..svg_text_overlaps.len().min(5)]
    );
}

fn rasterize_pages(pdf_bytes: &[u8], save_prefix: Option<&str>) -> Vec<Vec<u8>> {
    let pdf = Pdf::new(Arc::new(pdf_bytes.to_vec())).expect("parse PDF");
    let cache = RenderCache::new();
    let interp = InterpreterSettings::default();
    let settings = RenderSettings {
        x_scale: 2.0,
        y_scale: 2.0,
        bg_color: WHITE,
        ..Default::default()
    };
    let out_dir = std::env::var_os("SORANE_AUDIT_PNG_DIR").map(PathBuf::from);
    let mut pngs = Vec::new();
    for (idx, page) in pdf.pages().iter().enumerate() {
        let pix = render(page, &cache, &interp, &settings);
        let png = pix.into_png().expect("encode PNG");
        if let (Some(dir), Some(prefix)) = (&out_dir, save_prefix) {
            fs::create_dir_all(dir).expect("create SORANE_AUDIT_PNG_DIR");
            fs::write(dir.join(format!("{prefix}_p{}.png", idx + 1)), &png)
                .expect("write audit PNG");
        }
        pngs.push(png);
    }
    pngs
}

fn render_md_doc(
    rel_path: &str,
    page_size: &str,
    writing_mode: WritingMode,
    highlight_code: bool,
    fonts: &FontBundle,
) -> (FragmentTree, Vec<u8>) {
    let md = fs::read_to_string(repo_root().join(rel_path)).expect("read markdown fixture");
    let render_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        footnotes: FootnoteMode::InlinePaged,
        sectionize: true,
        highlight_code,
        ..RenderOptions::default()
    };
    let standalone_opts = StandaloneOptions {
        page_size: Some(page_size.to_owned()),
        writing_mode,
        paged_footnotes_css: true,
        print_styles: true,
        ..StandaloneOptions::default()
    };
    let html = render_standalone(&md, &render_opts, None, &standalone_opts)
        .unwrap_or_else(|e| panic!("render standalone {rel_path}: {e:?}"));
    render_html_to_pdf(&html, &[], fonts, &PdfOptions::default())
        .unwrap_or_else(|e| panic!("render PDF {rel_path}: {e:?}"))
}

#[test]
fn gate5_horizontal_book_pdf_text_extraction_and_invariants() {
    let fonts = load_deterministic_fonts();
    let (tree_a, pdf_a) = render_md_doc(
        "tests/fixtures/typesetting/01-horizontal-book.md",
        "A4",
        WritingMode::Horizontal,
        true,
        &fonts,
    );
    let (_, pdf_b) = render_md_doc(
        "tests/fixtures/typesetting/01-horizontal-book.md",
        "A4",
        WritingMode::Horizontal,
        true,
        &fonts,
    );

    assert_eq!(pdf_a, pdf_b, "horizontal book PDF must be byte-identical");
    assert_fragment_tree_invariants("01-horizontal-book", &tree_a);

    let extracted = extract_pdf_text_pages(&pdf_a).join("\n");
    assert!(!extracted.trim().is_empty(), "expected extracted PDF text");
    for needle in ["横書き", "脚注"] {
        assert!(
            extracted.contains(needle),
            "expected extracted horizontal book text to contain {needle:?}"
        );
    }

    let pngs_a = rasterize_pages(&pdf_a, None);
    let pngs_b = rasterize_pages(&pdf_b, None);
    assert_eq!(pngs_a, pngs_b, "rasterized PNGs must be byte-identical");
}

#[test]
fn gate5_vertical_ja_book_tounicode_and_ivs_extraction() {
    let fonts = load_deterministic_fonts();
    let (tree, pdf_bytes) = render_md_doc(
        "tests/fixtures/typesetting/02-vertical-ja-book.md",
        "JIS-B5",
        WritingMode::Vertical,
        false,
        &fonts,
    );

    assert_fragment_tree_invariants("02-vertical-ja-book", &tree);

    let extracted = extract_pdf_text_pages(&pdf_bytes).join("\n");
    for needle in [
        "漢字",
        "かんじ",
        "東京駅",
        "とうきょうえき",
        "25",
        "葛\u{E0100}飾区",
        "葛\u{E0101}城市",
        "渡邉\u{E0100}",
    ] {
        assert!(
            extracted.contains(needle),
            "expected vertical PDF ToUnicode/ActualText to recover {needle:?}; got snippet: {:?}",
            extracted.chars().take(400).collect::<String>()
        );
    }

    rasterize_pages(&pdf_bytes, None);
}

#[test]
fn gate5_dogfood_diagrams_v05_and_soranedocs_security_blocks() {
    let fonts = load_deterministic_fonts();

    // 1. Regression check for `.sorane-link-card` Flex QR SVG overlap in diagrams-and-charts.md.
    let (diag_tree, diag_pdf) = render_md_doc(
        "examples/diagrams-and-charts.md",
        "A4",
        WritingMode::Horizontal,
        true,
        &fonts,
    );
    assert_fragment_tree_invariants("diagrams-and-charts", &diag_tree);
    rasterize_pages(&diag_pdf, Some("diagrams"));

    // 2. v05-machine-readable.md
    let (v05_tree, v05_pdf) = render_md_doc(
        "examples/v05-machine-readable.md",
        "A4",
        WritingMode::Horizontal,
        true,
        &fonts,
    );
    assert_fragment_tree_invariants("v05-machine-readable", &v05_tree);
    rasterize_pages(&v05_pdf, None);

    // 3. 03-soranedocs-compat.md (includes resolved security blocks & ::: bibliography ja-JP)
    let (compat_tree, compat_pdf) = render_md_doc(
        "tests/fixtures/typesetting/03-soranedocs-compat.md",
        "A4",
        WritingMode::Horizontal,
        false,
        &fonts,
    );
    assert_fragment_tree_invariants("03-soranedocs-compat", &compat_tree);
    let compat_text = extract_pdf_text_pages(&compat_pdf).join("\n");
    for needle in ["example[.]invalid", "Phase 0", "監査所見サマリ"] {
        assert!(
            compat_text.contains(needle),
            "expected security block text {needle:?} in extracted compat PDF"
        );
    }
    rasterize_pages(&compat_pdf, Some("compat"));

    // 4. Long-form docs/sorane-mark-guide.md
    let (guide_tree, guide_pdf) = render_md_doc(
        "docs/sorane-mark-guide.md",
        "A4",
        WritingMode::Horizontal,
        true,
        &fonts,
    );
    assert!(
        guide_tree.pages.len() >= 15,
        "guide should span >= 15 pages"
    );
    assert_fragment_tree_invariants("sorane-mark-guide", &guide_tree);
    rasterize_pages(&guide_pdf, None);
}
