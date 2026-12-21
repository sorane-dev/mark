// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure Rust PDF backend powered by `krilla` and `krilla-svg`.
//!
//! Supports commercial print boxes (`/MediaBox`, `/BleedBox`, `/TrimBox`), crop and registration
//! marks, `DeviceCMYK` and PDF `Separation` spot colors, clickable link annotations, and
//! `PDF/A-2b` / `PDF/UA-1` conformance validation.

use std::num::{NonZeroU16, NonZeroU32};

use krilla::{
    Document, SerializeSettings,
    action::{Action, LinkAction},
    annotation::{Annotation, LinkAnnotation, Target},
    color::{
        Color, cmyk, rgb,
        separation::{self, SeparationColorant, SeparationSpace},
    },
    configure::{Accessibility, Archival, Configuration, ConfigurationBuilder},
    destination::{Destination, XyzDestination},
    geom::{PathBuilder, Point, Rect, Size, Transform},
    icc::ICCProfile,
    image::Image,
    metadata::{DateTime, Metadata},
    num::NormalizedF32,
    outline::{Outline, OutlineNode},
    page::PageSettings,
    paint::{Fill, FillRule, LineCap, LineJoin, Stroke},
    surface::Surface,
    tagging::{
        Artifact, ArtifactType, ContentTag, Identifier, TableHeaderScope, Tag, TagGroup, TagTree,
    },
    text::{Font, GlyphId, KrillaGlyph},
};
#[cfg(feature = "svg")]
use krilla_svg::{SurfaceExt as _, SvgSettings};

use crate::{
    TypesetError,
    font::{FontBundle, ShapedGlyph},
    inline::PaintColor,
    layout::{
        DrawItem, FragmentTree, ImageFormat, PageFragment, PathCommand, SemanticTag, TableCellTag,
    },
};

/// Margin reserved around the bleed box when crop or registration marks are enabled (`pt`).
const MARKS_PAD_PT: f32 = 18.0;

/// PDF conformance standard enforced by `krilla` validators during export.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PdfStandard {
    /// Standard PDF 1.7 without strict archival/accessibility validation.
    #[default]
    Default,
    /// ISO 19005-2 PDF/A-2b archival conformance.
    PdfA2b,
    /// ISO 14289-1 PDF/UA-1 universal accessibility conformance.
    PdfUa1,
    /// Dual PDF/A-2b + PDF/UA-1 archival and accessible PDF conformance.
    PdfA2bUa1,
}

impl PdfStandard {
    fn is_validated(self) -> bool {
        !matches!(self, Self::Default)
    }

    fn is_ua1(self) -> bool {
        matches!(self, Self::PdfUa1 | Self::PdfA2bUa1)
    }
}

/// Options controlling PDF serialization.
#[derive(Debug, Clone)]
pub struct PdfOptions {
    /// Document title embedded in PDF metadata.
    pub title: Option<String>,
    /// RFC 3066 document language tag (e.g. `ja`, `en`).
    pub lang: Option<String>,
    /// Emit Tagged PDF structure tree (`/StructTreeRoot`).
    pub tagged: bool,
    /// Optional archival/accessibility conformance standard enforced during serialization.
    pub standard: PdfStandard,
    /// Emit clickable PDF link annotations for `DrawItem::TextRun` items with `href`.
    pub enable_links: bool,
    /// Optional 4-channel CMYK ICC profile bytes required when combining CMYK with PDF/A.
    pub cmyk_profile: Option<Vec<u8>>,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            title: None,
            lang: None,
            tagged: true,
            standard: PdfStandard::Default,
            enable_links: true,
            cmyk_profile: None,
        }
    }
}

fn page_trim_offset(page: &PageFragment) -> f32 {
    let bleed = page.bleed_pt.max(0.0);
    let marks_pad = if page.marks.any() { MARKS_PAD_PT } else { 0.0 };
    bleed + marks_pad
}

fn to_krilla_color(c: &PaintColor) -> Color {
    match c {
        PaintColor::Rgba(rgba) => rgb::Color::new(rgba.r, rgba.g, rgba.b).into(),
        PaintColor::Cmyk { c, m, y, k, .. } => cmyk::Color::new(*c, *m, *y, *k).into(),
        PaintColor::Spot {
            name,
            tint,
            fallback,
        } => {
            let space = SeparationSpace::new(
                SeparationColorant::Custom(name.clone()),
                rgb::Color::new(fallback.r, fallback.g, fallback.b).into(),
            );
            separation::Color::new(*tint, space).into()
        }
    }
}

