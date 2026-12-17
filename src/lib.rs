// SPDX-License-Identifier: MIT OR Apache-2.0

//! Render Markdown with Sorane extensions and YAML or TOML metadata.
//!
//! The renderer consumes a UTF-8 string and returns an HTML fragment. It does
//! not read files, fetch network resources, or execute scripts or commands in
//! fenced blocks (the optional native `typst-preview` feature compiles Typst
//! typesetting expressions in an I/O-disabled world, optionally reading host
//! font files listed in `SORANE_TYPST_FONTS`). See the crate README for the
//! syntax and output contract.

#[cfg(feature = "references")]
mod academic;
mod analyze;
#[cfg(feature = "diagrams")]
mod ascii;
mod bibliography;
#[cfg(feature = "diagrams")]
mod bpmn;
#[cfg(feature = "browser-mockups")]
mod browser;
#[cfg(feature = "calendars")]
mod calendar;
#[cfg(feature = "canvases")]
mod canvas;
#[cfg(feature = "diagrams")]
mod chart;
mod chunk;
mod citations;
mod config;
mod crossrefs;
mod disclosure;
mod ext;
mod fence;
#[cfg(feature = "grammars")]
mod grammar;
mod highlight;
mod inline;
mod lint;
mod lint_fix;
mod lint_workspace;
mod local_links;
#[cfg(feature = "maps")]
mod map;
mod metadata;
mod myst;
mod notes;
mod output;
mod patch;
mod policy;
mod preview;
mod publication;
#[cfg(feature = "rdf")]
mod rdf;
mod references;
mod render;
mod sheet;
#[cfg(feature = "specifications")]
mod spec;
#[cfg(feature = "diagrams")]
mod structurizr;
mod table_spans;
#[cfg(feature = "terminals")]
mod terminal;
mod theme;
#[cfg(feature = "diagrams")]
mod trace;
mod transcript;
#[cfg(all(feature = "typst-preview", not(target_arch = "wasm32")))]
mod typst_preview;
mod util;
mod visuals;

use std::{borrow::Cow, collections::BTreeMap};

use serde::{Deserialize, Serialize};

pub use analyze::{
    AnalyzedFence, AnalyzedFootnote, AnalyzedHeading, AnalyzedImage, AnalyzedLabel, AnalyzedLink,
    AnalyzedTable, AnalyzedTableHeaderCell, DocumentAnalysis, LabelKind, LinkKind, TextSpan,
    analyze,
};
pub use chunk::{ChunkFootnote, ChunkOptions, DocumentChunk, DocumentChunks, chunk};
pub use config::{ConfigError, ProfileConfig, ProjectConfig};
#[cfg(not(target_arch = "wasm32"))]
pub use ext::DiskFenceCache;
pub use ext::{
    FenceCache, FenceContext, FenceRenderer, MemoryFenceCache, RenderExtensions, fence_cache_key,
};
pub use fence::{
    FenceError, FenceSvg, render_fence, render_fence_svg, render_fence_svg_with_theme,
    render_fence_with_theme,
};
pub use lint::{
    LintError, LintIssue, LintOptions, LintReport, LintSeverity, LintSummary, RuleLevel, lint,
    sarif_log,
};
pub use lint_fix::{AppliedFix, FixReport, fix_lint};
pub use lint_workspace::{
    WorkspaceLintFile, WorkspaceLintReport, lint_workspace, lint_workspace_with_known_paths,
};
pub use output::{
    ResolveOptions, StandaloneOptions, render_standalone, resolve_markdown,
    standalone_html_from_document,
};
pub use policy::{
    PolicyItem, extract_policies_from_fences, format_policies_plain_text, parse_policy_fence,
    parse_policy_refs_fence,
};
pub use sheet::{
    SheetBanner, SheetCol, SheetCompare, SheetCompareSide, SheetImage, SheetPanel, SheetRow,
    SheetSpec, format_sheet_plain_text, parse_sheet_fence,
};
pub use visuals::{
    AnnotatedImageSpec, EraMilestone, EraPhase, EraTimelineSpec, ImageCallout,
    format_annotated_image_plain_text, format_era_timeline_plain_text, parse_annotated_image_fence,
    parse_era_timeline_fence,
};

/// Base CSS stylesheet for standalone HTML documents rendered by soraneMark.
pub const BASE_CSS: &str = include_str!("../assets/sorane-mark.css");
pub use metadata::{Metadata, MetadataError, MetadataFormat, parse_metadata};
pub use preview::{PreviewError, PreviewFormat, StructuredPreview, preview};
pub use publication::{
    Audience, CriticMarkup, ManualProfile, SelectedBody, SourceSpan, select_body,
};
#[cfg(feature = "specifications")]
pub use spec::traceability::{
    ReferenceCheck, ReferenceStatus, RequirementCheck, check_traceability,
};
pub use theme::{Theme, ThemeError, ThemeStylesheet, ThemeTokenSource};

/// Policy for automatically generated heading IDs. Explicit labels take precedence.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum HeadingIds {
    /// Preserve existing Sites fragment identifiers.
    #[default]
    Sites,
    /// Follow the Docs heading and duplicate numbering rules.
    Docs,
}

