// SPDX-License-Identifier: MIT OR Apache-2.0

//! Render Markdown with Sorane extensions and YAML or TOML metadata.
//!
//! The renderer consumes a UTF-8 string and returns an HTML fragment. It does
//! not read files, fetch network resources, or execute scripts or commands in
//! fenced blocks (the optional native `typst-preview` feature compiles Typst
//! typesetting expressions in an I/O-disabled world, optionally reading host
//! font files listed in `SORANE_TYPST_FONTS`). See the crate README for the
//! syntax and output contract.

#![forbid(unsafe_code)]

#[cfg(feature = "references")]
mod academic;
mod analysis;
#[cfg(feature = "diagrams")]
mod ascii;
mod assets;
mod bibliography;
#[cfg(feature = "diagrams")]
mod bpmn;
#[cfg(feature = "browser-mockups")]
mod browser;
#[cfg(feature = "calendars")]
mod calendar;
#[cfg(feature = "canvases")]
mod canvas;
#[cfg(any(feature = "diagrams", feature = "plantuml"))]
mod chart;
mod chunk;
mod citations;
mod cjk_emphasis;
mod config;
mod crossrefs;
pub mod dialect;
mod disclosure;
mod document_ir;
mod dual_theme;
mod export;
mod ext;
mod fence;
mod fence_blocks;
#[cfg(any(feature = "grammars", feature = "plantuml"))]
mod grammar;
mod highlight;
mod inline;
mod ir;
pub mod legislation;
mod local_links;
#[cfg(feature = "maps")]
mod map;
mod metadata;
mod myst;
mod notes;
mod patch;
mod preview;
mod publication;
#[cfg(feature = "rdf")]
mod rdf;
mod references;
mod render;
mod schema;
mod sheet;
#[cfg(feature = "spec-core")]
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
pub mod typesetting;
#[cfg(all(feature = "typst-preview", not(target_arch = "wasm32")))]
mod typst_preview;
mod util;
mod visuals;
#[cfg(any(
    test,
    all(
        any(feature = "wasm-fences", feature = "wasm-lite"),
        target_arch = "wasm32"
    )
))]
mod wasm;

use std::{borrow::Cow, collections::BTreeMap};

use serde::{Deserialize, Serialize};

