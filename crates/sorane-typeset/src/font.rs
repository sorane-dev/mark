// SPDX-License-Identifier: MIT OR Apache-2.0

//! Explicit, deterministic font bundle and `rustybuzz` text shaping (zero system font scanning).

use std::sync::Arc;

use serde::Serialize;
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
};

use crate::TypesetError;

/// Opaque index into [`FontBundle::faces`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct FontId(pub usize);

/// Typographic role for font selection within a [`FontBundle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum FontRole {
    /// Default body sans/serif face.
    Regular,
    /// Bold weight face.
    Bold,
    /// Italic/oblique face.
    Italic,
    /// Bold italic/oblique face.
    BoldItalic,
    /// Monospace face for code blocks and inline code.
    Mono,
    /// CJK fallback face for Japanese/East Asian glyphs.
    CjkFallback,
}

/// Scaled vertical font metrics in typographic points (`pt`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct FontMetrics {
    /// Ascent above baseline (`pt`, positive).
    pub ascent_pt: f32,
    /// Descent below baseline (`pt`, positive).
    pub descent_pt: f32,
    /// Recommended single-line height (`pt`).
    pub line_height_pt: f32,
}

/// A single shaped glyph with both point-scaled and cluster metadata.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShapedGlyph {
    /// OpenType glyph identifier.
    pub glyph_id: u32,
    /// UTF-8 byte offset cluster index inside the shaped text string.
    pub cluster: u32,
    /// Horizontal advance in points (`pt`).
    pub x_advance_pt: f32,
    /// Vertical advance in points (`pt`).
    pub y_advance_pt: f32,
    /// Horizontal placement offset in points (`pt`).
    pub x_offset_pt: f32,
    /// Vertical placement offset in points (`pt`).
    pub y_offset_pt: f32,
}

/// Output of shaping a font-homogeneous UTF-8 text run.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShapedGlyphRun {
    /// Font face used to shape this run.
    pub font_id: FontId,
    /// Shaped glyph sequence in visual order.
    pub glyphs: Vec<ShapedGlyph>,
    /// Total horizontal advance width in points (`pt`).
    pub advance_pt: f32,
}

/// One explicitly registered font face stored in memory.
#[derive(Clone)]
pub struct FontFaceEntry {
    /// Assigned font role.
    pub role: FontRole,
    /// Raw TTF/OTF/TTC font bytes.
    pub data: Arc<Vec<u8>>,
    /// Collection face index (`0` for standalone fonts).
    pub face_index: u32,
    /// OpenType units per em (`head.unitsPerEm`).
    pub units_per_em: f32,
    /// Normalized ascent (`ascent / units_per_em`, positive).
    pub ascent_em: f32,
    /// Normalized descent (`descent / units_per_em`, positive).
    pub descent_em: f32,
}

/// Deterministic font registry that never inspects host system fonts.
#[derive(Clone, Default)]
pub struct FontBundle {
    faces: Vec<FontFaceEntry>,
}

fn styled_role_priority(bold: bool, italic: bool, mono: bool) -> &'static [FontRole] {
    if mono {
        &[FontRole::Mono, FontRole::Regular, FontRole::CjkFallback]
    } else if bold && italic {
        &[
            FontRole::BoldItalic,
            FontRole::Bold,
            FontRole::Italic,
            FontRole::Regular,
            FontRole::CjkFallback,
        ]
    } else if bold {
        &[FontRole::Bold, FontRole::Regular, FontRole::CjkFallback]
    } else if italic {
        &[FontRole::Italic, FontRole::Regular, FontRole::CjkFallback]
    } else {
        &[FontRole::Regular, FontRole::CjkFallback]
    }
}

impl FontBundle {
    /// Create an empty font bundle.
    pub fn new() -> Self {
        Self { faces: Vec::new() }
    }

    /// Return the number of registered font faces.
    pub fn len(&self) -> usize {
        self.faces.len()
    }

    /// Validate and register a TTF/OTF/TTC font face from raw bytes.
    pub fn add_font(
        &mut self,
        role: FontRole,
        bytes: Vec<u8>,
        face_index: u32,
    ) -> Result<FontId, TypesetError> {
        let font_ref = FontRef::from_index(&bytes, face_index)
            .map_err(|e| TypesetError::FontLoad(format!("invalid font face {face_index}: {e}")))?;
        let metrics = font_ref.metrics(Size::unscaled(), LocationRef::default());
        let upem = f32::from(metrics.units_per_em).max(1.0);
        let ascent_em = (metrics.ascent / upem).max(0.5);
        let descent_em = (-metrics.descent / upem).max(0.15);

        let id = FontId(self.faces.len());
        self.faces.push(FontFaceEntry {
            role,
            data: Arc::new(bytes),
            face_index,
            units_per_em: upem,
            ascent_em,
            descent_em,
        });
        Ok(id)
    }