/// Options shared by native builds and WebAssembly builds.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RenderOptions {
    /// Select one fragment convention for all links, headings and the TOC.
    pub heading_ids: HeadingIds,
    /// Force the audience for restricted content, overriding front matter.
    pub audience: Option<Audience>,
    /// Force the training edition, overriding front matter.
    pub manual_profile: Option<ManualProfile>,
    /// Apply edits before parsing. Only the host can opt in to old text and comments.
    pub critic_markup: CriticMarkup,
    /// Host-supplied BibTeX or CSL-JSON text keyed by the bibliography path in front matter.
    pub bibliographies: BTreeMap<String, String>,
    /// Site-wide glossary, keyed by the source identifier in `[[term:id]]`.
    pub glossary: BTreeMap<String, GlossaryTerm>,
    /// Published paths or aliases for resolving Obsidian note links.
    pub note_links: BTreeMap<String, NoteLink>,
    /// Published image URLs keyed by the source-relative attachment path.
    pub image_links: BTreeMap<String, String>,
    /// Apply lightweight built-in syntax highlighting (`<span class="hl-*">`) to plain fenced code blocks.
    #[serde(default)]
    pub highlight_code: bool,
    /// Active publication targets (e.g. `["doc", "full"]`, `["slides", "summary"]`, `["rag"]`).
    pub targets: Vec<String>,
    /// Preserve `:::notes` / `:::speaker-notes` containers instead of omitting them.
    pub preserve_speaker_notes: bool,
    /// Host-supplied variables merged under front matter `vars:`.
    pub vars: BTreeMap<String, serde_json::Value>,
    /// Host-supplied Markdown snippets keyed by path for `::: include` / `{{include:...}}`.
    pub includes: BTreeMap<String, String>,
}

/// A published note and the anchors of its headings.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoteLink {
    pub href: String,
    #[serde(default)]
    pub headings: BTreeMap<String, String>,
}

/// A link target supplied by the site that owns the glossary.
#[derive(Debug, Clone, Deserialize)]
pub struct GlossaryTerm {
    pub title: String,
    pub href: String,
    #[serde(default)]
    pub description: Option<String>,
}

/// A rendered document and the information needed by a site generator.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Document {
    pub html: String,
    pub metadata: Option<Metadata>,
    pub headings: Vec<Heading>,
    pub fences: Vec<Fence>,
    pub diagnostics: Vec<Diagnostic>,
}

/// An HTML fragment to use with its scoped stylesheet.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct ThemedDocument {
    #[serde(flatten)]
    pub document: Document,
    pub stylesheet: ThemeStylesheet,
}

/// A rendered document with an optional scoped stylesheet.
///
/// Serializes identically to [`Document`] when `stylesheet` is `None`, or to
/// [`ThemedDocument`] when a theme stylesheet is attached.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{Renderer, StandaloneOptions, Theme};
///
/// let theme = Theme::light();
/// let rendered = Renderer::new()
///     .theme(&theme)
///     .render("# 概要\n\n本文です。\n")?;
/// assert!(rendered.stylesheet.is_some());
/// let html = rendered.standalone_html(&StandaloneOptions::default());
/// assert!(html.starts_with("<!DOCTYPE html>"));
/// assert!(rendered.into_themed().is_some());
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
#[derive(Debug, Clone, PartialEq, Serialize)]
#[non_exhaustive]
pub struct RenderedDocument {
    #[serde(flatten)]
    pub document: Document,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stylesheet: Option<ThemeStylesheet>,
}

impl RenderedDocument {
    /// Wrap this rendered document (and any attached stylesheet) into a standalone HTML5 page.
    pub fn standalone_html(&self, standalone: &StandaloneOptions) -> String {
        standalone_html_from_document(&self.document, self.stylesheet.as_ref(), standalone)
    }

    /// Convert into a [`ThemedDocument`] if a theme stylesheet is attached.
    pub fn into_themed(self) -> Option<ThemedDocument> {
        self.stylesheet.map(|stylesheet| ThemedDocument {
            document: self.document,
            stylesheet,
        })
    }
}

#[derive(Debug, Clone, Copy, Default)]
enum RendererTheme<'a> {
    #[default]
    None,
    Single(&'a Theme),
    Dual {
        light: &'a Theme,
        dark: &'a Theme,
    },
}

/// Configurable, reusable Markdown renderer combining options and optional single or dual themes.
///
/// A configured `Renderer` is `Clone + Send + Sync` and can be shared across threads
/// alongside per-call [`RenderExtensions`].
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{MemoryFenceCache, RenderExtensions, RenderOptions, Renderer, Theme};
///
/// let opts = RenderOptions::default();
/// let light = Theme::light();
/// let dark = Theme::dark();
/// let renderer = Renderer::with_options(&opts).theme_pair(&light, &dark);
/// let mut cache = MemoryFenceCache::new();
/// let mut ext = RenderExtensions::new().with_cache(&mut cache);
/// let out = renderer.render_with_extensions("```qr\nhttps://sorane.dev\n```\n", &mut ext)?;
/// assert!(out.stylesheet.is_some());
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct Renderer<'a> {
    options: Cow<'a, RenderOptions>,
    theme: RendererTheme<'a>,
}

