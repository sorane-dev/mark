// SPDX-License-Identifier: MIT OR Apache-2.0

//! Horizontal replaced content layout (SVG, raster images, and block MathML).

use base64::Engine as _;

use crate::{
    box_tree::{LayoutBox, ReplacedKind},
    css::values::LengthPercentage,
    inline::{PaintColor, parse_css_paint_color},
    math::{
        MathEnv, is_block_math_dom, is_block_math_xml, layout_math, parse_mathml_dom,
        parse_mathml_xml,
    },
    style::{ComputedStyle, TextAlign},
};

use crate::layout::{
    Paginator,
    types::{
        DrawItem, ImageFormat, RectPt, SemanticTag, TaggedDrawItem, detect_raster_dimensions,
        emit_math_box, make_rect_item, measure_svg_intrinsic_size, resolve_horizontal_box_bounds,
    },
};

impl Paginator<'_> {
    pub(in crate::layout) fn layout_replaced(
        &mut self,
        b: &LayoutBox,
        kind: &ReplacedKind,
        indent_pt: f32,
    ) {
        let max_w = (self.effective_content_w() - indent_pt).max(32.0);
        let max_h = (self.current.content_h() * 0.6).max(32.0);

        match kind {
            ReplacedKind::Svg { xml } => {
                self.place_svg_bytes(xml.as_bytes(), "", &b.style, max_w, max_h, indent_pt);
            }
            ReplacedKind::Image { src, alt } => {
                if let Some(b64) = src.strip_prefix("data:image/svg+xml;base64,") {
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                    {
                        self.place_svg_bytes(&bytes, alt, &b.style, max_w, max_h, indent_pt);
                    }
                } else if let Some(b64) = src.strip_prefix("data:image/png;base64,") {
                    if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                    {
                        self.place_raster_bytes(
                            bytes,
                            ImageFormat::Png,
                            alt,
                            &b.style,
                            max_w,
                            max_h,
                            indent_pt,
                        );
                    }
                } else if let Some(b64) = src
                    .strip_prefix("data:image/jpeg;base64,")
                    .or_else(|| src.strip_prefix("data:image/jpg;base64,"))
                    && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(b64.trim())
                {
                    self.place_raster_bytes(
                        bytes,
                        ImageFormat::Jpeg,
                        alt,
                        &b.style,
                        max_w,
                        max_h,
                        indent_pt,
                    );
                }
            }
            ReplacedKind::MathMl { xml } => {
                self.layout_display_math(b, xml, indent_pt);
            }
        }
    }

    pub(super) fn layout_display_math(&mut self, b: &LayoutBox, xml: &str, indent_pt: f32) {
        let Some(math_node) = b
            .dom_node
            .and_then(|nid| parse_mathml_dom(&self.doc.dom, nid))
            .or_else(|| parse_mathml_xml(xml))
        else {
            return;
        };
        let is_inline_attr = xml.to_ascii_lowercase().contains("display=\"inline\"");
        let display_style = b
            .dom_node
            .map(|nid| is_block_math_dom(&self.doc.dom, nid))
            .unwrap_or_else(|| is_block_math_xml(xml))
            || !is_inline_attr;
        let fs = b.style.font_size_pt.clamp(8.5, 24.0);
        let paint = b
            .style
            .color
            .as_deref()
            .and_then(parse_css_paint_color)
            .unwrap_or(PaintColor::BLACK);
        let env = MathEnv {
            base_font_size_pt: fs,
            display_style,
            script_level: 0,
            cramped: false,
            color: paint,
            font_family: b.style.font_family.clone(),
            variant: None,
            background: None,
        };
        let mut math = layout_math(&math_node, &env, self.fonts);
        if math.width_pt <= 0.0 && math.primitives.is_empty() {
            return;
        }

        let avail_w = (self.effective_content_w() - indent_pt).max(48.0);
        let (box_x, box_w) =
            resolve_horizontal_box_bounds(&b.style, self.current.content_x() + indent_pt, avail_w);
        let pad_l = b
            .style
            .padding
            .inline_start
            .to_pt(fs, 12.0, Some(box_w))
            .unwrap_or(0.0)
            .max(0.0);
        let pad_r = b
            .style
            .padding
            .inline_end
            .to_pt(fs, 12.0, Some(box_w))
            .unwrap_or(0.0)
            .max(0.0);
        let pad_v = b
            .style
            .padding
            .block_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(6.0)
            .max(4.0);
        let pad_b = b
            .style
            .padding
            .block_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(pad_v)
            .max(4.0);
        let mt = b
            .style
            .margin
            .block_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);
        let mb = b
            .style
            .margin
            .block_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);

        let inner_w = (box_w - pad_l - pad_r).max(24.0);
        if math.width_pt > inner_w {
            math.scale(inner_w / math.width_pt);
        }

        let box_h = math.ascent_pt + math.descent_pt + pad_v + pad_b;
        if mt > 0.0 && self.current.has_content {
            self.current.cursor_y += mt;
        }
        if box_h > self.current.remaining_h() && self.current.has_content {
            self.advance_column_or_page();
        }
        self.update_anchor(b);

        let bg_fill = b
            .style
            .background_color
            .as_deref()
            .and_then(parse_css_paint_color)
            .filter(|c| c.alpha() > 0);
        let border_w = b
            .style
            .border_width
            .block_start
            .max(b.style.border_width.block_end)
            .max(b.style.border_width.inline_start)
            .max(b.style.border_width.inline_end);
        let stroke = if border_w > 0.0 {
            let bc = b
                .style
                .border_color
                .as_deref()
                .and_then(parse_css_paint_color)
                .unwrap_or_else(|| PaintColor::rgb(203, 213, 225));
            Some((bc, border_w))
        } else {
            None
        };
        let box_y = self.current.cursor_y;
        if bg_fill.is_some() || stroke.is_some() {
            self.current.items.push(TaggedDrawItem {
                tag: SemanticTag::Artifact,
                item: make_rect_item(
                    RectPt {
                        x: box_x,
                        y: box_y,
                        w: box_w,
                        h: box_h,
                    },
                    b.style.border_radius_pt,
                    bg_fill,
                    stroke,
                ),
            });
        }

        let draw_x = match b.style.text_align {
            TextAlign::Left | TextAlign::Start if b.style.inline_size != LengthPercentage::Auto => {
                box_x + pad_l
            }
            TextAlign::Left => box_x + pad_l,
            TextAlign::Right | TextAlign::End => box_x + pad_l + (inner_w - math.width_pt).max(0.0),
            _ => box_x + pad_l + ((inner_w - math.width_pt) * 0.5).max(0.0),
        };
        let baseline_y = box_y + pad_v + math.ascent_pt;
        emit_math_box(
            &mut self.current.items,
            &math,
            draw_x,
            baseline_y,
            &SemanticTag::Paragraph,
            None,
        );
        self.current.cursor_y += box_h + if mb > 0.0 { mb } else { 4.0 };
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    fn compute_replaced_layout(
        style: &ComputedStyle,
        iw: f32,
        ih: f32,
        avail_w: f32,
        avail_h: f32,
    ) -> (f32, f32, f32, f32, f32) {
        let fs = style.font_size_pt.clamp(6.0, 48.0);
        let safe_iw = iw.max(1.0);
        let safe_ih = ih.max(1.0);
        let aspect = safe_iw / safe_ih;

        let ml_auto = matches!(style.margin.inline_start, LengthPercentage::Auto);
        let mr_auto = matches!(style.margin.inline_end, LengthPercentage::Auto);
        let ml_pt = style
            .margin
            .inline_start
            .to_pt(fs, 12.0, Some(avail_w))
            .unwrap_or(0.0)
            .max(0.0);
        let mr_pt = style
            .margin
            .inline_end
            .to_pt(fs, 12.0, Some(avail_w))
            .unwrap_or(0.0)
            .max(0.0);
        let mt = style
            .margin
            .block_start
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);
        let mb = style
            .margin
            .block_end
            .to_pt(fs, 12.0, None)
            .unwrap_or(0.0)
            .max(0.0);

        let eff_max_w = style
            .max_inline_size
            .and_then(|lp| lp.to_pt(fs, 12.0, Some(avail_w)))
            .map_or(avail_w, |m| m.min(avail_w))
            .max(1.0);
        let eff_max_h = style
            .max_block_size
            .and_then(|lp| lp.to_pt(fs, 12.0, Some(avail_h)))
            .map_or(avail_h, |m| m.min(avail_h))
            .max(1.0);

        let exp_w = style.inline_size.to_pt(fs, 12.0, Some(avail_w));
        let exp_h = style.block_size.to_pt(fs, 12.0, Some(avail_h));

        let (mut w, mut h) = match (exp_w, exp_h) {
            (Some(ew), Some(eh)) => (ew.max(1.0), eh.max(1.0)),
            (Some(ew), None) => (ew.max(1.0), (ew / aspect).max(1.0)),
            (None, Some(eh)) => ((eh * aspect).max(1.0), eh.max(1.0)),
            (None, None) => {
                let scale = (eff_max_w / safe_iw).min(eff_max_h / safe_ih).min(1.0);
                ((safe_iw * scale).max(1.0), (safe_ih * scale).max(1.0))
            }
        };

        // Clamp into max bounds while keeping aspect ratio.
        let clamp_scale = (eff_max_w / w).min(eff_max_h / h).min(1.0);
        w = (w * clamp_scale).max(1.0);
        h = (h * clamp_scale).max(1.0);

        let x_offset = if ml_auto && mr_auto {
            ((avail_w - w) * 0.5).max(0.0)
        } else if ml_auto {
            (avail_w - w - mr_pt).max(0.0)
        } else if ml_pt > 0.0 || mr_pt > 0.0 {
            ml_pt
        } else {
            ((avail_w - w) * 0.5).max(0.0)
        };
        (x_offset, w, h, mt, mb)
    }

    pub(super) fn place_svg_bytes(
        &mut self,
        bytes: &[u8],
        alt: &str,
        style: &ComputedStyle,
        max_w: f32,
        max_h: f32,
        indent_pt: f32,
    ) {
        let (iw, ih) = measure_svg_intrinsic_size(bytes, &self.usvg_fontdb, (240.0, 120.0));
        let (x_off, w, h, mt, mb) = Self::compute_replaced_layout(style, iw, ih, max_w, max_h);

        if mt > 0.0 && self.current.has_content {
            self.current.cursor_y += mt;
        }
        if h > self.current.remaining_h() && self.current.has_content {
            self.advance_column_or_page();
        }
        let x = self.current.content_x() + indent_pt + x_off;
        let y = self.current.cursor_y;
        self.current.items.push(TaggedDrawItem {
            tag: SemanticTag::Figure {
                alt: alt.to_owned(),
            },
            item: DrawItem::Svg {
                rect: RectPt { x, y, w, h },
                svg_bytes: bytes.to_vec(),
            },
        });
        self.current.cursor_y += h + if mb > 0.0 { mb } else { 6.0 };
        self.current.has_content = true;
        self.current.mark_col_progress();
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn place_raster_bytes(
        &mut self,
        data: Vec<u8>,
        format: ImageFormat,
        alt: &str,
        style: &ComputedStyle,
        max_w: f32,
        max_h: f32,
        indent_pt: f32,
    ) {
        let (iw, ih) = if let Some((pw, ph)) = detect_raster_dimensions(&data, format) {
            ((pw as f32) * 0.75, (ph as f32) * 0.75)
        } else {
            let iw = max_w.min(320.0);
            (iw, (iw * 0.6).min(max_h))
        };
        let (x_off, w, h, mt, mb) = Self::compute_replaced_layout(style, iw, ih, max_w, max_h);
        if mt > 0.0 && self.current.has_content {
            self.current.cursor_y += mt;
        }
        if h > self.current.remaining_h() && self.current.has_content {
            self.advance_column_or_page();
        }
        let x = self.current.content_x() + indent_pt + x_off;
        let y = self.current.cursor_y;
        self.current.items.push(TaggedDrawItem {
            tag: SemanticTag::Figure {
                alt: alt.to_owned(),
            },
            item: DrawItem::RasterImage {
                rect: RectPt { x, y, w, h },
                data,
                format,
            },
        });
        self.current.cursor_y += h + if mb > 0.0 { mb } else { 6.0 };
        self.current.has_content = true;
        self.current.mark_col_progress();
    }
}