pub use analysis::analyze::{
    AnalyzedFence, AnalyzedFootnote, AnalyzedHeading, AnalyzedImage, AnalyzedLabel, AnalyzedLink,
    AnalyzedTable, AnalyzedTableHeaderCell, DocumentAnalysis, DocumentSourceMap, LabelKind,
    LinkKind, SourceBlock, SourceBlockKind, TextSpan, analyze, source_map,
};
pub use analysis::lint::{
    LintError, LintIssue, LintOptions, LintProfile, LintReport, LintSeverity, LintSummary,
    RuleLevel, lint, lint_rules_markdown, sarif_log,
};
pub use analysis::lint_fix::{AppliedFix, FixReport, fix_lint};
#[cfg(feature = "lsp")]
#[doc(hidden)]
pub use analysis::lint_fix::{
    diagram_alt_edit, duplicate_heading_id_insert_offset, find_inline_link_fragment_range,
    heading_level_skip_edit, image_alt_edit, rfc2119_boilerplate_edit,
};
pub use analysis::lint_workspace::{
    WorkspaceLintFile, WorkspaceLintReport, lint_workspace, lint_workspace_with_known_paths,
};
pub use analysis::policy::{
    PolicyItem, extract_policies_from_fences, format_policies_plain_text, parse_policy_fence,
    parse_policy_refs_fence,
};
pub use analysis::security::{
    CvssScore, CvssSeverity, CvssVersion, FindingSummaryRow, calculate_cvss,
    collect_document_findings, defang_ioc, parse_iso_timestamp_sort_key,
};
pub use analysis::spec_diff::{
    ChangeKind, DiffSeverity, SPEC_DIFF_SCHEMA_VERSION, SpecBlockDiff, SpecDiffReport,
    SpecDiffSummary, SpecEntityDiff, diff_specs, diff_specs_to_markdown,
};
#[cfg(feature = "lsp")]
#[doc(hidden)]
pub use analysis::spec_extract::{
    ENTITY_REF_PREFIXES as LSP_ENTITY_REF_PREFIXES, entity_prefix_for_kind as lsp_entity_prefix,
    scan_document_entities as lsp_scan_document_entities,
    scan_source_entities as lsp_scan_source_entities,
};
pub use analysis::spec_extract::{
    ExtractedEntity, ExtractedFinding, ExtractedSpec, ExtractedSpecsDocument,
    ExtractedSpecsSummary, SPECS_SCHEMA_VERSION, extract_specs,
};
pub use analysis::spec_graph::{
    ImpactReport, RequirementCoverage, SPEC_GRAPH_SCHEMA_VERSION, SpecCoverage, SpecEdge,
    SpecGraph, SpecNode, build_spec_graph, spec_graph_to_mermaid, spec_graph_to_svg,
};
pub use assets::{
    AssetError, AssetResolver, LoadedAssets, is_safe_relative_asset_path, resolve_document_assets,
};
#[cfg(not(target_arch = "wasm32"))]
pub use assets::{FsAssetResolver, discover_project_config};
#[cfg(feature = "diagrams")]
pub use chart::parse_chart_spec;
pub use chunk::{ChunkFootnote, ChunkOptions, DocumentChunk, DocumentChunks, chunk};
pub use config::{ConfigError, ProfileConfig, ProjectConfig};
pub use dialect::{
    DialectTranslation, InputDialect, translate_dialect, translate_dialect_with_options,
};
pub use document_ir::{
    ByteRange, DocumentBlock, DocumentCitationEntry, DocumentCrossRefTarget,
    DocumentDefinitionItem, DocumentFootnote, DocumentHeadingSummary, DocumentInline, DocumentIr,
    DocumentListItem, DocumentTableCell, DocumentTableRow, parse_document,
    parse_document_with_extensions,
};
pub use export::ai::{
    AiMarkdownDocument, AiMarkdownOptions, ClassificationGate, LlmsEntry, LlmsOptions,
    estimate_tokens, export_ai_markdown, generate_llms_full_txt,
    generate_llms_full_txt_from_exported, generate_llms_txt, is_publicly_releasable,
    llms_entry_from_source, strip_internal_and_redacted,
};
pub use export::output::{
    ResolveOptions, StandaloneOptions, WritingMode, build_paged_media_css, render_standalone,
    resolve_markdown, standalone_html_from_document,
};
pub use export::slides::{
    SlideBackgroundImage, SlideCardItem, SlideDeckIr, SlideDirectives, SlideIr, SlideKpiItem,
    SlideLayoutKind, SlideSpan, SlideTimelineItem, SlideVisualBlock, parse_slide_deck,
    parse_slide_deck_with_extensions, split_slides,
};
pub use export::slides_html::{RenderedSlideDeck, SlideDeckHtmlOptions, render_slide_deck_html};
pub use export::standards::{
    StandardsLintIssue, StandardsLintReport, UiSpecCrossCheck, check_ui_spec_cross_references,
    export_xml2rfc_v3, lint_standards,
};
#[cfg(not(target_arch = "wasm32"))]
pub use ext::DiskFenceCache;
pub use ext::{
    FenceCache, FenceContext, FenceRenderer, MemoryFenceCache, RenderExtensions, fence_cache_key,
};
pub use fence::{
    FenceCapabilities, FenceDocumentMode, FenceError, FenceOutputKind, FenceSvg,
    fence_capabilities, fence_catalog_markdown, is_registered_fence_language, render_fence,
    render_fence_svg, render_fence_svg_with_theme, render_fence_with_theme,
};
#[cfg(feature = "lsp")]
#[doc(hidden)]
pub use fence::{FenceSpec, default_alt_text as default_fence_alt, fence_specs, lookup_fence_spec};
pub use fence_blocks::{
    ChartSeriesSpec, ChartSpec, FenceBlock, FenceBlockDocument, FenceCellTone, FenceInline,
    FenceTableAlign, FenceTableCell, parse_svg_dimensions, render_fence_blocks,
    render_fence_blocks_with_theme,
};
pub use schema::{SchemaTarget, json_schema};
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
pub use export::output::{ChapterPublicationMeta, extract_chapter_publication_meta};
pub use export::publication::{
    PrepressConfig, PublicationChapter, PublicationConfig, PublicationEntry, PublicationTocChapter,
    PublicationTocHeading, RenderedChapter, TOC_ENTRY_PLACEHOLDER, build_shared_publication_css,
    extract_toc_headings, find_auto_toc_insert_index, generate_publication_toc_html,
    generate_toc_html, generate_vivliostyle_config, generate_webpub_manifest, is_colophon_chapter,
    is_cover_chapter, render_publication_chapters, resolve_publication_documents,
    should_include_chapter_in_toc,
};
pub use export::spec_suite::{
    MAX_SPEC_SUITE_CHAPTERS, SPEC_SUITE_SCHEMA_VERSION, SpecSuiteAttachment, SpecSuiteChapterSpec,
    SpecSuiteComponent, SpecSuiteManifest,
};
pub use export::typst::{TypstExportOptions, export_typst};
pub use metadata::{Metadata, MetadataError, MetadataFormat, parse_metadata};
pub use preview::{PreviewError, PreviewFormat, StructuredPreview, preview};
pub use publication::{
    Audience, CriticChange, CriticChangeKind, CriticMarkup, EditionContainerMode, ManualProfile,
    SelectedBody, SourceSpan, extract_critic_markup, select_body,
};
#[cfg(feature = "spec-core")]
pub use spec::decision::{
    DECISION_VERIFY_SCHEMA_VERSION, DecisionTableVerification, DecisionTestResult,
    DecisionVerificationReport, verify_decision_tables,
};
#[cfg(feature = "spec-core")]
pub use spec::law::{
    LawXmlFormat, diff_laws_to_amendment, export_law_akoma_ntoso_xml, export_law_egov_xml,
    export_law_xml,
};
#[cfg(feature = "spec-core")]
pub use spec::traceability::{
    ReferenceCheck, ReferenceStatus, RequirementCheck, check_traceability,
};
pub use theme::{Theme, ThemeError, ThemeStylesheet, ThemeTokenSource};