impl<'a> Renderer<'a> {
    /// Create a renderer with default [`RenderOptions`] and no theme.
    pub fn new() -> Renderer<'static> {
        Renderer::default()
    }

    /// Create a renderer borrowing host [`RenderOptions`].
    pub fn with_options(options: &'a RenderOptions) -> Self {
        Self {
            options: Cow::Borrowed(options),
            theme: RendererTheme::None,
        }
    }

    /// Replace the [`RenderOptions`] used by this renderer.
    pub fn options(mut self, options: &'a RenderOptions) -> Self {
        self.options = Cow::Borrowed(options);
        self
    }

    /// Apply a single [`Theme`] and emit a scoped stylesheet.
    pub fn theme(mut self, theme: &'a Theme) -> Self {
        self.theme = RendererTheme::Single(theme);
        self
    }

    /// Apply an optional single [`Theme`], or clear theming when `None`.
    pub fn theme_opt(mut self, theme: Option<&'a Theme>) -> Self {
        self.theme = match theme {
            Some(theme) => RendererTheme::Single(theme),
            None => RendererTheme::None,
        };
        self
    }

    /// Apply a dual light/dark [`Theme`] pair with automatic `<picture>` diagram switching.
    pub fn theme_pair(mut self, light: &'a Theme, dark: &'a Theme) -> Self {
        self.theme = RendererTheme::Dual { light, dark };
        self
    }

    /// Clear any attached theme so rendering emits an unstyled HTML fragment.
    pub fn without_theme(mut self) -> Self {
        self.theme = RendererTheme::None;
        self
    }

    /// Render a Markdown document using built-in fence renderers.
    pub fn render(&self, source: &str) -> Result<RenderedDocument, MetadataError> {
        match self.theme {
            RendererTheme::None => {
                let document = render::document(
                    source,
                    self.options.as_ref(),
                    &mut |_, fence_source, info| render_fence(fence_source, info),
                )?;
                Ok(RenderedDocument {
                    document,
                    stylesheet: None,
                })
            }
            RendererTheme::Single(theme) => {
                let document = render::document(
                    source,
                    self.options.as_ref(),
                    &mut |_, fence_source, info| render_fence_with_theme(fence_source, info, theme),
                )?;
                let themed = theme_document(document, theme);
                Ok(RenderedDocument {
                    document: themed.document,
                    stylesheet: Some(themed.stylesheet),
                })
            }
            RendererTheme::Dual { light, dark } => {
                let document = render::document(
                    source,
                    self.options.as_ref(),
                    &mut |_, fence_source, info| {
                        if fence::is_builtin_theme_sensitive(info) {
                            combine_dual_fence(
                                render_fence_with_theme(fence_source, info, light),
                                render_fence_with_theme(fence_source, info, dark),
                            )
                        } else {
                            render_fence(fence_source, info)
                        }
                    },
                )?;
                let themed = dual_theme_document(document, light, dark);
                Ok(RenderedDocument {
                    document: themed.document,
                    stylesheet: Some(themed.stylesheet),
                })
            }
        }
    }

    /// Render a Markdown document using host-supplied custom fence renderers and/or cache.
    pub fn render_with_extensions(
        &self,
        source: &str,
        extensions: &mut RenderExtensions<'_>,
    ) -> Result<RenderedDocument, MetadataError> {
        match self.theme {
            RendererTheme::None => {
                let document = render::document(
                    source,
                    self.options.as_ref(),
                    &mut |offset, fence_source, info| {
                        extensions.resolve(offset, fence_source, info, None)
                    },
                )?;
                Ok(RenderedDocument {
                    document,
                    stylesheet: None,
                })
            }
            RendererTheme::Single(theme) => {
                let document = render::document(
                    source,
                    self.options.as_ref(),
                    &mut |offset, fence_source, info| {
                        extensions.resolve(offset, fence_source, info, Some(theme))
                    },
                )?;
                let themed = theme_document(document, theme);
                Ok(RenderedDocument {
                    document: themed.document,
                    stylesheet: Some(themed.stylesheet),
                })
            }
            RendererTheme::Dual { light, dark } => {
                let document = render::document(
                    source,
                    self.options.as_ref(),
                    &mut |offset, fence_source, info| {
                        if extensions.has_custom_renderers()
                            || fence::is_builtin_theme_sensitive(info)
                        {
                            combine_dual_fence(
                                extensions.resolve(offset, fence_source, info, Some(light)),
                                extensions.resolve(offset, fence_source, info, Some(dark)),
                            )
                        } else {
                            extensions.resolve(offset, fence_source, info, None)
                        }
                    },
                )?;
                let themed = dual_theme_document(document, light, dark);
                Ok(RenderedDocument {
                    document: themed.document,
                    stylesheet: Some(themed.stylesheet),
                })
            }
        }
    }

    /// Render a complete standalone printable HTML5 page.
    pub fn render_standalone(
        &self,
        source: &str,
        standalone: &StandaloneOptions,
    ) -> Result<String, MetadataError> {
        Ok(self.render(source)?.standalone_html(standalone))
    }

    /// Render standalone printable HTML5 using host-supplied custom fence renderers and/or cache.
    pub fn render_standalone_with_extensions(
        &self,
        source: &str,
        standalone: &StandaloneOptions,
        extensions: &mut RenderExtensions<'_>,
    ) -> Result<String, MetadataError> {
        Ok(self
            .render_with_extensions(source, extensions)?
            .standalone_html(standalone))
    }
}

/// A heading in document order with its actual output ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Heading {
    pub level: u8,
    pub id: String,
    pub text: String,
}

/// An explicitly fenced block, available to hosts for additional rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fence {
    pub language: String,
    pub info: String,
    pub source: String,
}

/// A recoverable problem while rendering. Positions are UTF-8 byte offsets
/// into the input document, including its front matter if present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub offset: usize,
    /// Human-readable explanation of why the diagnostic was emitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// Why a construct fell back to a safe rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum DiagnosticKind {
    DuplicateFootnote,
    DuplicateLabel,
    UnresolvedReference,
    InvalidBibliography,
    UnresolvedCitation,
    InvalidFence,
    InvalidMath,
    InvalidStructuredPreview,
    ReviewSource,
    UnsafeUrl,
    UnknownTerm,
}

/// Render a document. Invalid metadata or publication controls fail the document. Unsupported
/// math and unresolved glossary links fall back to readable text in the HTML.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{RenderOptions, render};
///
/// let doc = render("# 案内 {#intro}\n\n{申請|しんせい}の流れ", &RenderOptions::default())?;
/// assert_eq!(doc.headings[0].id, "intro");
/// assert!(doc.html.contains("<ruby>申請<rt>しんせい</rt></ruby>"));
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn render(source: &str, options: &RenderOptions) -> Result<Document, MetadataError> {
    Ok(Renderer::with_options(options).render(source)?.document)
}

/// Render using a theme explicitly supplied by the host.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{RenderOptions, Theme, render_with_theme};
///
/// let theme = Theme::from_yaml("colors:\n  surface: '#ffffff'\n  text: '#192937'\n")
///     .expect("valid theme");
/// let themed = render_with_theme("# 概要", &RenderOptions::default(), &theme)?;
/// assert!(themed.document.html.contains(&themed.stylesheet.class_name));
/// assert!(themed.stylesheet.css.contains("#ffffff"));
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn render_with_theme(
    source: &str,
    options: &RenderOptions,
    theme: &Theme,
) -> Result<ThemedDocument, MetadataError> {
    Ok(Renderer::with_options(options)
        .theme(theme)
        .render(source)?
        .into_themed()
        .expect("single theme produces stylesheet"))
}