fn to_krilla_fill(c: &PaintColor) -> Fill {
    Fill {
        paint: to_krilla_color(c).into(),
        opacity: NormalizedF32::new(f32::from(c.alpha()) / 255.0).unwrap_or(NormalizedF32::ONE),
        rule: FillRule::NonZero,
    }
}

fn to_krilla_stroke(c: &PaintColor, width_pt: f32) -> Stroke {
    Stroke {
        paint: to_krilla_color(c).into(),
        width: width_pt.max(0.1),
        opacity: NormalizedF32::new(f32::from(c.alpha()) / 255.0).unwrap_or(NormalizedF32::ONE),
        ..Default::default()
    }
}

fn make_tag_group(tag: &SemanticTag, item: &DrawItem, is_ua1: bool) -> TagGroup {
    match tag {
        SemanticTag::Heading(level) => {
            let lvl = NonZeroU16::new(u16::from((*level).clamp(1, 6))).unwrap();
            let title = match item {
                DrawItem::TextRun { text, .. } if !text.trim().is_empty() => {
                    Some(text.trim().to_owned())
                }
                _ if is_ua1 => Some("Heading".to_owned()),
                _ => None,
            };
            TagGroup::new(Tag::Hn(lvl, title))
        }
        SemanticTag::Paragraph => TagGroup::new(Tag::P),
        SemanticTag::BlockQuote => TagGroup::new(Tag::BlockQuote),
        SemanticTag::Code => TagGroup::new(Tag::Code),
        SemanticTag::ListItem => TagGroup::new(Tag::LI),
        SemanticTag::Table => TagGroup::new(Tag::Table),
        SemanticTag::TableRow => TagGroup::new(Tag::TR),
        SemanticTag::TableHeaderCell => TagGroup::new(Tag::TH(TableHeaderScope::Column)),
        SemanticTag::TableDataCell => TagGroup::new(Tag::TD),
        SemanticTag::StructuredTableCell(cell) => table_cell_group(cell),
        SemanticTag::Figure { alt } => {
            let alt_opt = if !alt.trim().is_empty() {
                Some(alt.clone())
            } else if is_ua1 {
                Some("Figure".to_owned())
            } else {
                None
            };
            TagGroup::new(Tag::Figure(alt_opt))
        }
        SemanticTag::Footnote => TagGroup::new(Tag::Note),
        SemanticTag::List
        | SemanticTag::Section
        | SemanticTag::Document
        | SemanticTag::Artifact => TagGroup::new(Tag::Section),
    }
}

fn span_attr(span: usize) -> Option<NonZeroU32> {
    let span = u32::try_from(span).ok()?;
    NonZeroU32::new(span).filter(|value| value.get() > 1)
}

fn table_cell_group(cell: &TableCellTag) -> TagGroup {
    let rows = span_attr(cell.rowspan);
    let columns = span_attr(cell.colspan);
    if cell.header {
        TagGroup::new(
            Tag::TH(TableHeaderScope::Column)
                .with_row_span(rows)
                .with_col_span(columns),
        )
    } else {
        TagGroup::new(Tag::TD.with_row_span(rows).with_col_span(columns))
    }
}

struct TaggedTable {
    id: usize,
    table: TagGroup,
    row: Option<(usize, TagGroup)>,
    cell: Option<(usize, TagGroup)>,
}

impl TaggedTable {
    fn new(id: usize) -> Self {
        Self {
            id,
            table: TagGroup::new(Tag::Table),
            row: None,
            cell: None,
        }
    }

    fn flush_cell(&mut self) {
        if let Some((_, cell)) = self.cell.take()
            && let Some((_, row)) = &mut self.row
        {
            row.push(cell);
        }
    }

    fn flush_row(&mut self) {
        self.flush_cell();
        if let Some((_, row)) = self.row.take() {
            self.table.push(row);
        }
    }

    fn push(&mut self, cell: &TableCellTag, content: Identifier) {
        if self
            .row
            .as_ref()
            .is_none_or(|(index, _)| *index != cell.row)
        {
            self.flush_row();
            self.row = Some((cell.row, TagGroup::new(Tag::TR)));
        }
        if self
            .cell
            .as_ref()
            .is_none_or(|(index, _)| *index != cell.column)
        {
            self.flush_cell();
            self.cell = Some((cell.column, table_cell_group(cell)));
        }
        if let Some((_, group)) = &mut self.cell {
            group.push(content);
        }
    }

