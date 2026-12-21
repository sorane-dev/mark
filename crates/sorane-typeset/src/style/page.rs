// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@page` master selection, margin box resolution, `@footnote` geometry, and print marks.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::css::{
    MarginBoxType, PagePseudo, PageRule, RawDeclaration, Stylesheet,
    values::{
        ContentValue, PageSize, PageSizeSpec, parse_box_shorthand_4, parse_content_value,
        parse_length_percentage, parse_page_size,
    },
};

use super::{
    cascade::{extract_color_token, parse_border_width_pt},
    types::PhysicalEdges,
};

/// Resolved `@footnote` area geometry and separator rule for a page master.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedFootnoteArea {
    /// Space above the footnote area separator rule in points (`pt`).
    pub margin_top_pt: f32,
    /// Space between the separator rule and the first footnote line in points (`pt`).
    pub padding_top_pt: f32,
    /// Separator rule stroke width in points (`pt`).
    pub border_top_width_pt: f32,
    /// Optional separator rule color literal.
    pub border_top_color: Option<String>,
    /// Optional maximum block height of the footnote area in points (`pt`).
    pub max_height_pt: Option<f32>,
}

impl Default for ResolvedFootnoteArea {
    fn default() -> Self {
        Self {
            margin_top_pt: 8.0,
            padding_top_pt: 4.0,
            border_top_width_pt: 0.5,
            border_top_color: Some("#888888".to_owned()),
            max_height_pt: None,
        }
    }
}

/// Resolved margin box descriptor for a specific page master instance.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedMarginBox {
    /// Parsed `content` items for this margin box.
    pub content: ContentValue,
    /// Optional explicit font size in points (`pt`).
    pub font_size_pt: Option<f32>,
    /// Optional foreground color literal.
    pub color: Option<String>,
    /// Optional background fill behind the margin text.
    pub background_color: Option<String>,
    /// Optional explicit bold/normal weight.
    pub bold: Option<bool>,
}

/// Commercial print registration and trim marks configured by `@page { marks: ... }`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PageMarks {
    /// Draw corner trim/crop marks (`crop`).
    pub crop: bool,
    /// Draw 4-edge registration crosshairs (`cross`).
    pub cross: bool,
}

impl PageMarks {
    /// Return whether any print marks are enabled.
    pub fn any(self) -> bool {
        self.crop || self.cross
    }
}

/// Concrete resolved `@page` master for a given `(page_name, page_number, is_blank, rtl)`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedPageMaster {
    /// Physical page size in points (`pt`).
    pub size: PageSize,
    /// Physical page margins in points (`pt`).
    pub margin_pt: PhysicalEdges<f32>,
    /// Commercial print bleed allowance outside the trim box in points (`pt`).
    pub bleed_pt: f32,
    /// Commercial print crop/registration mark flags.
    pub marks: PageMarks,
    /// Optional `@page` background image (e.g. Base64 SVG watermark URI).
    pub background_image: Option<String>,
    /// Active margin boxes keyed deterministically by [`MarginBoxType`].
    pub margin_boxes: BTreeMap<MarginBoxType, ResolvedMarginBox>,
    /// Resolved `@footnote` area declarations, if any rule declared one.
    pub footnote_area: Option<Vec<RawDeclaration>>,
}

impl ResolvedPageMaster {
    /// Parse `@footnote` area geometry and separator rule declarations with sensible defaults.
    pub fn resolved_footnote_area(&self) -> ResolvedFootnoteArea {
        let mut area = ResolvedFootnoteArea::default();
        let Some(ref decls) = self.footnote_area else {
            return area;
        };
        for decl in decls {
            let val = decl.value.trim();
            match decl.name.as_str() {
                "margin" => {
                    if let Some([t, _, _, _]) = parse_box_shorthand_4(val)
                        && let Some(pt) = t.to_pt(10.0, 12.0, None)
                    {
                        area.margin_top_pt = pt.max(0.0);
                    }
                }
                "margin-top" | "margin-block-start" => {
                    if let Some(pt) =
                        parse_length_percentage(val).and_then(|l| l.to_pt(10.0, 12.0, None))
                    {
                        area.margin_top_pt = pt.max(0.0);
                    }
                }
                "padding" => {
                    if let Some([t, _, _, _]) = parse_box_shorthand_4(val)
                        && let Some(pt) = t.to_pt(10.0, 12.0, None)
                    {
                        area.padding_top_pt = pt.max(0.0);
                    }
                }
                "padding-top" | "padding-block-start" => {
                    if let Some(pt) =
                        parse_length_percentage(val).and_then(|l| l.to_pt(10.0, 12.0, None))
                    {
                        area.padding_top_pt = pt.max(0.0);
                    }
                }
                "border-top" | "border-block-start" | "border" => {
                    if let Some(pt) = parse_border_width_pt(val, 10.0, 12.0) {
                        area.border_top_width_pt = pt.max(0.0);
                    }
                    if let Some(col) = extract_color_token(val) {
                        area.border_top_color = Some(col);
                    }
                }
                "border-top-width" => {
                    if let Some(pt) = parse_border_width_pt(val, 10.0, 12.0) {
                        area.border_top_width_pt = pt.max(0.0);
                    }
                }
                "border-top-color" => {
                    area.border_top_color = Some(val.to_owned());
                }
                "max-height" | "max-block-size" => {
                    area.max_height_pt =
                        parse_length_percentage(val).and_then(|l| l.to_pt(10.0, 12.0, None));
                }
                _ => {}
            }
        }
        area
    }
}