    /// Return whether no font faces have been registered.
    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// Return all registered font faces in registration order.
    pub fn faces(&self) -> &[FontFaceEntry] {
        &self.faces
    }

    fn face_covers_char(&self, idx: usize, ch: char) -> bool {
        let entry = &self.faces[idx];
        FontRef::from_index(&entry.data, entry.face_index)
            .ok()
            .and_then(|fr| fr.charmap().map(ch))
            .is_some()
    }

    /// Return whether the font face at `idx` has a Format 14 variation-selector mapping for `(base, selector)`.
    pub fn face_covers_ivs(&self, idx: usize, base: char, selector: char) -> bool {
        let entry = &self.faces[idx];
        FontRef::from_index(&entry.data, entry.face_index)
            .ok()
            .and_then(|fr| fr.charmap().map_variant(base, selector))
            .is_some()
    }

    /// Select the best bundled font face for a `(base, optional variation_selector)` cluster.
    pub fn select_font_for_cluster(
        &self,
        base: char,
        selector: Option<char>,
        bold: bool,
        mono: bool,
    ) -> Option<FontId> {
        self.select_font_for_cluster_styled(base, selector, bold, false, mono)
    }

    /// Select the best bundled font face for a `(base, optional variation_selector)` cluster,
    /// honoring `bold`, `italic`, and `mono` preferences.
    pub fn select_font_for_cluster_styled(
        &self,
        base: char,
        selector: Option<char>,
        bold: bool,
        italic: bool,
        mono: bool,
    ) -> Option<FontId> {
        if self.faces.is_empty() {
            return None;
        }
        if let Some(vs) = selector {
            let role_order = styled_role_priority(bold, italic, mono);
            for role in role_order {
                if let Some((idx, _)) = self
                    .faces
                    .iter()
                    .enumerate()
                    .find(|(i, f)| f.role == *role && self.face_covers_ivs(*i, base, vs))
                {
                    return Some(FontId(idx));
                }
            }
            if let Some((idx, _)) = self
                .faces
                .iter()
                .enumerate()
                .find(|(i, _)| self.face_covers_ivs(*i, base, vs))
            {
                return Some(FontId(idx));
            }
        }
        self.select_font_for_char_styled(base, bold, italic, mono)
    }

    /// Return whether the font face at `id` has a glyph mapping for `ch`.
    pub fn covers_char(&self, id: FontId, ch: char) -> bool {
        self.faces
            .get(id.0)
            .is_some_and(|_| self.face_covers_char(id.0, ch))
    }

    /// Select the best bundled font face for `ch` given bold/monospace preferences.
    pub fn select_font_for_char(&self, ch: char, bold: bool, mono: bool) -> Option<FontId> {
        self.select_font_for_char_styled(ch, bold, false, mono)
    }

    /// Select the best bundled font face for `ch` honoring `bold`, `italic`, and `mono` preferences.
    pub fn select_font_for_char_styled(
        &self,
        ch: char,
        bold: bool,
        italic: bool,
        mono: bool,
    ) -> Option<FontId> {
        if self.faces.is_empty() {
            return None;
        }
        let priorities = styled_role_priority(bold, italic, mono);
        for role in priorities {
            if let Some((idx, _)) = self
                .faces
                .iter()
                .enumerate()
                .find(|(i, f)| f.role == *role && self.face_covers_char(*i, ch))
            {
                return Some(FontId(idx));
            }
        }

        // Any other bundled face covering `ch`.
        if let Some((idx, _)) = self
            .faces
            .iter()
            .enumerate()
            .find(|(i, _)| self.face_covers_char(*i, ch))
        {
            return Some(FontId(idx));
        }

        // Fallback to preferred role or first registered face so `.notdef` renders deterministically.
        let preferred_role = priorities[0];
        self.faces
            .iter()
            .position(|f| f.role == preferred_role)
            .or(Some(0))
            .map(FontId)
    }

    /// Compute scaled vertical metrics for `id` at `font_size_pt`.
    pub fn metrics(&self, id: FontId, font_size_pt: f32) -> FontMetrics {
        let entry = &self.faces[id.0];
        let ascent_pt = entry.ascent_em * font_size_pt;
        let descent_pt = entry.descent_em * font_size_pt;
        let line_height_pt = (ascent_pt + descent_pt).max(font_size_pt * 1.25);
        FontMetrics {
            ascent_pt,
            descent_pt,
            line_height_pt,
        }
    }