/// Render a document using host-supplied custom fence renderers and/or cache.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{FenceContext, RenderExtensions, RenderOptions, render_with_extensions};
///
/// let mut ext = RenderExtensions::new().before_builtin(|ctx: &FenceContext<'_>| {
///     (ctx.language == "badge")
///         .then(|| Ok(format!("<span class=\"badge\">{}</span>", ctx.source.trim())))
/// });
/// let doc = render_with_extensions("```badge\nNEW\n```\n", &RenderOptions::default(), &mut ext)?;
/// assert!(doc.html.contains("<span class=\"badge\">NEW</span>"));
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn render_with_extensions(
    source: &str,
    options: &RenderOptions,
    extensions: &mut RenderExtensions<'_>,
) -> Result<Document, MetadataError> {
    Ok(Renderer::with_options(options)
        .render_with_extensions(source, extensions)?
        .document)
}

/// Render a themed document using host-supplied custom fence renderers and/or cache.
pub fn render_with_theme_and_extensions(
    source: &str,
    options: &RenderOptions,
    theme: &Theme,
    extensions: &mut RenderExtensions<'_>,
) -> Result<ThemedDocument, MetadataError> {
    Ok(Renderer::with_options(options)
        .theme(theme)
        .render_with_extensions(source, extensions)?
        .into_themed()
        .expect("single theme produces stylesheet"))
}

/// Render standalone printable HTML5 using host-supplied extensions and optional theme.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{
///     MemoryFenceCache, RenderExtensions, RenderOptions, StandaloneOptions,
///     render_standalone_with_extensions,
/// };
///
/// let mut cache = MemoryFenceCache::new();
/// let mut ext = RenderExtensions::new().with_cache(&mut cache);
/// let html = render_standalone_with_extensions(
///     "```qr\nhttps://example.org\n```\n",
///     &RenderOptions::default(),
///     None,
///     &StandaloneOptions::default(),
///     &mut ext,
/// )?;
/// assert!(html.starts_with("<!DOCTYPE html>"));
/// drop(ext);
/// assert_eq!(cache.misses(), 1);
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn render_standalone_with_extensions(
    source: &str,
    options: &RenderOptions,
    theme: Option<&Theme>,
    standalone: &StandaloneOptions,
    extensions: &mut RenderExtensions<'_>,
) -> Result<String, MetadataError> {
    Renderer::with_options(options)
        .theme_opt(theme)
        .render_standalone_with_extensions(source, standalone, extensions)
}

/// Render a document with dual light/dark stylesheets and automatic diagram `<picture>` switching.
///
/// Theme-independent fences are emitted once without duplication. Diagrams whose single-`<img>`
/// markup differs only in `src` become a `<picture>` element with a `(prefers-color-scheme: dark)`
/// `<source>`, while other theme-dependent fence HTML falls back to `.sorane-dual-light` and
/// `.sorane-dual-dark` containers.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{RenderOptions, Theme, render_with_theme_pair};
///
/// let themed = render_with_theme_pair(
///     "# Dual Theme\n\nBody text.\n",
///     &RenderOptions::default(),
///     &Theme::light(),
///     &Theme::dark(),
/// )?;
/// assert!(themed.stylesheet.css.contains("prefers-color-scheme: dark"));
/// assert!(themed.document.html.contains(&themed.stylesheet.class_name));
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn render_with_theme_pair(
    source: &str,
    options: &RenderOptions,
    light: &Theme,
    dark: &Theme,
) -> Result<ThemedDocument, MetadataError> {
    Ok(Renderer::with_options(options)
        .theme_pair(light, dark)
        .render(source)?
        .into_themed()
        .expect("dual theme produces stylesheet"))
}

/// Render a dual-theme document using host-supplied custom fence renderers and/or cache.
pub fn render_with_theme_pair_and_extensions(
    source: &str,
    options: &RenderOptions,
    light: &Theme,
    dark: &Theme,
    extensions: &mut RenderExtensions<'_>,
) -> Result<ThemedDocument, MetadataError> {
    Ok(Renderer::with_options(options)
        .theme_pair(light, dark)
        .render_with_extensions(source, extensions)?
        .into_themed()
        .expect("dual theme produces stylesheet"))
}

/// Render standalone printable HTML5 using a dual light/dark theme pair.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{
///     RenderOptions, StandaloneOptions, Theme, render_standalone_with_theme_pair,
/// };
///
/// let html = render_standalone_with_theme_pair(
///     "# Dual Standalone\n\nBody text.\n",
///     &RenderOptions::default(),
///     &Theme::light(),
///     &Theme::dark(),
///     &StandaloneOptions::default(),
/// )?;
/// assert!(html.starts_with("<!DOCTYPE html>"));
/// assert!(html.contains("@media (prefers-color-scheme: dark)"));
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
pub fn render_standalone_with_theme_pair(
    source: &str,
    options: &RenderOptions,
    light: &Theme,
    dark: &Theme,
    standalone: &StandaloneOptions,
) -> Result<String, MetadataError> {
    Renderer::with_options(options)
        .theme_pair(light, dark)
        .render_standalone(source, standalone)
}

/// Render standalone printable HTML5 with a dual light/dark theme pair and custom extensions.
pub fn render_standalone_with_theme_pair_and_extensions(
    source: &str,
    options: &RenderOptions,
    light: &Theme,
    dark: &Theme,
    standalone: &StandaloneOptions,
    extensions: &mut RenderExtensions<'_>,
) -> Result<String, MetadataError> {
    Renderer::with_options(options)
        .theme_pair(light, dark)
        .render_standalone_with_extensions(source, standalone, extensions)
}

fn theme_document(mut document: Document, theme: &Theme) -> ThemedDocument {
    let stylesheet = theme.stylesheet();
    document.html = format!(
        "<div class=\"{}\">\n{}</div>\n",
        stylesheet.class_name, document.html
    );
    ThemedDocument {
        document,
        stylesheet,
    }
}