    fn finish(mut self) -> TagGroup {
        self.flush_row();
        self.table
    }
}

fn build_krilla_glyphs(
    glyphs: &[ShapedGlyph],
    text: &str,
    font_size_pt: f32,
    skip_notdef: bool,
) -> Vec<KrillaGlyph> {
    if glyphs.is_empty() || font_size_pt <= 0.0 {
        return Vec::new();
    }
    let inv = 1.0 / font_size_pt;
    let text_len = text.len();

    // Precompute sorted unique cluster start offsets to assign valid UTF-8 byte ranges.
    let mut clusters: Vec<usize> = glyphs
        .iter()
        .map(|g| (g.cluster as usize).min(text_len))
        .collect();
    clusters.sort_unstable();
    clusters.dedup();

    glyphs
        .iter()
        .filter(|g| !skip_notdef || g.glyph_id != 0)
        .map(|g| {
            let start = (g.cluster as usize).min(text_len);
            let end = match clusters.binary_search(&start) {
                Ok(pos) => clusters.get(pos + 1).copied().unwrap_or(text_len),
                Err(_) => text_len,
            };
            let range =
                if start <= end && text.is_char_boundary(start) && text.is_char_boundary(end) {
                    start..end
                } else {
                    0..text_len
                };
            KrillaGlyph::new(
                GlyphId::new(g.glyph_id),
                g.x_advance_pt * inv,
                g.x_offset_pt * inv,
                g.y_offset_pt * inv,
                g.y_advance_pt * inv,
                range,
                None,
            )
        })
        .collect()
}

fn push_circle_path(pb: &mut PathBuilder, cx: f32, cy: f32, r: f32) {
    // 4-segment cubic Bezier approximation of a circle.
    const K: f32 = 0.552_284_8;
    let kr = K * r;
    pb.move_to(cx + r, cy);
    pb.cubic_to(cx + r, cy + kr, cx + kr, cy + r, cx, cy + r);
    pb.cubic_to(cx - kr, cy + r, cx - r, cy + kr, cx - r, cy);
    pb.cubic_to(cx - r, cy - kr, cx - kr, cy - r, cx, cy - r);
    pb.cubic_to(cx + kr, cy - r, cx + r, cy - kr, cx + r, cy);
    pb.close();
}