/// Collection of parsed `@page` rules supporting CSS Paged Media master resolution.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PageMasterSet {
    /// All `@page` rules in source order.
    pub rules: Vec<PageRule>,
}

impl PageMasterSet {
    /// Construct a [`PageMasterSet`] from a parsed [`Stylesheet`].
    pub fn from_stylesheet(sheet: &Stylesheet) -> Self {
        Self {
            rules: sheet.page_rules.clone(),
        }
    }

    /// Resolve the effective page master for the requested page instance.
    ///
    /// Under RTL progression (e.g. `vertical-rl`), odd pages are `:left` and even pages are `:right`.
    /// Under LTR progression, odd pages are `:right` and even pages are `:left`.
    pub fn resolve(
        &self,
        page_name: Option<&str>,
        page_number_1based: usize,
        is_blank: bool,
        rtl_progression: bool,
    ) -> ResolvedPageMaster {
        let is_first = page_number_1based == 1;
        let side = if rtl_progression {
            if page_number_1based % 2 == 1 {
                PagePseudo::Left
            } else {
                PagePseudo::Right
            }
        } else if page_number_1based % 2 == 1 {
            PagePseudo::Right
        } else {
            PagePseudo::Left
        };

        let mut matching: Vec<(usize, u8, u8, u8, &PageRule)> = self
            .rules
            .iter()
            .filter(|rule| {
                let name_ok = match (&rule.page_name, page_name) {
                    (None, _) => true,
                    (Some(rn), Some(pn)) => rn.eq_ignore_ascii_case(pn),
                    (Some(_), None) => false,
                };
                if !name_ok {
                    return false;
                }
                rule.pseudos.iter().all(|p| match p {
                    PagePseudo::First => is_first,
                    PagePseudo::Blank => is_blank,
                    PagePseudo::Left => side == PagePseudo::Left,
                    PagePseudo::Right => side == PagePseudo::Right,
                })
            })
            .map(|rule| {
                let has_name = u8::from(rule.page_name.is_some());
                let has_first_or_blank = u8::from(
                    rule.pseudos
                        .iter()
                        .any(|p| matches!(p, PagePseudo::First | PagePseudo::Blank)),
                );
                let has_side = u8::from(
                    rule.pseudos
                        .iter()
                        .any(|p| matches!(p, PagePseudo::Left | PagePseudo::Right)),
                );
                (
                    rule.source_order,
                    has_name,
                    has_first_or_blank,
                    has_side,
                    rule,
                )
            })
            .collect();

        matching.sort_by_key(|(order, has_name, has_fb, has_side, _)| {
            (*has_name, *has_fb, *has_side, *order)
        });

        let mut size = PageSize::A4;
        let default_v = 18.0 * 72.0 / 25.4;
        let default_h = 16.0 * 72.0 / 25.4;
        let mut margin_pt = PhysicalEdges {
            top: default_v,
            right: default_h,
            bottom: default_v,
            left: default_h,
        };
        let mut background_image = None;
        let mut bleed_pt = 0.0_f32;
        let mut bleed_auto = false;
        let mut marks = PageMarks::default();
        let mut margin_boxes: BTreeMap<MarginBoxType, ResolvedMarginBox> = BTreeMap::new();
        let mut footnote_area: Option<Vec<RawDeclaration>> = None;

        for (_, _, _, _, rule) in matching {
            for decl in &rule.declarations {
                match decl.name.as_str() {
                    "size" => {
                        if let Some(spec) = parse_page_size(&decl.value) {
                            match spec {
                                PageSizeSpec::Auto => {}
                                PageSizeSpec::OrientationOnly(o) => {
                                    size = size.with_orientation(o);
                                }
                                PageSizeSpec::Explicit {
                                    width_pt,
                                    height_pt,
                                } => {
                                    size = PageSize {
                                        width_pt,
                                        height_pt,
                                    };
                                }
                            }
                        }
                    }
                    "margin" => {
                        if let Some([t, r, b, l]) = parse_box_shorthand_4(&decl.value) {
                            margin_pt = PhysicalEdges {
                                top: t.to_pt(12.0, 12.0, None).unwrap_or(margin_pt.top),
                                right: r.to_pt(12.0, 12.0, None).unwrap_or(margin_pt.right),
                                bottom: b.to_pt(12.0, 12.0, None).unwrap_or(margin_pt.bottom),
                                left: l.to_pt(12.0, 12.0, None).unwrap_or(margin_pt.left),
                            };
                        }
                    }
                    "margin-top" => {
                        if let Some(pt) = parse_length_percentage(&decl.value)
                            .and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            margin_pt.top = pt;
                        }
                    }
                    "margin-right" => {
                        if let Some(pt) = parse_length_percentage(&decl.value)
                            .and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            margin_pt.right = pt;
                        }
                    }
                    "margin-bottom" => {
                        if let Some(pt) = parse_length_percentage(&decl.value)
                            .and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            margin_pt.bottom = pt;
                        }
                    }
                    "margin-left" => {
                        if let Some(pt) = parse_length_percentage(&decl.value)
                            .and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            margin_pt.left = pt;
                        }
                    }
                    "bleed" => {
                        let v = decl.value.trim();
                        if v.eq_ignore_ascii_case("auto") {
                            bleed_auto = true;
                        } else if let Some(pt) =
                            parse_length_percentage(v).and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            bleed_auto = false;
                            bleed_pt = pt.max(0.0);
                        }
                    }
                    "marks" => {
                        let mut next = PageMarks::default();
                        for tok in decl.value.split_ascii_whitespace() {
                            match tok.to_ascii_lowercase().as_str() {
                                "none" => {
                                    next = PageMarks::default();
                                    break;
                                }
                                "crop" => next.crop = true,
                                "cross" => next.cross = true,
                                _ => {}
                            }
                        }
                        marks = next;
                    }
                    "background-image" => {
                        let v = decl.value.trim();
                        if v.eq_ignore_ascii_case("none") {
                            background_image = None;
                        } else {
                            background_image = Some(v.to_owned());
                        }
                    }
                    _ => {}
                }
            }

            for mb in &rule.margin_boxes {
                let entry = margin_boxes
                    .entry(mb.box_type)
                    .or_insert_with(|| ResolvedMarginBox {
                        content: ContentValue::None,
                        font_size_pt: None,
                        color: None,
                        background_color: None,
                        bold: None,
                    });
                for decl in &mb.declarations {
                    match decl.name.as_str() {
                        "content" => entry.content = parse_content_value(&decl.value),
                        "font-size" => {
                            entry.font_size_pt = parse_length_percentage(&decl.value)
                                .and_then(|l| l.to_pt(12.0, 12.0, None));
                        }
                        "color" => entry.color = Some(decl.value.clone()),
                        "background-color" => entry.background_color = Some(decl.value.clone()),
                        "font-weight" => match decl.value.trim() {
                            "bold" => entry.bold = Some(true),
                            "normal" => entry.bold = Some(false),
                            value => {
                                if let Ok(weight) = value.parse::<u16>() {
                                    entry.bold = Some(weight >= 600);
                                }
                            }
                        },
                        _ => {}
                    }
                }
            }

            if let Some(ref fn_decls) = rule.footnote_area {
                footnote_area
                    .get_or_insert_with(Vec::new)
                    .extend(fn_decls.iter().cloned());
            }
        }

        if bleed_auto {
            bleed_pt = if marks.any() { 6.0 } else { 0.0 };
        }

        ResolvedPageMaster {
            size,
            margin_pt,
            bleed_pt,
            marks,
            background_image,
            margin_boxes,
            footnote_area,
        }
    }
}