fn dual_theme_document(mut document: Document, light: &Theme, dark: &Theme) -> ThemedDocument {
    let stylesheet = Theme::dual_stylesheet(light, dark);
    document.html = format!(
        "<div class=\"{}\">\n{}</div>\n",
        stylesheet.class_name, document.html
    );
    ThemedDocument {
        document,
        stylesheet,
    }
}

fn combine_dual_fence(
    light: Option<Result<String, FenceError>>,
    dark: Option<Result<String, FenceError>>,
) -> Option<Result<String, FenceError>> {
    match (light, dark) {
        (None, None) => None,
        (Some(Err(err)), _) | (_, Some(Err(err))) => Some(Err(err)),
        (Some(Ok(light_html)), Some(Ok(dark_html))) => {
            if light_html == dark_html {
                Some(Ok(light_html))
            } else {
                Some(Ok(merge_dual_picture(&light_html, &dark_html).unwrap_or_else(
                    || {
                        format!(
                            "<div class=\"sorane-dual-light\">{light_html}</div>\n<div class=\"sorane-dual-dark\">{dark_html}</div>\n"
                        )
                    },
                )))
            }
        }
        (Some(Ok(html)), None) => Some(Ok(format!(
            "<div class=\"sorane-dual-light\">{html}</div>\n"
        ))),
        (None, Some(Ok(html))) => Some(Ok(format!(
            "<div class=\"sorane-dual-dark\">{html}</div>\n"
        ))),
    }
}

fn merge_dual_picture(light_html: &str, dark_html: &str) -> Option<String> {
    let l_start = light_html.find("<img ")?;
    let l_end = find_tag_end(light_html, l_start)?;
    let prefix = &light_html[..l_start];
    let suffix = &light_html[l_end..];
    if suffix.contains("<img ") {
        return None;
    }

    let d_start = dark_html.find("<img ")?;
    let d_end = find_tag_end(dark_html, d_start)?;
    if dark_html[d_end..].contains("<img ") {
        return None;
    }
    if prefix != &dark_html[..d_start] || suffix != &dark_html[d_end..] {
        return None;
    }

    let light_img = &light_html[l_start..l_end];
    let dark_img = &dark_html[d_start..d_end];
    let (l_s, l_e, l_q) = extract_img_src(light_img)?;
    let (d_s, d_e, d_q) = extract_img_src(dark_img)?;
    if l_q != d_q || light_img[..l_s] != dark_img[..d_s] || light_img[l_e..] != dark_img[d_e..] {
        return None;
    }

    let light_src = &light_img[l_s..l_e];
    let dark_src = &dark_img[d_s..d_e];
    if light_src == dark_src
        || dark_src.is_empty()
        || dark_src.contains(char::is_whitespace)
        || dark_src.starts_with(',')
        || dark_src.ends_with(',')
        || dark_src.contains(['"', '\'', '<', '>'])
    {
        return None;
    }
    Some(format!(
        "{prefix}<picture><source media=\"(prefers-color-scheme: dark)\" srcset=\"{dark_src}\">{light_img}</picture>{suffix}"
    ))
}

fn find_tag_end(html: &str, start: usize) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (offset, byte) in html.as_bytes()[start..].iter().copied().enumerate() {
        match quote {
            Some(q) if byte == q => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == b'>' => return Some(start + offset + 1),
            None => {}
        }
    }
    None
}

fn extract_img_src(tag: &str) -> Option<(usize, usize, u8)> {
    let bytes = tag.as_bytes();
    let mut i = bytes.strip_prefix(b"<img").map(|_| 4)?;
    while i < bytes.len() && !matches!(bytes[i], b'>' | b'/') {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || matches!(bytes[i], b'>' | b'/') {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'=' | b'>' | b'/')
        {
            i += 1;
        }
        let name = &tag[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let quote = bytes[i];
            if matches!(quote, b'"' | b'\'') {
                i += 1;
                let val_start = i;
                let rel_end = bytes[i..].iter().position(|&b| b == quote)?;
                let val_end = val_start + rel_end;
                if name.eq_ignore_ascii_case("src") {
                    return Some((val_start, val_end, quote));
                }
                i = val_end + 1;
            } else {
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
            }
        }
    }
    None
}

#[allow(dead_code)]
#[derive(serde::Deserialize)]
#[serde(untagged)]
enum SplitFenceValue {
    Html(String),
    Error { error: String },
}

#[allow(dead_code)]
pub(crate) fn render_document_with_fence_results_json(
    source: &str,
    results_json: &str,
    options: &RenderOptions,
    theme: Option<&Theme>,
) -> Result<Document, String> {
    let mut results: std::collections::HashMap<String, Option<SplitFenceValue>> =
        serde_json::from_str(results_json).map_err(|error| error.to_string())?;
    let mut render_fences = |key: &str, offset: usize, src: &str, info: &str| {
        let parsed_info = crate::fence::fence_info(info);
        let language = parsed_info.map_or("", |(lang, _)| lang);
        let is_module_fence = parsed_info
            .and_then(|(lang, attrs)| crate::fence::FenceModule::for_parts(lang, attrs))
            .is_some();
        let entry = results
            .remove(key)
            .or_else(|| results.remove(&offset.to_string()));
        if let Some(entry) = entry {
            match entry {
                Some(SplitFenceValue::Html(html)) => return Some(Ok(html)),
                Some(SplitFenceValue::Error { error }) => {
                    let (err_lang, message) = error
                        .split_once(" fence: ")
                        .map(|(l, m)| (l.to_owned(), m.to_owned()))
                        .unwrap_or_else(|| (language.into(), error));
                    return Some(Err(FenceError {
                        language: err_lang,
                        message,
                    }));
                }
                None if is_module_fence => {
                    return Some(Err(FenceError {
                        language: language.into(),
                        message: "fence module did not render the source".into(),
                    }));
                }
                None => {}
            }
        } else if is_module_fence {
            return Some(Err(FenceError {
                language: language.into(),
                message: "fence module did not render the source".into(),
            }));
        }
        match theme {
            Some(theme) => render_fence_with_theme(src, info, theme),
            None => render_fence(src, info),
        }
    };
    crate::render::document_with_keys(source, options, &mut render_fences)
        .map_err(|error| error.to_string())
}

