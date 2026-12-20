// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure Rust, zero-MPL CSS Paged Media parsing, cascade, pagination, and PDF rendering engine.
//!
//! Pipeline stages:
//!
//! 1. [`dom`]: Arena-backed, deterministic HTML5 DOM parsed via `html5ever`.
//! 2. [`css`]: CSS Paged Media / GCPM stylesheet, value, and selector parser built on `cssparser`.
//! 3. [`style`]: Print cascade, logical-axis normalization, pseudo-elements, and `@page` resolution.
//! 4. [`box_tree`]: Fragmentation-ready [`box_tree::LogicalBoxTree`] lowering.
//! 5. [`font`], [`ja`], [`inline`], & [`vertical`]: Deterministic explicit font bundle, `rustybuzz` shaping, IVS/UAX #50/JLREQ, and horizontal/vertical line breaking.
//! 6. [`layout`]: Horizontal & `vertical-rl` Fragmentation-First paginator with multi-column, page floats, and footnotes producing a [`layout::FragmentTree`].
//! 7. [`pdf`]: `krilla` + `krilla-svg` Tagged PDF backend with commercial print boxes/marks (`bleed`/`marks`), CMYK/spot colors, clickable links, and PDF/A-2b / PDF/UA-1 validators.
//! 8. [`webpub`]: Multi-chapter W3C / Vivliostyle Web Publication Manifest (`publication.json`) concatenation.
//! 9. [`wasm`]: `wasm-bindgen` bindings and option parsers for browser/edge execution.

pub mod box_tree;
pub mod counter_style;
pub mod css;
pub mod dom;
pub mod font;
pub mod inline;
pub mod ja;
pub mod layout;
pub mod math;
pub mod pdf;
pub mod style;
pub mod vertical;
pub mod wasm;
pub mod webpub;

use std::fmt;

use serde::Serialize;

use crate::{
    box_tree::{LogicalBoxTree, build_box_tree},
    css::{Stylesheet, parse_stylesheet},
    dom::{Dom, parse_html},
    font::FontBundle,
    layout::{FragmentTree, paginate_document},
    pdf::{PdfOptions, render_pdf},
    style::{PageMasterSet, WritingMode, compute_styles},
};

/// Errors returned by font loading, layout, PDF serialization, or WebPub loading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypesetError {
    /// Failed to parse or register a font face.
    FontLoad(String),
    /// Layout or PDF rendering was requested with an empty [`FontBundle`].
    NoFontsLoaded,
    /// Failed to encode the output PDF via `krilla`.
    PdfEncode(String),
    /// Failed to decode or parse an embedded SVG asset.
    SvgDecode(String),
    /// Failed to parse or read a Web Publication manifest or chapter resource.
    WebPub(String),
}

impl fmt::Display for TypesetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FontLoad(msg) => write!(f, "font error: {msg}"),
            Self::NoFontsLoaded => write!(f, "font bundle is empty"),
            Self::PdfEncode(msg) => write!(f, "PDF encode error: {msg}"),
            Self::SvgDecode(msg) => write!(f, "SVG decode error: {msg}"),
            Self::WebPub(msg) => write!(f, "webpub error: {msg}"),
        }
    }
}

impl std::error::Error for TypesetError {}

/// Prepared typesetting intermediate representation ready for Phase 2+ pagination and rendering.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TypesetDocument {
    /// Parsed arena HTML5 DOM.
    pub dom: Dom,
    /// Merged print stylesheet extracted from embedded `style` elements and `extra_css`.
    pub stylesheet: Stylesheet,
    /// Parsed `@page` rule set supporting `:first`, `:left`, `:right`, `:blank`, and named pages.
    pub page_masters: PageMasterSet,
    /// Fragmentation-ready logical box tree.
    pub box_tree: LogicalBoxTree,
    /// Root document writing mode governing page progression (`ltr` vs `rtl`).
    pub reading_progression: WritingMode,
    /// Declared document language from root `html` `lang` attribute, if present.
    pub lang: Option<String>,
}

/// Parse an HTML5 document and optional external CSS stylesheets into a [`TypesetDocument`].
pub fn prepare_document(html: &str, extra_css: &[&str]) -> TypesetDocument {
    let dom = parse_html(html);
    let lang = dom.lang().map(str::to_owned);

    let mut stylesheet = Stylesheet::default();
    for css_text in dom.extract_style_texts() {
        stylesheet.merge(parse_stylesheet(&css_text));
    }
    for css_text in extra_css {
        stylesheet.merge(parse_stylesheet(css_text));
    }

    let styled = compute_styles(&dom, &stylesheet);
    let reading_progression = dom
        .document_element()
        .map(|id| styled.style(id).writing_mode)
        .unwrap_or(WritingMode::HorizontalTb);
    let page_masters = PageMasterSet::from_stylesheet(&stylesheet);
    let box_tree = build_box_tree(&dom, &styled);

    TypesetDocument {
        dom,
        stylesheet,
        page_masters,
        box_tree,
        reading_progression,
        lang,
    }
}

/// End-to-end convenience entry point converting HTML5 + CSS directly into a [`FragmentTree`] and PDF bytes.
pub fn render_html_to_pdf(
    html: &str,
    extra_css: &[&str],
    fonts: &FontBundle,
    pdf_options: &PdfOptions,
) -> Result<(FragmentTree, Vec<u8>), TypesetError> {
    let doc = prepare_document(html, extra_css);
    let augmented;
    let effective_fonts = if doc.stylesheet.font_faces.is_empty() {
        fonts
    } else {
        augmented = fonts.with_stylesheet_font_faces(&doc.stylesheet);
        &augmented
    };
    let tree = paginate_document(&doc, effective_fonts)?;
    let mut effective_opts = pdf_options.clone();
    if effective_opts.lang.is_none() {
        effective_opts.lang = doc.lang.clone();
    }
    let pdf_bytes = render_pdf(&tree, effective_fonts, &effective_opts)?;
    Ok((tree, pdf_bytes))
}
