// SPDX-License-Identifier: MIT OR Apache-2.0

//! Explicit, deterministic font bundle and `rustybuzz` text shaping (zero system font scanning).

use std::sync::Arc;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde::Serialize;
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
    string::StringId,
};

use crate::{TypesetError, css::Stylesheet};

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
    /// Explicit normalized CSS `font-family` name when registered via `add_named_font` or `@font-face`.
    pub family: Option<String>,
    /// Additional normalized family aliases registered via `add_family_alias`.
    pub aliases: Vec<String>,
    /// Normalized family names extracted deterministically from OpenType `name` records.
    pub open_type_families: Vec<String>,
    /// Numeric font weight (`100..=900`).
    pub weight: u16,
    /// Whether this face represents an italic or oblique style.
    pub italic: bool,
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

/// Normalize a CSS `font-family` name by trimming, stripping matching quotes,
/// collapsing internal ASCII whitespace, and lowercasing ASCII characters.
pub fn normalize_font_family_name(raw: &str) -> String {
    let mut s = raw.trim();
    if s.len() >= 2
        && ((s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')))
    {
        s = &s[1..s.len() - 1];
    }
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.trim().chars() {
        if ch.is_ascii_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch.to_ascii_lowercase());
            prev_ws = false;
        }
    }
    out
}

/// Parse a CSS comma-separated `font-family` declaration into normalized names.
pub fn parse_font_family_list(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = String::new();
    let mut quote: Option<char> = None;
    for ch in raw.chars() {
        match quote {
            Some(q) if ch == q => {
                quote = None;
                buf.push(ch);
            }
            Some(_) => buf.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                buf.push(ch);
            }
            None if ch == ',' => {
                let norm = normalize_font_family_name(&buf);
                if !norm.is_empty() {
                    out.push(norm);
                }
                buf.clear();
            }
            None => buf.push(ch),
        }
    }
    let norm = normalize_font_family_name(&buf);
    if !norm.is_empty() {
        out.push(norm);
    }
    out
}

fn is_generic_family_keyword(name: &str) -> bool {
    matches!(
        name,
        "sans-serif"
            | "serif"
            | "monospace"
            | "system-ui"
            | "ui-sans-serif"
            | "ui-serif"
            | "ui-monospace"
            | "cursive"
            | "fantasy"
    )
}

fn extract_opentype_families(font_ref: &FontRef<'_>) -> Vec<String> {
    let mut out = Vec::new();
    for id in [StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME] {
        for s in font_ref.localized_strings(id) {
            let norm = normalize_font_family_name(&s.to_string());
            if !norm.is_empty() && !out.contains(&norm) {
                out.push(norm);
            }
        }
    }
    out
}

fn role_default_style(role: FontRole) -> (u16, bool) {
    match role {
        FontRole::Bold => (700, false),
        FontRole::Italic => (400, true),
        FontRole::BoldItalic => (700, true),
        FontRole::Regular | FontRole::Mono | FontRole::CjkFallback => (400, false),
    }
}

fn parse_css_font_weight(raw: &str) -> u16 {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "bold" | "bolder" => 700,
        "normal" | "lighter" | "" => 400,
        other => other.parse::<u16>().unwrap_or(400).clamp(100, 900),
    }
}

fn parse_css_font_style_italic(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    lower.starts_with("italic") || lower.starts_with("oblique")
}