#[cfg(all(feature = "wasm-fences", target_arch = "wasm32"))]
mod wasm {
    use wasm_bindgen::prelude::*;

    #[cfg(any(feature = "wasm", feature = "specifications"))]
    fn options(options_json: Option<String>) -> Result<crate::RenderOptions, JsError> {
        match options_json {
            Some(json) => {
                serde_json::from_str(&json).map_err(|error| JsError::new(&error.to_string()))
            }
            None => Ok(crate::RenderOptions::default()),
        }
    }

    /// Check a traceability fence against host-supplied source files.
    #[cfg(feature = "specifications")]
    #[wasm_bindgen]
    pub fn check_traceability_json(
        source: &str,
        targets_json: &str,
        options_json: Option<String>,
    ) -> Result<String, JsError> {
        let targets =
            serde_json::from_str(targets_json).map_err(|error| JsError::new(&error.to_string()))?;
        let report = crate::check_traceability(source, &targets, &options(options_json)?)
            .map_err(|error| JsError::new(&error.to_string()))?;
        serde_json::to_string(&report).map_err(|error| JsError::new(&error.to_string()))
    }

    #[cfg(feature = "wasm")]
    mod document {
        use super::options;
        use crate::fence::FenceModule;
        use crate::{PreviewFormat, Theme, ThemeTokenSource, preview, render};
        use wasm_bindgen::prelude::*;

        /// Render to the same JSON representation as `sorane-render --json`.
        #[wasm_bindgen]
        pub fn render_json(source: &str, options_json: Option<String>) -> Result<String, JsError> {
            let document = render(source, &options(options_json)?)
                .map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&document).map_err(|error| JsError::new(&error.to_string()))
        }