fn push_rounded_rect_path(pb: &mut PathBuilder, rect: crate::layout::RectPt, radius_pt: f32) {
    let r = radius_pt.max(0.0).min(rect.w * 0.5).min(rect.h * 0.5);
    if r <= 0.05 {
        if let Some(rr) = Rect::from_xywh(rect.x, rect.y, rect.w, rect.h) {
            pb.push_rect(rr);
        }
        return;
    }
    const K: f32 = 0.552_284_8;
    let kr = K * r;
    let x0 = rect.x;
    let y0 = rect.y;
    let x1 = rect.x + rect.w;
    let y1 = rect.y + rect.h;

    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.cubic_to(x1 - r + kr, y0, x1, y0 + r - kr, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + kr, x1 - r + kr, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.cubic_to(x0 + r - kr, y1, x0, y1 - r + kr, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.cubic_to(x0, y0 + r - kr, x0 + r - kr, y0, x0 + r, y0);
    pb.close();
}

#[allow(clippy::too_many_arguments)]
fn draw_print_marks(
    surface: &mut Surface<'_>,
    page_frag: &PageFragment,
    offset: f32,
    bleed: f32,
    trim_w: f32,
    trim_h: f32,
    media_w: f32,
    media_h: f32,
) {
    let mark_color = PaintColor::BLACK;
    let stroke = to_krilla_stroke(&mark_color, 0.35);
    let mut pb = PathBuilder::new();

    if page_frag.marks.crop {
        let gap = bleed + 2.0;
        let len = 12.0_f32;
        let x0 = offset;
        let x1 = offset + trim_w;
        let y0 = offset;
        let y1 = offset + trim_h;

        // Top-left
        pb.move_to(x0 - gap - len, y0);
        pb.line_to(x0 - gap, y0);
        pb.move_to(x0, y0 - gap - len);
        pb.line_to(x0, y0 - gap);

        // Top-right
        pb.move_to(x1 + gap, y0);
        pb.line_to(x1 + gap + len, y0);
        pb.move_to(x1, y0 - gap - len);
        pb.line_to(x1, y0 - gap);

        // Bottom-left
        pb.move_to(x0 - gap - len, y1);
        pb.line_to(x0 - gap, y1);
        pb.move_to(x0, y1 + gap);
        pb.line_to(x0, y1 + gap + len);

        // Bottom-right
        pb.move_to(x1 + gap, y1);
        pb.line_to(x1 + gap + len, y1);
        pb.move_to(x1, y1 + gap);
        pb.line_to(x1, y1 + gap + len);
    }

    if page_frag.marks.cross {
        let r = 3.0_f32;
        let arm = 5.0_f32;
        let centers = [
            (media_w * 0.5, MARKS_PAD_PT * 0.5),
            (media_w * 0.5, media_h - MARKS_PAD_PT * 0.5),
            (MARKS_PAD_PT * 0.5, media_h * 0.5),
            (media_w - MARKS_PAD_PT * 0.5, media_h * 0.5),
        ];
        for (cx, cy) in centers {
            push_circle_path(&mut pb, cx, cy, r);
            pb.move_to(cx - arm, cy);
            pb.line_to(cx + arm, cy);
            pb.move_to(cx, cy - arm);
            pb.line_to(cx, cy + arm);
        }
    }

    if let Some(path) = pb.finish() {
        surface.set_fill(None);
        surface.set_stroke(Some(stroke));
        surface.draw_path(&path);
    }
}

fn build_configuration(standard: PdfStandard) -> Result<Configuration, TypesetError> {
    let builder = match standard {
        PdfStandard::Default => return Ok(Configuration::default()),
        PdfStandard::PdfA2b => ConfigurationBuilder::new().with_archival_validator(Archival::A2_B),
        PdfStandard::PdfUa1 => {
            ConfigurationBuilder::new().with_accessibility_validator(Accessibility::UA1)
        }
        PdfStandard::PdfA2bUa1 => ConfigurationBuilder::new()
            .with_archival_validator(Archival::A2_B)
            .with_accessibility_validator(Accessibility::UA1),
    };
    builder
        .finish()
        .map_err(|e| TypesetError::PdfEncode(format!("invalid PDF configuration: {e:?}")))
}

/// Render a paginated [`FragmentTree`] into deterministic PDF bytes using `krilla` and `krilla-svg`.
pub fn render_pdf(
    tree: &FragmentTree,
    fonts: &FontBundle,
    options: &PdfOptions,
) -> Result<Vec<u8>, TypesetError> {
    if fonts.is_empty() {
        return Err(TypesetError::NoFontsLoaded);
    }

    let is_validated = options.standard.is_validated();
    let is_ua1 = options.standard.is_ua1();
    let effective_tagged = options.tagged || is_ua1;
    let configuration = build_configuration(options.standard)?;
    let cmyk_profile = match options.cmyk_profile {
        Some(ref bytes) => Some(
            ICCProfile::<4>::new(bytes)
                .ok_or_else(|| TypesetError::PdfEncode("invalid CMYK ICC profile".to_owned()))?,
        ),
        None => None,
    };

    let settings = SerializeSettings {
        enable_tagging: effective_tagged,
        compress_content_streams: true,
        xmp_metadata: is_validated,
        cmyk_profile,
        configuration,
        ..Default::default()
    };
    let mut doc = Document::new_with(settings);

    // Deterministic metadata (deliberately no wall-clock timestamps).
    let mut meta = Metadata::new().producer("sorane-typeset".to_owned());
    let effective_title = options
        .title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| is_ua1.then(|| "Untitled Document".to_owned()));
    if let Some(ref title) = effective_title {
        meta = meta.title(title.clone());
    }
    let effective_lang = options
        .lang
        .clone()
        .filter(|l| !l.trim().is_empty())
        .or_else(|| is_ua1.then(|| "und".to_owned()));
    if let Some(lang) = effective_lang {
        meta = meta.language(lang);
    }
    if is_validated {
        // Fixed deterministic date (zero wall-clock dependency) required by PDF/A-2b.
        meta = meta.creation_date(DateTime::new(2026).month(1).day(1));
    }
    doc.set_metadata(meta);

    let krilla_fonts: Vec<Font> = fonts
        .faces()
        .iter()
        .filter_map(|f| Font::new(f.data.as_ref().clone().into(), f.face_index))
        .collect();
    if krilla_fonts.len() != fonts.faces().len() {
        return Err(TypesetError::FontLoad(
            "failed to register one or more font faces with krilla".to_owned(),
        ));
    }
    #[cfg(not(feature = "svg"))]
    if tree.pages.iter().any(|p| {
        p.items
            .iter()
            .any(|ti| matches!(ti.item, DrawItem::Svg { .. }))
    }) {
        return Err(TypesetError::SvgDecode(
            "SVG embedding requires the `svg` feature".to_owned(),
        ));
    }
    #[cfg(feature = "svg")]
    let usvg_fontdb = fonts.build_usvg_fontdb();
    #[cfg(feature = "svg")]
    let svg_settings = SvgSettings {
        embed_text: true,
        filter_scale: 2.0,
    };

    let page_offsets: Vec<f32> = tree.pages.iter().map(page_trim_offset).collect();
    let mut tag_tree = TagTree::new();
    let mut doc_group = TagGroup::new(Tag::Part);
    let mut table_tags: Option<TaggedTable> = None;

    for (page_idx, page_frag) in tree.pages.iter().enumerate() {
        let trim_w = page_frag.size.width_pt;
        let trim_h = page_frag.size.height_pt;
        let bleed = page_frag.bleed_pt.max(0.0);
        let has_marks = page_frag.marks.any();
        let offset = page_offsets[page_idx];
        let media_w = trim_w + 2.0 * offset;
        let media_h = trim_h + 2.0 * offset;

        let Some(mut page_settings) = PageSettings::from_wh(media_w, media_h) else {
            continue;
        };
        if bleed > 0.0 || has_marks {
            page_settings = page_settings
                .with_trim_box(Rect::from_xywh(offset, offset, trim_w, trim_h))
                .with_bleed_box(Rect::from_xywh(
                    offset - bleed,
                    offset - bleed,
                    trim_w + 2.0 * bleed,
                    trim_h + 2.0 * bleed,
                ));
        }

        let media_bbox = Rect::from_xywh(0.0, 0.0, media_w, media_h);
        let mut page = doc.start_page_with(page_settings);
        let mut surface = page.surface();
        let mut page_links: Vec<(Rect, Target, String)> = Vec::new();

        if offset > 0.0 {
            surface.push_transform(&Transform::from_translate(offset, offset));
        }

        for tagged in &page_frag.items {
            let is_artifact = matches!(
                tagged.tag,
                SemanticTag::Artifact
                    | SemanticTag::StructuredTableCell(TableCellTag { repeated: true, .. })
            );

            let ident = if effective_tagged {
                if is_artifact {
                    Some(surface.start_tagged(ContentTag::Artifact(Artifact {
                        kind: ArtifactType::Other,
                        bbox: media_bbox,
                    })))
                } else {
                    Some(surface.start_tagged(ContentTag::Other))
                }
            } else {
                None
            };

            match &tagged.item {
                DrawItem::Rect { rect, fill, stroke } => {
                    if rect.w > 0.0 && rect.h > 0.0 {
                        let mut pb = PathBuilder::new();
                        if let Some(r) = Rect::from_xywh(rect.x, rect.y, rect.w, rect.h) {
                            pb.push_rect(r);
                            if let Some(path) = pb.finish() {
                                surface.set_fill(fill.as_ref().map(to_krilla_fill));
                                surface.set_stroke(
                                    stroke.as_ref().map(|(c, w)| to_krilla_stroke(c, *w)),
                                );
                                surface.draw_path(&path);
                            }
                        }
                    }
                }
                DrawItem::RoundedRect {
                    rect,
                    radius_pt,
                    fill,
                    stroke,
                } => {
                    if rect.w > 0.0 && rect.h > 0.0 {
                        let mut pb = PathBuilder::new();
                        push_rounded_rect_path(&mut pb, *rect, *radius_pt);
                        if let Some(path) = pb.finish() {
                            surface.set_fill(fill.as_ref().map(to_krilla_fill));
                            surface
                                .set_stroke(stroke.as_ref().map(|(c, w)| to_krilla_stroke(c, *w)));
                            surface.draw_path(&path);
                        }
                    }
                }
                DrawItem::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    color,
                    width_pt,
                } => {
                    let mut pb = PathBuilder::new();
                    pb.move_to(*x1, *y1);
                    pb.line_to(*x2, *y2);
                    if let Some(path) = pb.finish() {
                        surface.set_fill(None);
                        surface.set_stroke(Some(to_krilla_stroke(color, *width_pt)));
                        surface.draw_path(&path);
                    }
                }
                DrawItem::Path {
                    commands,
                    fill,
                    stroke,
                } => {
                    if !commands.is_empty() {
                        let mut pb = PathBuilder::new();
                        for cmd in commands {
                            match cmd {
                                PathCommand::MoveTo { x, y } => pb.move_to(*x, *y),
                                PathCommand::LineTo { x, y } => pb.line_to(*x, *y),
                                PathCommand::CubicTo {
                                    cx1,
                                    cy1,
                                    cx2,
                                    cy2,
                                    x,
                                    y,
                                } => pb.cubic_to(*cx1, *cy1, *cx2, *cy2, *x, *y),
                                PathCommand::Close => pb.close(),
                            }
                        }
                        if let Some(path) = pb.finish() {
                            surface.set_fill(fill.as_ref().map(to_krilla_fill));
                            surface.set_stroke(stroke.as_ref().map(|(c, w)| {
                                let mut s = to_krilla_stroke(c, *w);
                                s.line_cap = LineCap::Round;
                                s.line_join = LineJoin::Miter;
                                s.miter_limit = 4.0;
                                s
                            }));
                            surface.draw_path(&path);
                        }
                    }
                }
                DrawItem::TextRun {
                    x,
                    baseline_y,
                    font_id,
                    font_size_pt,
                    color,
                    text,
                    glyphs,
                    advance_pt,
                    rotation_deg,
                    href,
                } => {
                    if let Some(font) = krilla_fonts.get(font_id.0)
                        && !glyphs.is_empty()
                    {
                        let kg = build_krilla_glyphs(glyphs, text, *font_size_pt, is_validated);
                        if !kg.is_empty() {
                            surface.set_fill(Some(to_krilla_fill(color)));
                            surface.set_stroke(None);
                            if rotation_deg.abs() > 0.01 {
                                surface.push_transform(&Transform::from_rotate_at(
                                    *rotation_deg,
                                    *x,
                                    *baseline_y,
                                ));
                                surface.draw_glyphs(
                                    Point::from_xy(*x, *baseline_y),
                                    &kg,
                                    font.clone(),
                                    text,
                                    *font_size_pt,
                                    false,
                                );
                                surface.pop();
                            } else {
                                surface.draw_glyphs(
                                    Point::from_xy(*x, *baseline_y),
                                    &kg,
                                    font.clone(),
                                    text,
                                    *font_size_pt,
                                    false,
                                );
                            }
                        }
                    }

                    if options.enable_links
                        && let Some(url) = href.as_deref()
                    {
                        let target = if let Some(frag) = url.strip_prefix('#') {
                            tree.anchors.get(frag).map(|anchor| {
                                let tgt_off =
                                    page_offsets.get(anchor.page_index).copied().unwrap_or(0.0);
                                Target::Destination(Destination::Xyz(XyzDestination::new(
                                    anchor.page_index,
                                    Point::from_xy(0.0, anchor.y_pt + tgt_off),
                                )))
                            })
                        } else if url.starts_with("http://")
                            || url.starts_with("https://")
                            || url.starts_with("mailto:")
                        {
                            Some(Target::Action(Action::Link(LinkAction::new(
                                url.to_owned(),
                            ))))
                        } else {
                            None
                        };
                        if let Some(target) = target {
                            let link_rect = if rotation_deg.abs() > 0.01 {
                                Rect::from_xywh(
                                    offset + *x - *font_size_pt * 0.5,
                                    offset + *baseline_y,
                                    *font_size_pt * 1.15,
                                    advance_pt.max(*font_size_pt * 0.5),
                                )
                            } else {
                                Rect::from_xywh(
                                    offset + *x,
                                    offset + *baseline_y - *font_size_pt * 0.85,
                                    advance_pt.max(*font_size_pt * 0.5),
                                    *font_size_pt * 1.15,
                                )
                            };
                            if let Some(rect) = link_rect {
                                let alt = if !text.trim().is_empty() {
                                    text.trim().to_owned()
                                } else {
                                    url.to_owned()
                                };
                                page_links.push((rect, target, alt));
                            }
                        }
                    }
                }
                #[cfg(feature = "svg")]
                DrawItem::Svg { rect, svg_bytes } => {
                    let opts = usvg::Options {
                        fontdb: usvg_fontdb.clone(),
                        ..Default::default()
                    };
                    if let Ok(svg_tree) = usvg::Tree::from_data(svg_bytes, &opts)
                        && let Some(size) = Size::from_wh(rect.w.max(1.0), rect.h.max(1.0))
                    {
                        surface.push_transform(&Transform::from_translate(rect.x, rect.y));
                        surface.draw_svg(&svg_tree, size, svg_settings);
                        surface.pop();
                    }
                }
                #[cfg(not(feature = "svg"))]
                DrawItem::Svg { .. } => {}
                DrawItem::RasterImage { rect, data, format } => {
                    let img = match format {
                        ImageFormat::Png => Image::from_png(data.clone().into(), true),
                        ImageFormat::Jpeg => Image::from_jpeg(data.clone().into(), true),
                        ImageFormat::Webp => Image::from_webp(data.clone().into(), true),
                    };
                    if let Ok(image) = img
                        && let Some(size) = Size::from_wh(rect.w.max(1.0), rect.h.max(1.0))
                    {
                        surface.push_transform(&Transform::from_translate(rect.x, rect.y));
                        surface.draw_image(image, size);
                        surface.pop();
                    }
                }
            }

            if effective_tagged {
                surface.end_tagged();
                if !is_artifact && let Some(ident) = ident {
                    let cell = match &tagged.tag {
                        SemanticTag::StructuredTableCell(cell) => Some(cell),
                        _ => None,
                    };
                    if let Some(table) = &table_tags
                        && cell.is_none_or(|cell| cell.table != table.id)
                        && let Some(table) = table_tags.take()
                    {
                        doc_group.push(table.finish());
                    }
                    if let Some(cell) = cell {
                        table_tags
                            .get_or_insert_with(|| TaggedTable::new(cell.table))
                            .push(cell, ident);
                    } else {
                        let mut group = make_tag_group(&tagged.tag, &tagged.item, is_ua1);
                        group.push(ident);
                        doc_group.push(group);
                    }
                }
            }
        }

        if offset > 0.0 {
            surface.pop();
        }

        if has_marks {
            if effective_tagged {
                let _ = surface.start_tagged(ContentTag::Artifact(Artifact {
                    kind: ArtifactType::Other,
                    bbox: media_bbox,
                }));
            }
            draw_print_marks(
                &mut surface,
                page_frag,
                offset,
                bleed,
                trim_w,
                trim_h,
                media_w,
                media_h,
            );
            if effective_tagged {
                surface.end_tagged();
            }
        }

        surface.finish();

        for (rect, target, alt) in page_links {
            let annot = Annotation::new_link(LinkAnnotation::new(rect, target), Some(alt));
            if effective_tagged {
                let annot_id = page.add_tagged_annotation(annot);
                let mut link_group = TagGroup::new(Tag::Link);
                link_group.push(annot_id);
                doc_group.push(link_group);
            } else {
                page.add_annotation(annot);
            }
        }

        page.finish();
    }

    if effective_tagged {
        if let Some(table) = table_tags {
            doc_group.push(table.finish());
        }
        tag_tree.push(doc_group);
        doc.set_tag_tree(tag_tree);
    }

    if !tree.outlines.is_empty() {
        let mut outline = Outline::new();
        for entry in &tree.outlines {
            let off = page_offsets.get(entry.page_index).copied().unwrap_or(0.0);
            let dest = XyzDestination::new(entry.page_index, Point::from_xy(off, entry.y_pt + off));
            let node = OutlineNode::new(entry.title.clone(), dest).with_open(entry.level <= 2);
            outline.push_child(node);
        }
        doc.set_outline(outline);
    } else if is_ua1 && !tree.pages.is_empty() {
        let mut outline = Outline::new();
        let label = effective_title.unwrap_or_else(|| "Document".to_owned());
        let off = page_offsets.first().copied().unwrap_or(0.0);
        let dest = XyzDestination::new(0, Point::from_xy(off, off));
        outline.push_child(OutlineNode::new(label, dest).with_open(true));
        doc.set_outline(outline);
    }

    doc.finish()
        .map_err(|e| TypesetError::PdfEncode(format!("{e:?}")))
}