/// Extract the first `url(data:...;base64,...)` payload and any `local(...)` names from a CSS `src` descriptor.
fn parse_font_face_src(src: &str) -> (Option<Vec<u8>>, Vec<String>) {
    let mut bytes_out = None;
    let mut locals = Vec::new();
    let lower = src.to_ascii_lowercase();
    let mut pos = 0usize;

    while pos < lower.len() {
        let rem = &lower[pos..];
        let next_url = rem.find("url(");
        let next_local = rem.find("local(");
        match (next_url, next_local) {
            (Some(u), l) if l.is_none_or(|lv| u < lv) => {
                let start = pos + u + 4;
                if let Some(end_rel) = src[start..].find(')') {
                    let inner = src[start..start + end_rel].trim();
                    let inner = inner
                        .strip_prefix('"')
                        .and_then(|s| s.strip_suffix('"'))
                        .or_else(|| inner.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
                        .unwrap_or(inner)
                        .trim();
                    let inner_lower = inner.to_ascii_lowercase();
                    if bytes_out.is_none()
                        && inner_lower.starts_with("data:")
                        && let Some(b64_idx) = inner_lower.find(";base64,")
                    {
                        let b64_raw = &inner[b64_idx + ";base64,".len()..];
                        let cleaned: String = b64_raw
                            .chars()
                            .filter(|c| !c.is_ascii_whitespace())
                            .collect();
                        if let Ok(decoded) = BASE64_STANDARD.decode(cleaned) {
                            bytes_out = Some(decoded);
                        }
                    }
                    pos = start + end_rel + 1;
                } else {
                    break;
                }
            }
            (_, Some(l)) => {
                let start = pos + l + 6;
                if let Some(end_rel) = src[start..].find(')') {
                    let norm = normalize_font_family_name(&src[start..start + end_rel]);
                    if !norm.is_empty() {
                        locals.push(norm);
                    }
                    pos = start + end_rel + 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }

    (bytes_out, locals)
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

    /// Validate and register a TTF/OTF/TTC font face from raw bytes under a semantic [`FontRole`].
    pub fn add_font(
        &mut self,
        role: FontRole,
        bytes: Vec<u8>,
        face_index: u32,
    ) -> Result<FontId, TypesetError> {
        let (weight, italic) = role_default_style(role);
        self.push_font_entry(role, None, weight, italic, bytes, face_index)
    }

    /// Validate and register a TTF/OTF/TTC font face under an explicit CSS `font-family` name,
    /// weight (`100..=900`), and italic flag.
    pub fn add_named_font(
        &mut self,
        family: impl Into<String>,
        weight: u16,
        italic: bool,
        bytes: Vec<u8>,
        face_index: u32,
    ) -> Result<FontId, TypesetError> {
        let norm = normalize_font_family_name(&family.into());
        if norm.is_empty() {
            return Err(TypesetError::FontLoad(
                "font family name must not be empty".to_owned(),
            ));
        }
        let eff_weight = weight.clamp(100, 900);
        let role = if norm.contains("mono") || norm.contains("code") {
            FontRole::Mono
        } else if eff_weight >= 600 && italic {
            FontRole::BoldItalic
        } else if eff_weight >= 600 {
            FontRole::Bold
        } else if italic {
            FontRole::Italic
        } else {
            FontRole::Regular
        };
        self.push_font_entry(role, Some(norm), eff_weight, italic, bytes, face_index)
    }

    /// Attach an additional normalized CSS `font-family` alias to an already-registered face.
    pub fn add_family_alias(&mut self, id: FontId, family: impl Into<String>) {
        let norm = normalize_font_family_name(&family.into());
        if norm.is_empty() {
            return;
        }
        if let Some(entry) = self.faces.get_mut(id.0)
            && !entry.aliases.contains(&norm)
        {
            entry.aliases.push(norm);
        }
    }

    /// Return a cloned [`FontBundle`] augmented with inline `@font-face` `data:` URI fonts and
    /// `local(...)` aliases declared in `stylesheet` (never touches host system fonts or network).
    pub fn with_stylesheet_font_faces(&self, stylesheet: &Stylesheet) -> Self {
        let mut out = self.clone();
        if stylesheet.font_faces.is_empty() {
            return out;
        }
        for rule in &stylesheet.font_faces {
            let mut family_raw: Option<&str> = None;
            let mut weight = 400_u16;
            let mut italic = false;
            let mut src_raw: Option<&str> = None;

            for decl in &rule.declarations {
                match decl.name.to_ascii_lowercase().as_str() {
                    "font-family" => family_raw = Some(&decl.value),
                    "font-weight" => weight = parse_css_font_weight(&decl.value),
                    "font-style" => italic = parse_css_font_style_italic(&decl.value),
                    "src" => src_raw = Some(&decl.value),
                    _ => {}
                }
            }

            let Some(norm_family) = family_raw
                .map(normalize_font_family_name)
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let Some(src) = src_raw else {
                continue;
            };

            let (data_bytes, locals) = parse_font_face_src(src);
            if let Some(bytes) = data_bytes
                && out
                    .add_named_font(norm_family.clone(), weight, italic, bytes, 0)
                    .is_ok()
            {
                continue;
            }

            // Try matching `local(...)` strictly against faces already registered in this bundle.
            for local_name in locals {
                let mut exact_matches: Vec<FontFaceEntry> = Vec::new();
                let mut family_matches: Vec<FontFaceEntry> = Vec::new();
                for f in &out.faces {
                    let matches = f.family.as_deref() == Some(local_name.as_str())
                        || f.aliases.iter().any(|a| a == &local_name)
                        || f.open_type_families.iter().any(|n| n == &local_name);
                    if !matches {
                        continue;
                    }
                    if (f.weight >= 600) == (weight >= 600) && f.italic == italic {
                        exact_matches.push(f.clone());
                    }
                    family_matches.push(f.clone());
                }
                let chosen = if !exact_matches.is_empty() {
                    exact_matches
                } else {
                    family_matches
                };
                if let Some(mut entry) = chosen.into_iter().next() {
                    entry.family = Some(norm_family.clone());
                    entry.aliases.clear();
                    entry.weight = weight;
                    entry.italic = italic;
                    out.faces.push(entry);
                    break;
                }
            }
        }
        out
    }

    fn push_font_entry(
        &mut self,
        role: FontRole,
        family: Option<String>,
        weight: u16,
        italic: bool,
        bytes: Vec<u8>,
        face_index: u32,
    ) -> Result<FontId, TypesetError> {
        let font_ref = FontRef::from_index(&bytes, face_index)
            .map_err(|e| TypesetError::FontLoad(format!("invalid font face {face_index}: {e}")))?;
        let metrics = font_ref.metrics(Size::unscaled(), LocationRef::default());
        let upem = f32::from(metrics.units_per_em).max(1.0);
        let ascent_em = (metrics.ascent / upem).max(0.5);
        let descent_em = (-metrics.descent / upem).max(0.15);
        let open_type_families = extract_opentype_families(&font_ref);

        let id = FontId(self.faces.len());
        self.faces.push(FontFaceEntry {
            role,
            family,
            aliases: Vec::new(),
            open_type_families,
            weight,
            italic,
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

    /// Return whether any registered font face has a glyph mapping for `ch`.
    pub fn has_any_face_covering(&self, ch: char) -> bool {
        (0..self.faces.len()).any(|i| self.face_covers_char(i, ch))
    }

    /// Compute tight `(ink_ascent_pt, ink_descent_pt)` above and below the baseline across `glyphs`.
    ///
    /// Returns `None` when the font face cannot be read or no non-empty glyph bounds are available.
    pub fn glyph_ink_bounds(
        &self,
        id: FontId,
        glyphs: &[ShapedGlyph],
        font_size_pt: f32,
    ) -> Option<(f32, f32)> {
        let (max_y, min_y) = self.glyph_ink_y_range(id, glyphs, font_size_pt)?;
        Some((max_y.max(0.0), (-min_y).max(0.0)))
    }

    /// Compute the vertical ink midpoint relative to the baseline (positive = above baseline).
    ///
    /// Used to center scaled large operators (`∑`, `∫`, `∏`, etc.) accurately on the math axis.
    pub fn glyph_vertical_center(
        &self,
        id: FontId,
        glyphs: &[ShapedGlyph],
        font_size_pt: f32,
    ) -> Option<f32> {
        let (max_y, min_y) = self.glyph_ink_y_range(id, glyphs, font_size_pt)?;
        Some((max_y + min_y) * 0.5)
    }

    fn glyph_ink_y_range(
        &self,
        id: FontId,
        glyphs: &[ShapedGlyph],
        font_size_pt: f32,
    ) -> Option<(f32, f32)> {
        if glyphs.is_empty() || font_size_pt <= 0.0 {
            return None;
        }
        let entry = self.faces.get(id.0)?;
        let font_ref = FontRef::from_index(&entry.data, entry.face_index).ok()?;
        let gm = font_ref.glyph_metrics(Size::new(font_size_pt), LocationRef::default());
        let mut max_y = f32::NEG_INFINITY;
        let mut min_y = f32::INFINITY;
        let mut found = false;
        for g in glyphs {
            if let Some(bb) = gm.bounds(skrifa::GlyphId::new(g.glyph_id))
                && (bb.x_max > bb.x_min || bb.y_max > bb.y_min)
            {
                let y_off = g.y_offset_pt;
                max_y = max_y.max(bb.y_max + y_off);
                min_y = min_y.min(bb.y_min + y_off);
                found = true;
            }
        }
        found.then_some((max_y, min_y))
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

    fn find_family_match(
        &self,
        families: &[String],
        base: char,
        ivs_selector: Option<char>,
        bold: bool,
        italic: bool,
    ) -> Option<FontId> {
        let covers = |idx: usize| -> bool {
            match ivs_selector {
                Some(vs) => self.face_covers_ivs(idx, base, vs),
                None => self.face_covers_char(idx, base),
            }
        };
        let target_weight: i32 = if bold { 700 } else { 400 };

        for fam in families {
            let is_generic = is_generic_family_keyword(fam);
            let matches_explicit = |f: &FontFaceEntry| -> bool {
                f.family.as_deref() == Some(fam.as_str()) || f.aliases.iter().any(|a| a == fam)
            };
            if is_generic && !self.faces.iter().any(matches_explicit) {
                continue;
            }
            let matches_any = |f: &FontFaceEntry| -> bool {
                matches_explicit(f)
                    || (!is_generic && f.open_type_families.iter().any(|n| n == fam))
            };

            // Pass A: exact style match across explicit names, aliases, and OpenType names.
            if let Some((idx, _)) = self.faces.iter().enumerate().find(|(i, f)| {
                matches_any(f) && (f.weight >= 600) == bold && f.italic == italic && covers(*i)
            }) {
                return Some(FontId(idx));
            }

            // Pass B: style-relaxed match restricted to explicitly registered families/aliases
            // so role-only fonts do not hijack italic/bold fallbacks.
            let mut best: Option<(usize, bool, i32)> = None;
            for (i, f) in self.faces.iter().enumerate() {
                if !matches_explicit(f) || !covers(i) {
                    continue;
                }
                let italic_match = f.italic == italic;
                let weight_dist = (i32::from(f.weight) - target_weight).abs();
                let replace = match best {
                    None => true,
                    Some((_, bi, bd)) => {
                        (italic_match && !bi) || (italic_match == bi && weight_dist < bd)
                    }
                };
                if replace {
                    best = Some((i, italic_match, weight_dist));
                }
            }
            if let Some((idx, _, _)) = best {
                return Some(FontId(idx));
            }
        }
        None
    }

    /// Select the best bundled font face for a `(base, optional variation_selector)` cluster,
    /// consulting a CSS `font-family` priority list before falling back to semantic roles.
    pub fn select_font_for_cluster_family(
        &self,
        base: char,
        selector: Option<char>,
        font_family: Option<&str>,
        bold: bool,
        italic: bool,
        mono: bool,
    ) -> Option<FontId> {
        if self.faces.is_empty() {
            return None;
        }
        let families = font_family.map(parse_font_family_list).unwrap_or_default();
        if families.is_empty() {
            return self.select_font_for_cluster_styled(base, selector, bold, italic, mono);
        }
        let eff_mono = mono || families.iter().any(|f| f == "monospace");

        if let Some(vs) = selector {
            if let Some(id) = self.find_family_match(&families, base, Some(vs), bold, italic) {
                return Some(id);
            }
            let role_order = styled_role_priority(bold, italic, eff_mono);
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

        if let Some(id) = self.find_family_match(&families, base, None, bold, italic) {
            return Some(id);
        }
        self.select_font_for_char_styled(base, bold, italic, eff_mono)
    }

    /// Select the best bundled font face for `ch`, consulting a CSS `font-family` priority list
    /// before falling back to semantic roles.
    pub fn select_font_for_char_family(
        &self,
        ch: char,
        font_family: Option<&str>,
        bold: bool,
        italic: bool,
        mono: bool,
    ) -> Option<FontId> {
        self.select_font_for_cluster_family(ch, None, font_family, bold, italic, mono)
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

    /// Read raw bytes of an OpenType table (e.g. `*b"MATH"`) together with the face's `units_per_em`.
    pub fn raw_table_data(&self, id: FontId, tag: [u8; 4]) -> Option<(Vec<u8>, f32)> {
        use skrifa::raw::TableProvider as _;
        let entry = self.faces.get(id.0)?;
        let font_ref = FontRef::from_index(&entry.data, entry.face_index).ok()?;
        let data = font_ref.data_for_tag(skrifa::Tag::new(&tag))?;
        Some((data.as_bytes().to_vec(), entry.units_per_em))
    }

    /// Look up the nominal OpenType glyph ID mapped from `ch` in the given font face.
    pub fn glyph_id_for_char(&self, id: FontId, ch: char) -> Option<u16> {
        let entry = self.faces.get(id.0)?;
        let font_ref = FontRef::from_index(&entry.data, entry.face_index).ok()?;
        let gid = font_ref.charmap().map(ch)?;
        u16::try_from(gid.to_u32()).ok().filter(|&g| g != 0)
    }

    /// Return `(x_advance_pt, ascent_pt, descent_pt)` for a raw glyph ID at `font_size_pt`.
    pub fn glyph_advance_and_bounds_pt(
        &self,
        id: FontId,
        glyph_id: u16,
        font_size_pt: f32,
    ) -> Option<(f32, f32, f32)> {
        let entry = self.faces.get(id.0)?;
        let font_ref = FontRef::from_index(&entry.data, entry.face_index).ok()?;
        let gm = font_ref.glyph_metrics(Size::new(font_size_pt), LocationRef::default());
        let gid = skrifa::GlyphId::new(u32::from(glyph_id));
        let adv = gm.advance_width(gid).unwrap_or(font_size_pt * 0.5);
        let (asc, desc) = if let Some(bbox) = gm.bounds(gid) {
            (bbox.y_max.max(0.0), (-bbox.y_min).max(0.0))
        } else {
            (
                entry.ascent_em * font_size_pt,
                entry.descent_em * font_size_pt,
            )
        };
        Some((adv, asc, desc))
    }

    /// Select the preferred font face for OpenType `MATH` table metrics.
    ///
    /// Prefers the first matching `font_family` face with a `MATH` table, then `FontRole::Regular`
    /// if it carries a `MATH` table, then any registered face with a `MATH` table, and finally
    /// `FontRole::Regular` (or `FontId(0)`).
    pub fn preferred_math_font_id(&self, font_family: Option<&str>) -> Option<FontId> {
        if self.faces.is_empty() {
            return None;
        }
        let families = font_family.map(parse_font_family_list).unwrap_or_default();
        for fam in &families {
            for (idx, f) in self.faces.iter().enumerate() {
                let matches = f.family.as_deref() == Some(fam.as_str())
                    || f.aliases.iter().any(|a| a == fam)
                    || f.open_type_families.iter().any(|a| a == fam);
                if matches && self.raw_table_data(FontId(idx), *b"MATH").is_some() {
                    return Some(FontId(idx));
                }
            }
        }
        if let Some((idx, _)) = self.faces.iter().enumerate().find(|(i, f)| {
            f.role == FontRole::Regular && self.raw_table_data(FontId(*i), *b"MATH").is_some()
        }) {
            return Some(FontId(idx));
        }
        if let Some((idx, _)) = self
            .faces
            .iter()
            .enumerate()
            .find(|(i, _)| self.raw_table_data(FontId(*i), *b"MATH").is_some())
        {
            return Some(FontId(idx));
        }
        self.faces
            .iter()
            .position(|f| f.role == FontRole::Regular)
            .map(FontId)
            .or(Some(FontId(0)))
    }

    /// Build a deterministic `usvg::fontdb::Database` containing ONLY fonts from this bundle.
    ///
    /// Never calls `load_system_fonts()`, guaranteeing cross-machine SVG/PDF determinism.
    #[cfg(feature = "svg")]
    pub fn build_usvg_fontdb(&self) -> Arc<usvg::fontdb::Database> {
        let mut db = usvg::fontdb::Database::new();
        let mut regular = None;
        let mut mono = None;
        for entry in &self.faces {
            let loaded = db.load_font_source(usvg::fontdb::Source::Binary(entry.data.clone()));
            let family = loaded
                .iter()
                .filter_map(|&id| db.face(id))
                .find(|face| face.index == entry.face_index)
                .and_then(|face| face.families.first())
                .map(|(family, _)| family.clone());
            match entry.role {
                FontRole::Regular if regular.is_none() => regular = family,
                FontRole::Mono if mono.is_none() => mono = family,
                _ => {}
            }
        }
        // usvg falls back to the generic serif family when a named SVG font is absent.
        // Resolve generic families from the registered fonts, keeping fallback deterministic.
        if let Some(family) = regular.or_else(|| {
            db.faces()
                .find_map(|face| face.families.first().map(|(family, _)| family.clone()))
        }) {
            db.set_serif_family(family.clone());
            db.set_sans_serif_family(family.clone());
            db.set_monospace_family(mono.unwrap_or(family));
        }
        Arc::new(db)
    }
}

/// Maximum decoded byte size allowed for an inline raster `data:` image inside an SVG.
#[cfg(feature = "svg")]
const MAX_SVG_DATA_IMAGE_BYTES: usize = 8 * 1024 * 1024;

/// Build hardened `usvg::Options` that forbid all local filesystem access (`<image href="...">`)
/// and reject nested SVG/SVGZ data URIs while allowing bounded raster data URIs.
#[cfg(feature = "svg")]
pub(crate) fn hardened_usvg_options(fontdb: Arc<usvg::fontdb::Database>) -> usvg::Options<'static> {
    let image_href_resolver = usvg::ImageHrefResolver {
        resolve_data: Box::new(|mime: &str, data: Arc<Vec<u8>>, _opts: &usvg::Options| {
            if data.is_empty() || data.len() > MAX_SVG_DATA_IMAGE_BYTES {
                return None;
            }
            match mime.to_ascii_lowercase().as_str() {
                "image/png" => Some(usvg::ImageKind::PNG(data)),
                "image/jpeg" | "image/jpg" => Some(usvg::ImageKind::JPEG(data)),
                "image/gif" => Some(usvg::ImageKind::GIF(data)),
                "image/webp" => Some(usvg::ImageKind::WEBP(data)),
                _ => None,
            }
        }),
        resolve_string: Box::new(|_href: &str, _opts: &usvg::Options| None),
    };
    usvg::Options {
        resources_dir: None,
        fontdb,
        image_href_resolver,
        ..Default::default()
    }
}

#[cfg(all(test, feature = "svg"))]
mod svg_security_tests {
    use super::*;

    fn has_any_image_node(group: &usvg::Group) -> bool {
        for child in group.children() {
            match child {
                usvg::Node::Image(_) => return true,
                usvg::Node::Group(g) if has_any_image_node(g) => return true,
                _ => {}
            }
        }
        false
    }

    #[test]
    fn hardened_usvg_blocks_local_file_and_nested_svg_images() {
        // Minimal valid 1x1 PNG file on disk that must NEVER be read by usvg.
        let png_bytes: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00,
            0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0A, 0x49, 0x44, 0x41, 0x54, 0x78,
            0x9C, 0x63, 0x00, 0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00,
            0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let tmp = std::env::temp_dir().join(format!(
            "sorane-typeset-usvg-block-{}.png",
            std::process::id()
        ));
        std::fs::write(&tmp, png_bytes).unwrap();
        let svg_local = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><image href="{}" width="10" height="10"/></svg>"#,
            tmp.display()
        );
        let opts = hardened_usvg_options(Arc::new(usvg::fontdb::Database::new()));
        let tree = usvg::Tree::from_str(&svg_local, &opts).unwrap();
        let _ = std::fs::remove_file(&tmp);
        assert!(
            !has_any_image_node(tree.root()),
            "hardened_usvg_options must block local filesystem <image href>"
        );

        let svg_nested = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><image href="data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4=" width="10" height="10"/></svg>"#;
        let tree_nested = usvg::Tree::from_str(svg_nested, &opts).unwrap();
        assert!(
            !has_any_image_node(tree_nested.root()),
            "hardened_usvg_options must block nested SVG data URIs"
        );

        let svg_data_png = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><image href="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAACklEQVR4nGMAAQAABQABDQottAAAAABJRU5ErkJggg==" width="10" height="10"/></svg>"#;
        let tree_png = usvg::Tree::from_str(svg_data_png, &opts).unwrap();
        assert!(
            has_any_image_node(tree_png.root()),
            "hardened_usvg_options should still allow inline raster PNG data URIs"
        );
    }
}