        /// Select the body and its source map without running fence renderers.
        #[wasm_bindgen]
        pub fn select_body_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let body = crate::select_body(source, &options(options_json)?)
                .map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&body).map_err(|error| JsError::new(&error.to_string()))
        }

        /// Analyze document structure without rendering fence payloads.
        #[wasm_bindgen]
        pub fn analyze_json(source: &str, options_json: Option<String>) -> Result<String, JsError> {
            let analysis = crate::analyze(source, &options(options_json)?)
                .map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&analysis).map_err(|error| JsError::new(&error.to_string()))
        }

        /// Lint a Markdown document and return the JSON report.
        #[wasm_bindgen]
        pub fn lint_json(
            source: &str,
            options_json: Option<String>,
            lint_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let lint_options = match lint_options_json {
                Some(json) => {
                    serde_json::from_str(&json).map_err(|error| JsError::new(&error.to_string()))?
                }
                None => crate::LintOptions::default(),
            };
            let report = crate::lint(source, &options(options_json)?, &lint_options)
                .map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&report).map_err(|error| JsError::new(&error.to_string()))
        }

        /// Split the selected document edition into structured chunks as JSON.
        #[wasm_bindgen]
        pub fn chunks_json(
            source: &str,
            options_json: Option<String>,
            chunk_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let chunk_options = match chunk_options_json {
                Some(json) => {
                    serde_json::from_str(&json).map_err(|error| JsError::new(&error.to_string()))?
                }
                None => crate::ChunkOptions::default(),
            };
            let chunks = crate::chunk(source, &options(options_json)?, &chunk_options)
                .map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&chunks).map_err(|error| JsError::new(&error.to_string()))
        }

        /// Export edition-filtered, variable-expanded Markdown.
        #[wasm_bindgen]
        pub fn resolve_markdown(
            source: &str,
            options_json: Option<String>,
            resolve_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let resolve_options = match resolve_options_json {
                Some(json) => {
                    serde_json::from_str(&json).map_err(|error| JsError::new(&error.to_string()))?
                }
                None => crate::ResolveOptions::default(),
            };
            crate::resolve_markdown(source, &options(options_json)?, &resolve_options)
                .map_err(|error| JsError::new(&error.to_string()))
        }

        /// Render a complete standalone HTML5 document with embedded CSS.
        #[wasm_bindgen]
        pub fn render_standalone_html(
            source: &str,
            options_json: Option<String>,
            standalone_options_json: Option<String>,
        ) -> Result<String, JsError> {
            let standalone = parse_standalone_options(standalone_options_json)?;
            crate::render_standalone(source, &options(options_json)?, None, &standalone)
                .map_err(|error| JsError::new(&error.to_string()))
        }

        /// Wrap an already rendered JSON document (e.g. from split Wasm) into standalone HTML5.
        #[wasm_bindgen]
        pub fn wrap_standalone_html(
            document_json: &str,
            theme_css: Option<String>,
            standalone_options_json: Option<String>,
        ) -> Result<String, JsError> {
            #[derive(serde::Deserialize)]
            struct DocView {
                html: String,
                #[serde(default)]
                metadata: Option<MetaView>,
                #[serde(default)]
                headings: Vec<HeadingView>,
            }
            #[derive(serde::Deserialize)]
            struct MetaView {
                #[serde(default)]
                values: std::collections::BTreeMap<String, serde_json::Value>,
            }
            #[derive(serde::Deserialize)]
            struct HeadingView {
                #[serde(default)]
                level: u8,
                #[serde(default)]
                id: String,
                #[serde(default)]
                text: String,
            }

            let doc: DocView = serde_json::from_str(document_json)
                .map_err(|error| JsError::new(&error.to_string()))?;
            let standalone = parse_standalone_options(standalone_options_json)?;
            let metadata = doc.metadata.map(|m| crate::Metadata {
                format: crate::MetadataFormat::Yaml,
                values: m.values,
            });
            let headings: Vec<crate::Heading> = doc
                .headings
                .into_iter()
                .map(|h| crate::Heading {
                    level: h.level,
                    id: h.id,
                    text: h.text,
                })
                .collect();
            Ok(crate::output::standalone_html_parts(
                &doc.html,
                metadata.as_ref(),
                &headings,
                theme_css.as_deref(),
                &standalone,
            ))
        }

        fn parse_standalone_options(
            standalone_options_json: Option<String>,
        ) -> Result<crate::StandaloneOptions, JsError> {
            match standalone_options_json {
                Some(json) => {
                    serde_json::from_str(&json).map_err(|error| JsError::new(&error.to_string()))
                }
                None => Ok(crate::StandaloneOptions::default()),
            }
        }

        /// A validated theme shared by stylesheet generation and lazy fence modules.
        #[wasm_bindgen]
        pub struct CompiledTheme(Theme);

        #[wasm_bindgen]
        impl CompiledTheme {
            #[wasm_bindgen(constructor)]
            pub fn new(
                yaml: &str,
                css_tokens: Option<String>,
                dtcg_tokens: Option<String>,
            ) -> Result<Self, JsError> {
                let source = match (css_tokens.as_deref(), dtcg_tokens.as_deref()) {
                    (Some(_), Some(_)) => {
                        return Err(JsError::new("pass one external token source"));
                    }
                    (Some(css), None) => Some(ThemeTokenSource::Css(css)),
                    (None, Some(dtcg)) => Some(ThemeTokenSource::Dtcg(dtcg)),
                    (None, None) => None,
                };
                Theme::from_yaml_with_tokens(yaml, source)
                    .map(Self)
                    .map_err(|error| JsError::new(&error.to_string()))
            }

            /// Resolved tokens for fence modules, independent of the theme's source format.
            pub fn fence_tokens_json(&self) -> Option<String> {
                let mut colors = serde_json::Map::new();
                let chart = self.0.chart_colors();
                if !chart.is_empty() {
                    colors.insert("chart".into(), serde_json::json!(chart));
                }
                for role in ["surface", "text", "primary", "surface_subtle"] {
                    if let Some(value) = self.0.color(role) {
                        colors.insert(role.into(), serde_json::Value::String(value.to_owned()));
                    }
                }
                (!colors.is_empty()).then(|| serde_json::json!({"colors": colors}).to_string())
            }

            /// Render a document with built-in fences and preserve exact metadata numbers in JSON.
            pub fn render_json(
                &self,
                source: &str,
                options_json: Option<String>,
            ) -> Result<String, JsError> {
                let options = options(options_json)?;
                let document = crate::render_with_theme(source, &options, &self.0)
                    .map_err(|error| JsError::new(&error.to_string()))?;
                serde_json::to_string(&document).map_err(|error| JsError::new(&error.to_string()))
            }

            /// Render a standalone fence with this compiled theme.
            pub fn fence_html(&self, source: &str, info: &str) -> Result<Option<String>, JsError> {
                super::fence_html_impl(source, info, Some(&self.0))
            }

            /// Render with trusted lazy fence results and preserve exact metadata numbers in JSON.
            pub fn render_with_fences_json(
                &self,
                source: &str,
                results_json: &str,
                options_json: Option<String>,
            ) -> Result<String, JsError> {
                let document =
                    document_with_fences(source, results_json, options_json, Some(&self.0))?;
                let result = crate::theme_document(document, &self.0);
                serde_json::to_string(&result).map_err(|error| JsError::new(&error.to_string()))
            }

            /// Render a complete standalone HTML5 document styled with this compiled theme.
            pub fn render_standalone_html(
                &self,
                source: &str,
                options_json: Option<String>,
                standalone_options_json: Option<String>,
            ) -> Result<String, JsError> {
                let standalone = parse_standalone_options(standalone_options_json)?;
                crate::render_standalone(
                    source,
                    &options(options_json)?,
                    Some(&self.0),
                    &standalone,
                )
                .map_err(|error| JsError::new(&error.to_string()))
            }
        }

        /// Collect external renderer requests with their UTF-8 source offsets.
        #[wasm_bindgen]
        pub fn fence_requests_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let requests = crate::render::fence_requests(source, &options(options_json)?)
                .map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&requests).map_err(|error| JsError::new(&error.to_string()))
        }

        /// Collect all fenced blocks (module-backed and plain) for custom JS fence hooks.
        #[wasm_bindgen]
        pub fn all_fence_requests_json(
            source: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let requests = crate::render::all_fence_requests(source, &options(options_json)?)
                .map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&requests).map_err(|error| JsError::new(&error.to_string()))
        }

        /// Compute a deterministic cache key for a fence and optional theme token JSON.
        #[wasm_bindgen]
        pub fn fence_cache_key(
            source: &str,
            info: &str,
            theme_tokens_json: Option<String>,
        ) -> String {
            crate::ext::fence_cache_key_with_tokens(source, info, theme_tokens_json.as_deref())
        }

        /// Render a document with HTML produced by trusted, matching fence modules.
        #[wasm_bindgen]
        pub fn render_with_fences_json(
            source: &str,
            results_json: &str,
            options_json: Option<String>,
        ) -> Result<String, JsError> {
            let document = document_with_fences(source, results_json, options_json, None)?;
            serde_json::to_string(&document).map_err(|error| JsError::new(&error.to_string()))
        }

        fn document_with_fences(
            source: &str,
            results_json: &str,
            options_json: Option<String>,
            theme: Option<&Theme>,
        ) -> Result<crate::Document, JsError> {
            let options = options(options_json)?;
            crate::render_document_with_fence_results_json(source, results_json, &options, theme)
                .map_err(|error| JsError::new(&error))
        }

        /// Identify the lazy-loaded module for a fence, if any.
        #[wasm_bindgen]
        pub fn fence_module(info: &str) -> Option<String> {
            let module = FenceModule::for_info(info)?;
            Some(module.name().to_owned())
        }

        /// Render structured data to the same JSON as `sorane-render --format FORMAT --json`.
        #[wasm_bindgen]
        pub fn preview_json(source: &str, format: &str) -> Result<String, JsError> {
            let format = PreviewFormat::from_name(format)
                .ok_or_else(|| JsError::new(&format!("unknown format {format}")))?;
            let preview =
                preview(source, format).map_err(|error| JsError::new(&error.to_string()))?;
            serde_json::to_string(&preview).map_err(|error| JsError::new(&error.to_string()))
        }
    }

    /// Render a single fence as HTML, or return no result for an unknown language.
    #[wasm_bindgen]
    pub fn fence_html(source: &str, info: &str) -> Result<Option<String>, JsError> {
        fence_html_impl(source, info, None)
    }

    /// Render a fence with the resolved color tokens produced by the core module.
    #[cfg(any(
        feature = "diagrams",
        feature = "plantuml",
        feature = "maps",
        feature = "grammars",
        feature = "canvases",
        feature = "browser-mockups"
    ))]
    #[wasm_bindgen]
    pub fn themed_fence_html(
        source: &str,
        info: &str,
        tokens: &str,
    ) -> Result<Option<String>, JsError> {
        let theme = crate::Theme::from_chart_tokens_json(tokens)
            .map_err(|error| JsError::new(&error.to_string()))?;
        fence_html_impl(source, info, Some(&theme))
    }

    fn fence_html_impl(
        source: &str,
        info: &str,
        theme: Option<&crate::Theme>,
    ) -> Result<Option<String>, JsError> {
        #[cfg(not(feature = "wasm"))]
        let output = crate::fence::render_module_fence(source, info, theme);
        #[cfg(feature = "wasm")]
        let output = match theme {
            Some(theme) => crate::render_fence_with_theme(source, info, theme),
            None => crate::render_fence(source, info),
        };
        output
            .transpose()
            .map_err(|error| JsError::new(&error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_dual_picture_rejects_embedded_src_and_mismatches() {
        assert_eq!(
            merge_dual_picture(
                r#"<img alt='x src="a.png"'>"#,
                r#"<img alt='x src="a.png"'>"#,
            ),
            None
        );
        assert_eq!(
            merge_dual_picture(
                r#"<img class="a" src="light.svg">"#,
                r#"<img class="b" src="dark.svg">"#,
            ),
            None
        );
        assert_eq!(
            merge_dual_picture(
                r#"<img src="light.svg" alt="x">"#,
                r#"<img src='dark.svg' alt="x">"#,
            ),
            None
        );
        assert_eq!(
            merge_dual_picture(
                r#"<img src="light.svg" alt="x">"#,
                r#"<img src="dark.svg" alt='x'>"#,
            ),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src=",dark.svg">"#),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src="dark.svg,">"#),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src="dark, 2x.svg">"#),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src="dark 2x.svg">"#),
            None
        );
        assert_eq!(
            merge_dual_picture(r#"<img src="light.svg">"#, r#"<img src='dark"x.svg'>"#),
            None
        );

        let merged = merge_dual_picture(
            "<img class='diagram' src='light.svg' alt='Chart'>",
            "<img class='diagram' src='dark.svg' alt='Chart'>",
        )
        .expect("matching single-quoted img tags should merge");
        assert!(merged.starts_with("<picture>"));
        assert!(merged.contains("dark.svg"));
        assert!(merged.contains("<img class='diagram' src='light.svg' alt='Chart'>"));

        let data_uri = merge_dual_picture(
            r#"<img src="data:image/svg+xml;base64,AAA">"#,
            r#"<img src="data:image/svg+xml;base64,BBB">"#,
        )
        .expect("data URI with internal comma should merge");
        assert!(data_uri.contains(r#"srcset="data:image/svg+xml;base64,BBB""#));
    }

    #[test]
    fn split_wasm_render_disambiguates_included_fences_and_supports_legacy_keys_and_themes() {
        let mut options = RenderOptions::default();
        options.includes.insert(
            "inc.md".into(),
            "```mermaid\ngraph TD; A-->B\n```\n\n```mermaid\ngraph TD; C-->D\n```\n".into(),
        );
        let source = "{{include:inc.md}}\n\n```prompt\nhello\n```\n";

        let mut keys = Vec::new();
        crate::render::document_with_keys(source, &options, &mut |key, offset, _src, info| {
            if info.starts_with("mermaid") {
                keys.push((key.to_owned(), offset));
                Some(Ok(String::new()))
            } else {
                None
            }
        })
        .expect("key collection should succeed");
        assert_eq!(keys.len(), 2);
        assert!(keys[0].0.starts_with("pos:"));
        assert!(keys[1].0.starts_with("pos:"));
        assert_ne!(keys[0].0, keys[1].0);
        assert_eq!(keys[0].1, keys[1].1);

        let results_json = serde_json::json!({
            keys[0].0.as_str(): "<div id=\"first\">1</div>",
            keys[1].0.as_str(): "<div id=\"second\">2</div>",
        })
        .to_string();
        let theme = Theme::dark();
        let doc =
            render_document_with_fence_results_json(source, &results_json, &options, Some(&theme))
                .expect("keyed split render with theme should succeed");
        assert!(doc.html.contains("<div id=\"first\">1</div>"));
        assert!(doc.html.contains("<div id=\"second\">2</div>"));
        assert!(doc.html.contains("<figure class=\"prompt-preview\">"));

        let legacy_src = "```mermaid\ngraph TD; X-->Y\n```\n";
        let legacy_doc = render_document_with_fence_results_json(
            legacy_src,
            r#"{"0":"<div id=\"legacy\">ok</div>"}"#,
            &RenderOptions::default(),
            None,
        )
        .expect("legacy numeric offset key should remain supported");
        assert!(legacy_doc.html.contains("<div id=\"legacy\">ok</div>"));

        let err_results = serde_json::json!({
            "pos:0": { "error": "mermaid fence: syntax error" }
        })
        .to_string();
        let err_doc = render_document_with_fence_results_json(
            legacy_src,
            &err_results,
            &RenderOptions::default(),
            None,
        )
        .expect("error payload should produce diagnostic rather than failing render");
        assert!(
            err_doc
                .diagnostics
                .iter()
                .any(|d| d.message.as_deref() == Some("mermaid fence: syntax error"))
        );
    }
}