/// Policy for automatically generated heading IDs. Explicit labels take precedence.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum HeadingIds {
    /// Preserve existing Sites fragment identifiers.
    #[default]
    Sites,
    /// Follow the Docs heading and duplicate numbering rules.
    Docs,
}

/// How Markdown footnotes are emitted in rendered HTML.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum FootnoteMode {
    /// Emit numbered superscript links and footnote definitions at their source positions (default).
    #[default]
    Endnotes,
    /// Inline footnote definitions at each reference point as `<span class="footnote" role="doc-footnote">` for CSS Paged Media (`float: footnote`).
    #[serde(alias = "paged", alias = "inline")]
    InlinePaged,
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
    /// Host-supplied CSL XML stylesheets keyed by the style path/identifier in front matter `csl:` or `citation_style:`.
    #[serde(default)]
    pub csl_styles: BTreeMap<String, String>,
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
    /// Emit `data-source-line="<1-based line>"` attributes on block HTML elements mapped to the original Markdown source.
    #[serde(default)]
    pub emit_source_lines: bool,
    /// Controls whether footnotes render as endnotes (default) or inline paged-media footnotes.
    #[serde(default)]
    pub footnotes: FootnoteMode,
    /// Wrap top-level headings in nested `<section class="levelN">` elements and add DPUB-ARIA roles (`doc-toc`, `doc-bibliography`) and `.sorane-xref` classes.
    #[serde(default)]
    pub sectionize: bool,
    /// Allow a strict, XSS-safe subset of raw HTML tags and attributes instead of escaping them as text.
    #[serde(default)]
    pub allow_safe_html: bool,
    /// Controls whether visible edition containers are unwrapped (default) or preserved for authoring pipelines.
    #[serde(default)]
    pub edition_containers: EditionContainerMode,
    /// Render Markdown soft line breaks as hard `<br />` breaks inside paragraphs.
    #[serde(default)]
    pub hard_line_breaks: bool,
    /// Optional transitional input dialect pre-translator applied before canonical soraneMark v2 parsing.
    #[serde(default)]
    pub dialect: InputDialect,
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

    fn checked_standalone_html(
        &self,
        standalone: &StandaloneOptions,
    ) -> Result<String, MetadataError> {
        if let Some(meta) = &self.document.metadata {
            crate::typesetting::Settings::from_metadata(meta).map_err(|message| MetadataError {
                format: meta.format,
                message,
            })?;
        }
        Ok(self.standalone_html(standalone))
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

    fn render_with_resolver(
        &self,
        source: &str,
        force_dual: bool,
        mut resolve: impl FnMut(usize, &str, &str, Option<&Theme>) -> Option<Result<String, FenceError>>,
    ) -> Result<RenderedDocument, MetadataError> {
        match self.theme {
            RendererTheme::None => {
                let document = render::document(
                    source,
                    self.options.as_ref(),
                    &mut |offset, fence_source, info| resolve(offset, fence_source, info, None),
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
                        resolve(offset, fence_source, info, Some(theme))
                    },
                )?;
                let themed = dual_theme::theme_document(document, theme);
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
                        if force_dual || fence::is_builtin_theme_sensitive(info) {
                            dual_theme::combine_dual_fence(
                                resolve(offset, fence_source, info, Some(light)),
                                resolve(offset, fence_source, info, Some(dark)),
                            )
                        } else {
                            resolve(offset, fence_source, info, None)
                        }
                    },
                )?;
                let themed = dual_theme::dual_theme_document(document, light, dark);
                Ok(RenderedDocument {
                    document: themed.document,
                    stylesheet: Some(themed.stylesheet),
                })
            }
        }
    }

    /// Render a Markdown document using built-in fence renderers.
    pub fn render(&self, source: &str) -> Result<RenderedDocument, MetadataError> {
        self.render_with_resolver(source, false, |_, fence_source, info, theme| match theme {
            Some(theme) => render_fence_with_theme(fence_source, info, theme),
            None => render_fence(fence_source, info),
        })
    }

    /// Render a Markdown document using host-supplied custom fence renderers and/or cache.
    pub fn render_with_extensions(
        &self,
        source: &str,
        extensions: &mut RenderExtensions<'_>,
    ) -> Result<RenderedDocument, MetadataError> {
        let force_dual = extensions.has_custom_renderers();
        self.render_with_resolver(source, force_dual, |offset, fence_source, info, theme| {
            extensions.resolve(offset, fence_source, info, theme)
        })
    }

    /// Render a complete standalone printable HTML5 page.
    pub fn render_standalone(
        &self,
        source: &str,
        standalone: &StandaloneOptions,
    ) -> Result<String, MetadataError> {
        self.render(source)?.checked_standalone_html(standalone)
    }

    /// Render standalone printable HTML5 using host-supplied custom fence renderers and/or cache.
    pub fn render_standalone_with_extensions(
        &self,
        source: &str,
        standalone: &StandaloneOptions,
        extensions: &mut RenderExtensions<'_>,
    ) -> Result<String, MetadataError> {
        self.render_with_extensions(source, extensions)?
            .checked_standalone_html(standalone)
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