    /// Shape a font-homogeneous UTF-8 string using `rustybuzz`.
    pub fn shape_run(&self, id: FontId, text: &str, font_size_pt: f32) -> ShapedGlyphRun {
        let entry = &self.faces[id.0];
        let Some(face) = rustybuzz::Face::from_slice(&entry.data, entry.face_index) else {
            return ShapedGlyphRun {
                font_id: id,
                glyphs: Vec::new(),
                advance_pt: 0.0,
            };
        };

        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let output = rustybuzz::shape(&face, &[], buffer);

        let scale = font_size_pt / entry.units_per_em;
        let mut advance_pt = 0.0_f32;
        let mut glyphs = Vec::with_capacity(output.len());
        for (info, pos) in output
            .glyph_infos()
            .iter()
            .zip(output.glyph_positions().iter())
        {
            let x_adv = pos.x_advance as f32 * scale;
            let y_adv = pos.y_advance as f32 * scale;
            let x_off = pos.x_offset as f32 * scale;
            let y_off = pos.y_offset as f32 * scale;
            advance_pt += x_adv;
            glyphs.push(ShapedGlyph {
                glyph_id: info.glyph_id,
                cluster: info.cluster,
                x_advance_pt: x_adv,
                y_advance_pt: y_adv,
                x_offset_pt: x_off,
                y_offset_pt: y_off,
            });
        }

        ShapedGlyphRun {
            font_id: id,
            glyphs,
            advance_pt,
        }
    }

    /// Shape a font-homogeneous UTF-8 string vertically (`Direction::TopToBottom` + OpenType `vert` GSUB).
    ///
    /// Returned glyph offsets/advances follow `rustybuzz` / `krilla` convention (negative `y_advance_pt`
    /// moves downward along the column), while [`ShapedGlyphRun::advance_pt`] reports the positive
    /// downward vertical span in points (`pt`).
    pub fn shape_run_vertical(&self, id: FontId, text: &str, font_size_pt: f32) -> ShapedGlyphRun {
        let entry = &self.faces[id.0];
        let Some(face) = rustybuzz::Face::from_slice(&entry.data, entry.face_index) else {
            return ShapedGlyphRun {
                font_id: id,
                glyphs: Vec::new(),
                advance_pt: 0.0,
            };
        };

        let mut buffer = rustybuzz::UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        buffer.set_direction(rustybuzz::Direction::TopToBottom);
        let vert = rustybuzz::Feature::new(rustybuzz::ttf_parser::Tag::from_bytes(b"vert"), 1, ..);
        let output = rustybuzz::shape(&face, &[vert], buffer);

        let scale = font_size_pt / entry.units_per_em;
        let mut advance_pt = 0.0_f32;
        let mut glyphs = Vec::with_capacity(output.len());
        for (info, pos) in output
            .glyph_infos()
            .iter()
            .zip(output.glyph_positions().iter())
        {
            let (x_adv, y_adv, x_off, y_off) = if pos.y_advance == 0 {
                (
                    0.0,
                    -font_size_pt,
                    -font_size_pt * 0.5,
                    -entry.ascent_em * font_size_pt,
                )
            } else {
                (
                    pos.x_advance as f32 * scale,
                    pos.y_advance as f32 * scale,
                    pos.x_offset as f32 * scale,
                    pos.y_offset as f32 * scale,
                )
            };
            advance_pt += (-y_adv).max(0.0);
            glyphs.push(ShapedGlyph {
                glyph_id: info.glyph_id,
                cluster: info.cluster,
                x_advance_pt: x_adv,
                y_advance_pt: y_adv,
                x_offset_pt: x_off,
                y_offset_pt: y_off,
            });
        }

        ShapedGlyphRun {
            font_id: id,
            glyphs,
            advance_pt,
        }
    }

    /// Build a deterministic `usvg::fontdb::Database` containing ONLY fonts from this bundle.
    ///
    /// Never calls `load_system_fonts()`, guaranteeing cross-machine SVG/PDF determinism.
    #[cfg(feature = "svg")]
    pub fn build_usvg_fontdb(&self) -> Arc<usvg::fontdb::Database> {
        let mut db = usvg::fontdb::Database::new();
        for entry in &self.faces {
            db.load_font_data(entry.data.as_ref().clone());
        }
        Arc::new(db)
    }
}
