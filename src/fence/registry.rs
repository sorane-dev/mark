// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(any(test, feature = "lsp"))]
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::PreviewFormat;

use super::{FenceModule, attribute};

#[cfg(any(test, feature = "lsp"))]
mod attrs;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum InputLimit {
    Default,
    Map,
    CycloneDx,
    LargeSpec,
    StructuredPreview,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum FenceTarget {
    Module(FenceModule),
    Core,
    StructuredPreview(PreviewFormat),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum FenceDispatch {
    Direct(FenceTarget),
    PreviewOnly(FenceTarget),
    DiagramOnly(FenceModule),
    DirectOrDiagram {
        default: FenceTarget,
    },
    DirectOrPreview {
        default: FenceModule,
        preview: FenceModule,
    },
    PreviewOrDiagram {
        preview: PreviewFormat,
    },
}

impl FenceDispatch {
    pub(super) fn resolve(self, attrs: &str) -> Option<FenceTarget> {
        let first_attr = attrs.split_whitespace().next();
        match self {
            Self::Direct(target) => Some(target),
            Self::PreviewOnly(target) => (first_attr == Some("preview")).then_some(target),
            Self::DiagramOnly(module) => {
                (first_attr == Some("diagram")).then_some(FenceTarget::Module(module))
            }
            Self::DirectOrDiagram { default } => Some(if first_attr == Some("diagram") {
                FenceTarget::Module(FenceModule::Diagrams)
            } else {
                default
            }),
            Self::DirectOrPreview { default, preview } => {
                Some(FenceTarget::Module(if first_attr == Some("preview") {
                    preview
                } else {
                    default
                }))
            }
            Self::PreviewOrDiagram { preview } => match first_attr {
                Some("diagram") => Some(FenceTarget::Module(FenceModule::Diagrams)),
                Some("preview") => Some(FenceTarget::StructuredPreview(preview)),
                _ => None,
            },
        }
    }

    pub(super) const fn uses_module(self, module: FenceModule) -> bool {
        match self {
            Self::Direct(FenceTarget::Module(m)) | Self::PreviewOnly(FenceTarget::Module(m)) => {
                (m as u8) == (module as u8)
            }
            _ => false,
        }
    }

    pub(super) const fn requires_preview(self) -> bool {
        matches!(
            self,
            Self::PreviewOnly(_) | Self::DirectOrPreview { .. } | Self::PreviewOrDiagram { .. }
        )
    }

    pub(super) const fn supports_diagram(self) -> bool {
        matches!(
            self,
            Self::DiagramOnly(_) | Self::DirectOrDiagram { .. } | Self::PreviewOrDiagram { .. }
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum VisualRule {
    ModuleDefault,
    UnlessTableAttr,
    UnlessNonSvgLayout,
    SpecDiagramLayout,
    CoreSvg,
    CoreHtmlOnly,
}

#[cfg(any(test, feature = "lsp"))]
pub(super) struct LspFenceDoc {
    pub(super) summary: &'static str,
    pub(super) alias_summaries: &'static [(&'static str, &'static str)],
    pub(super) attributes: &'static [(&'static str, &'static str)],
}

pub(super) struct FenceEntry {
    pub(super) canonical: &'static str,
    pub(super) aliases: &'static [&'static str],
    pub(super) dispatch: FenceDispatch,
    pub(super) input_limit: InputLimit,
    pub(super) visual: VisualRule,
    pub(super) default_alt: Option<&'static str>,
    #[cfg(any(test, feature = "spec-core"))]
    pub(super) catalog_title: Option<&'static str>,
    #[cfg(any(test, feature = "lsp"))]
    pub(super) lsp: Option<LspFenceDoc>,
}

#[derive(Clone, Copy)]
pub(super) struct ResolvedFence {
    pub(super) entry: &'static FenceEntry,
    pub(super) target: FenceTarget,
}

impl ResolvedFence {
    #[cfg(any(test, all(feature = "wasm-fences", target_arch = "wasm32")))]
    pub(super) const fn module(self) -> Option<FenceModule> {
        match self.target {
            FenceTarget::Module(module) => Some(module),
            FenceTarget::Core | FenceTarget::StructuredPreview(_) => None,
        }
    }

    pub(super) const fn structured_preview_format(self) -> Option<PreviewFormat> {
        match self.target {
            FenceTarget::StructuredPreview(format) => Some(format),
            FenceTarget::Module(_) | FenceTarget::Core => None,
        }
    }

    pub(super) const fn input_limit(self) -> InputLimit {
        match self.target {
            FenceTarget::StructuredPreview(_) => InputLimit::StructuredPreview,
            FenceTarget::Module(FenceModule::Maps) => InputLimit::Map,
            FenceTarget::Module(_) | FenceTarget::Core => self.entry.input_limit,
        }
    }

    pub(super) fn is_theme_sensitive(self, attrs: &str) -> bool {
        match self.target {
            FenceTarget::Module(
                FenceModule::Diagrams
                | FenceModule::Plantuml
                | FenceModule::Maps
                | FenceModule::BrowserMockups
                | FenceModule::Canvases
                | FenceModule::Grammars,
            ) => true,
            FenceTarget::Module(FenceModule::Specifications) => {
                self.entry.visual == VisualRule::SpecDiagramLayout
                    && matches!(
                        attribute(attrs, "layout").as_deref(),
                        Some("diagram" | "svg")
                    )
            }
            _ => false,
        }
    }

    pub(super) fn is_enabled(self) -> bool {
        match self.target {
            FenceTarget::Module(module) => module.is_enabled(),
            FenceTarget::Core if self.entry.canonical == "typst" => {
                cfg!(all(feature = "typst-preview", not(target_arch = "wasm32")))
            }
            FenceTarget::Core | FenceTarget::StructuredPreview(_) => true,
        }
    }

    fn visual_kind(self, attrs: &str, svg_only: bool) -> bool {
        match self.target {
            FenceTarget::Module(module) => match module {
                FenceModule::Diagrams => match self.entry.visual {
                    VisualRule::UnlessTableAttr => attribute(attrs, "table").is_none(),
                    VisualRule::UnlessNonSvgLayout => !matches!(
                        attribute(attrs, "layout").as_deref(),
                        Some("table" | "tree" | "source")
                    ),
                    _ => true,
                },
                FenceModule::Plantuml | FenceModule::Maps => true,
                FenceModule::BrowserMockups => !svg_only,
                FenceModule::Canvases => !matches!(
                    attribute(attrs, "layout").as_deref(),
                    Some("table" | "tree" | "source")
                ),
                FenceModule::Grammars => attribute(attrs, "layout").as_deref() != Some("source"),
                FenceModule::Specifications => match self.entry.visual {
                    VisualRule::SpecDiagramLayout => matches!(
                        attribute(attrs, "layout").as_deref(),
                        Some("diagram" | "svg")
                    ),
                    _ => false,
                },
                _ => false,
            },
            FenceTarget::Core => match self.entry.visual {
                VisualRule::CoreSvg => true,
                VisualRule::CoreHtmlOnly => !svg_only,
                _ => false,
            },
            FenceTarget::StructuredPreview(_) => false,
        }
    }

    pub(super) fn is_visual(self, attrs: &str) -> bool {
        self.visual_kind(attrs, false)
    }

    pub(super) fn produces_svg(self, attrs: &str) -> bool {
        self.visual_kind(attrs, true)
    }
}

/// Metadata describing a built-in fenced block language for editor and LSP tooling.
#[cfg(any(test, feature = "lsp"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenceSpec {
    pub language: &'static str,
    pub canonical: &'static str,
    pub requires_preview: bool,
    pub summary: Cow<'static, str>,
    pub attributes: &'static [(&'static str, &'static str)],
}

/// Return metadata specifications for all editor/LSP-recognized fenced block languages.
#[cfg(any(test, feature = "lsp"))]
pub fn fence_specs() -> &'static [FenceSpec] {
    static SPECS: OnceLock<Vec<FenceSpec>> = OnceLock::new();
    SPECS.get_or_init(|| {
        let mut specs = Vec::with_capacity(187);
        for entry in all_entries() {
            let Some(doc) = &entry.lsp else {
                continue;
            };
            let requires_preview = entry.dispatch.requires_preview();
            specs.push(FenceSpec {
                language: entry.canonical,
                canonical: entry.canonical,
                requires_preview,
                summary: Cow::Borrowed(doc.summary),
                attributes: doc.attributes,
            });
            for &alias in entry.aliases {
                let summary = doc
                    .alias_summaries
                    .iter()
                    .find(|&&(name, _)| name == alias)
                    .map(|&(_, text)| Cow::Borrowed(text))
                    .unwrap_or_else(|| {
                        Cow::Owned(format!("Alias for `{}` — {}", entry.canonical, doc.summary))
                    });
                specs.push(FenceSpec {
                    language: alias,
                    canonical: entry.canonical,
                    requires_preview,
                    summary,
                    attributes: doc.attributes,
                });
            }
        }
        specs
    })
}

/// Output representation class produced by a resolved built-in fence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FenceOutputKind {
    /// Standalone vector SVG output (`render_fence_svg` / `<svg>`).
    Svg,
    /// Raster or HTML-mockup visual output (e.g. `browser`, `typst`).
    RasterImage,
    /// Structured HTML blocks/tables convertible to native DOCX/PPTX blocks.
    StructuredBlocks,
}

/// Preferred document representation mode for host converters such as DOCX/PPTX.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum FenceDocumentMode {
    /// Emit raw source as a formatted code block (e.g. `prompt`, `vtt`, `srt`, `typst`, or `layout=source`).
    SourceCode,
    /// Convert rendered blocks/tables/lists into native document elements.
    StructuredBlocks,
    /// Embed visual output (SVG diagram, map, chart fallback, or mockup).
    Visual,
}

/// Capability descriptor for a built-in or extension fence resolved from its info string.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FenceCapabilities {
    /// Canonical fence language name.
    pub canonical: std::borrow::Cow<'static, str>,
    /// Optional lazy/feature module backing this fence.
    pub module: Option<std::borrow::Cow<'static, str>>,
    /// Primary output representation kind for the given info string.
    pub output_kind: FenceOutputKind,
    /// Preferred document output mode for host exporters (DOCX/PPTX/etc.).
    pub preferred_document_mode: FenceDocumentMode,
    /// Whether the fence emits visual content (SVG, image, or mockup).
    pub is_visual: bool,
    /// Whether the fence emits standalone SVG via `render_fence_svg`.
    pub produces_svg: bool,
    /// Whether rendered output varies with active light/dark theme tokens.
    pub is_theme_sensitive: bool,
    /// Whether the backing feature flag is enabled in the current build.
    pub is_enabled: bool,
    /// Whether this language requires `preview` to render as a rich block.
    pub requires_preview: bool,
    /// Whether this language supports `diagram` mode to render as an SVG diagram.
    pub supports_diagram: bool,
    /// Whether this fence recognizes the `layout=` attribute (`table`, `svg`, `diagram`, `markdown`, `source`, etc.).
    pub supports_layout_attr: bool,
    /// Whether this fence recognizes the `table=` attribute (e.g. `table=true` alongside diagram/SVG).
    pub supports_table_attr: bool,
    /// Whether this descriptor comes from a host [`crate::FenceRenderer`] extension.
    pub is_extension: bool,
    /// Default accessible alt text when configured.
    pub default_alt: Option<std::borrow::Cow<'static, str>>,
}

impl FenceCapabilities {
    /// Build a default capability descriptor for a custom [`crate::FenceRenderer`] extension fence.
    pub fn extension(
        canonical: impl Into<std::borrow::Cow<'static, str>>,
        output_kind: FenceOutputKind,
    ) -> Self {
        let (preferred_document_mode, is_visual, produces_svg) = match output_kind {
            FenceOutputKind::Svg => (FenceDocumentMode::Visual, true, true),
            FenceOutputKind::RasterImage => (FenceDocumentMode::Visual, true, false),
            FenceOutputKind::StructuredBlocks => {
                (FenceDocumentMode::StructuredBlocks, false, false)
            }
        };
        Self {
            canonical: canonical.into(),
            module: None,
            output_kind,
            preferred_document_mode,
            is_visual,
            produces_svg,
            is_theme_sensitive: false,
            is_enabled: true,
            requires_preview: false,
            supports_diagram: false,
            supports_layout_attr: false,
            supports_table_attr: false,
            is_extension: true,
            default_alt: None,
        }
    }
}

/// Resolve runtime capabilities for a fence info string (e.g. `"arazzo preview layout=diagram"`).
///
/// Returns `None` for plain code fences or languages requiring `preview` / `diagram` when omitted.
pub fn fence_capabilities(info: &str) -> Option<FenceCapabilities> {
    let (language, attrs) = super::fence_info(info)?;
    let lang = language.to_ascii_lowercase();
    let resolved = resolve(&lang, attrs)?;
    let is_visual = resolved.is_visual(attrs);
    let produces_svg = resolved.produces_svg(attrs);
    let output_kind = if produces_svg {
        FenceOutputKind::Svg
    } else if is_visual {
        FenceOutputKind::RasterImage
    } else {
        FenceOutputKind::StructuredBlocks
    };
    let preferred_document_mode = if attribute(attrs, "layout").as_deref() == Some("source")
        || matches!(resolved.entry.canonical, "prompt" | "vtt" | "srt" | "typst")
    {
        FenceDocumentMode::SourceCode
    } else if is_visual {
        FenceDocumentMode::Visual
    } else {
        FenceDocumentMode::StructuredBlocks
    };
    let supports_table_attr = matches!(
        resolved.entry.visual,
        VisualRule::UnlessTableAttr | VisualRule::SpecDiagramLayout
    );
    let supports_layout_attr = matches!(
        resolved.entry.visual,
        VisualRule::UnlessNonSvgLayout | VisualRule::SpecDiagramLayout
    ) || matches!(
        resolved.target,
        FenceTarget::Module(
            FenceModule::Specifications
                | FenceModule::Canvases
                | FenceModule::Grammars
                | FenceModule::Calendars
        )
    );
    let module = match resolved.target {
        FenceTarget::Module(m) => Some(std::borrow::Cow::Borrowed(m.name())),
        FenceTarget::Core | FenceTarget::StructuredPreview(_) => None,
    };
    Some(FenceCapabilities {
        canonical: std::borrow::Cow::Borrowed(resolved.entry.canonical),
        module,
        output_kind,
        preferred_document_mode,
        is_visual,
        produces_svg,
        is_theme_sensitive: resolved.is_theme_sensitive(attrs),
        is_enabled: resolved.is_enabled(),
        requires_preview: resolved.entry.dispatch.requires_preview(),
        supports_diagram: resolved.entry.dispatch.supports_diagram()
            || resolved.entry.visual == VisualRule::SpecDiagramLayout,
        supports_layout_attr,
        supports_table_attr,
        is_extension: false,
        default_alt: resolved.entry.default_alt.map(std::borrow::Cow::Borrowed),
    })
}

/// Returns `true` if `language` matches any canonical built-in fence name or alias (case-insensitive).
pub fn is_registered_fence_language(language: &str) -> bool {
    let trimmed = language.trim();
    if trimmed.is_empty() {
        return false;
    }
    lookup(&trimmed.to_ascii_lowercase()).is_some()
}

/// Look up editor/LSP metadata for a built-in fence language (case-insensitive).
#[cfg(any(test, feature = "lsp"))]
pub fn lookup_fence_spec(language: &str) -> Option<&'static FenceSpec> {
    fence_specs()
        .iter()
        .find(|spec| spec.language.eq_ignore_ascii_case(language))
}

pub(super) fn lookup(language: &str) -> Option<&'static FenceEntry> {
    static INDEX: OnceLock<HashMap<&'static str, &'static FenceEntry>> = OnceLock::new();
    INDEX
        .get_or_init(|| {
            let total: usize = REGISTRY_GROUPS.iter().map(|group| group.len()).sum();
            let mut map = HashMap::with_capacity(total * 2);
            for entry in all_entries() {
                map.insert(entry.canonical, entry);
                for &alias in entry.aliases {
                    map.insert(alias, entry);
                }
            }
            map
        })
        .get(language)
        .copied()
}

pub(super) fn resolve(language: &str, attrs: &str) -> Option<ResolvedFence> {
    lookup(language).and_then(|entry| {
        entry
            .dispatch
            .resolve(attrs)
            .map(|target| ResolvedFence { entry, target })
    })
}

#[cfg(any(test, feature = "spec-core"))]
pub(crate) fn catalog_title(language: &str) -> Option<&'static str> {
    lookup(language).and_then(|entry| entry.catalog_title)
}

#[cfg(feature = "spec-core")]
pub(crate) fn is_registered(language: &str, attrs: &str) -> bool {
    resolve(language, attrs).is_some()
}

/// Return the default accessible alt text for a built-in diagram or SVG fence language.
pub fn default_alt_text(language: &str) -> String {
    if language == "gpx-profile" {
        return "GPX elevation profile".into();
    }
    lookup(language)
        .and_then(|entry| entry.default_alt)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{language} diagram"))
}

pub(super) fn is_map_language(language: &str) -> bool {
    language == "gpx-profile"
        || lookup(language).is_some_and(|entry| entry.dispatch.uses_module(FenceModule::Maps))
}

macro_rules! fence_entry {
    (
        canonical: $canonical:expr,
        aliases: $aliases:expr,
        dispatch: $dispatch:expr,
        limit: $limit:expr,
        visual: $visual:expr,
        alt: $alt:expr,
        catalog: $catalog:expr,
        lsp: $lsp:expr $(,)?
    ) => {
        FenceEntry {
            canonical: $canonical,
            aliases: $aliases,
            dispatch: $dispatch,
            input_limit: $limit,
            visual: $visual,
            default_alt: $alt,
            #[cfg(any(test, feature = "spec-core"))]
            catalog_title: $catalog,
            #[cfg(any(test, feature = "lsp"))]
            lsp: $lsp,
        }
    };
}

macro_rules! catalog_entry {
    ($canonical:expr, $aliases:expr, $title:expr, $summary:expr, $attrs:expr $(,)?) => {
        fence_entry!(
            canonical: $canonical,
            aliases: $aliases,
            dispatch: FenceDispatch::Direct(FenceTarget::Module(FenceModule::Specifications)),
            limit: InputLimit::Default,
            visual: VisualRule::ModuleDefault,
            alt: None,
            catalog: Some($title),
            lsp: Some(LspFenceDoc {
                summary: $summary,
                alias_summaries: &[],
                attributes: $attrs,
            }),
        )
    };
}

#[cfg(any(test, feature = "lsp"))]
macro_rules! lsp_doc {
    ($summary:expr, $attrs:expr) => {
        Some(LspFenceDoc {
            summary: $summary,
            alias_summaries: &[],
            attributes: $attrs,
        })
    };
    ($summary:expr, $alias_summaries:expr, $attrs:expr) => {
        Some(LspFenceDoc {
            summary: $summary,
            alias_summaries: $alias_summaries,
            attributes: $attrs,
        })
    };
}

const D_DIAG: FenceDispatch = FenceDispatch::Direct(FenceTarget::Module(FenceModule::Diagrams));
const D_SPEC: FenceDispatch =
    FenceDispatch::Direct(FenceTarget::Module(FenceModule::Specifications));
const P_SPEC: FenceDispatch =
    FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Specifications));
const D_CORE: FenceDispatch = FenceDispatch::Direct(FenceTarget::Core);

mod catalog;
mod core;
mod diagrams;
mod modules;
mod specs;

const REGISTRY_GROUPS: &[&[FenceEntry]] = &[
    diagrams::ENTRIES,
    modules::ENTRIES,
    specs::ENTRIES,
    catalog::ENTRIES,
    core::ENTRIES,
];

fn all_entries() -> impl Iterator<Item = &'static FenceEntry> {
    REGISTRY_GROUPS.iter().copied().flatten()
}

/// Render a deterministic Markdown catalog table of every canonical fenced block
/// registered in `sorane-mark`, including aliases, activation mode, and target module.
pub fn fence_catalog_markdown() -> String {
    use std::fmt::Write as _;

    let mut entries: Vec<&'static FenceEntry> = all_entries().collect();
    entries.sort_by_key(|e| e.canonical);
    let canonical_count = entries.len();
    let total_names: usize = entries.iter().map(|e| 1 + e.aliases.len()).sum();

    let mut out = String::new();
    let _ = writeln!(out, "## Supported Fenced Blocks\n");
    let _ = writeln!(out, "- Canonical fence entries: **{canonical_count}**");
    let _ = writeln!(
        out,
        "- Total recognized language names (including aliases): **{total_names}**\n"
    );
    out.push_str("| Canonical | Aliases | Activation | Module |\n");
    out.push_str("| --- | --- | --- | --- |\n");
    for entry in entries {
        let aliases = if entry.aliases.is_empty() {
            "—".to_owned()
        } else {
            entry
                .aliases
                .iter()
                .map(|a| format!("`{a}`"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let (activation, module) = match entry.dispatch {
            FenceDispatch::Direct(target) => ("direct", target_label(target)),
            FenceDispatch::PreviewOnly(target) => ("`preview` required", target_label(target)),
            FenceDispatch::DiagramOnly(m) => ("`diagram` required", m.name()),
            FenceDispatch::DirectOrDiagram { default } => {
                ("direct / `diagram`", target_label(default))
            }
            FenceDispatch::DirectOrPreview { default, .. } => {
                ("direct / `preview`", default.name())
            }
            FenceDispatch::PreviewOrDiagram { .. } => ("`preview` / `diagram`", "core / diagrams"),
        };
        let _ = writeln!(
            out,
            "| `{}` | {} | {} | `{}` |",
            entry.canonical, aliases, activation, module
        );
    }
    out
}

fn target_label(target: FenceTarget) -> &'static str {
    match target {
        FenceTarget::Core | FenceTarget::StructuredPreview(_) => "core",
        FenceTarget::Module(m) => m.name(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn registry_has_no_duplicate_names_and_is_lowercase() {
        let mut seen = HashSet::new();
        for entry in all_entries() {
            for &name in std::iter::once(&entry.canonical).chain(entry.aliases.iter()) {
                assert_eq!(name, name.to_ascii_lowercase(), "not lowercase: {name}");
                assert!(seen.insert(name), "duplicate fence language: {name}");
            }
        }
        let total: usize = REGISTRY_GROUPS.iter().map(|group| group.len()).sum();
        assert_eq!(total, 168);
        assert_eq!(seen.len(), 237);
    }

    #[test]
    fn lsp_specs_cover_expected_entries() {
        let specs = fence_specs();
        assert_eq!(specs.len(), 234);
        let mut seen = HashSet::new();
        for spec in specs {
            assert!(
                seen.insert(spec.language),
                "duplicate spec: {}",
                spec.language
            );
            let entry = lookup(spec.language).expect("spec must exist in registry");
            assert_eq!(spec.canonical, entry.canonical);
            assert_eq!(spec.requires_preview, entry.dispatch.requires_preview());
        }
        for omitted in ["markdown", "md", crate::bibliography::LEGACY] {
            assert!(
                lookup(omitted).is_some(),
                "missing omitted entry: {omitted}"
            );
            assert!(
                lookup_fence_spec(omitted).is_none(),
                "omitted entry leaked to lsp specs: {omitted}"
            );
        }
    }

    #[test]
    fn structured_preview_formats_match_registry() {
        for (lang, expect_format, direct) in [
            ("csv", PreviewFormat::Csv, true),
            ("tsv", PreviewFormat::Tsv, true),
            ("tab", PreviewFormat::Tsv, true),
            ("json", PreviewFormat::Json, false),
            ("jsonl", PreviewFormat::Jsonl, false),
            ("ndjson", PreviewFormat::Jsonl, false),
            ("yaml", PreviewFormat::Yaml, false),
            ("yml", PreviewFormat::Yaml, false),
            ("toml", PreviewFormat::Toml, false),
            ("xml", PreviewFormat::Xml, false),
        ] {
            assert_eq!(PreviewFormat::from_name(lang), Some(expect_format));
            assert_eq!(
                resolve(lang, "preview").and_then(ResolvedFence::structured_preview_format),
                Some(expect_format),
                "preview failed for {lang}"
            );
            let bare = resolve(lang, "").and_then(ResolvedFence::structured_preview_format);
            assert_eq!(bare.is_some(), direct, "bare failed for {lang}");
        }
    }

    #[test]
    fn dual_mode_visual_limit_catalog_and_alt_invariants() {
        assert_eq!(
            resolve("graphql", "").and_then(ResolvedFence::module),
            Some(FenceModule::Diagrams)
        );
        assert_eq!(
            resolve("graphql", "preview").and_then(ResolvedFence::module),
            Some(FenceModule::Specifications)
        );
        for lang in ["sql-ddl", "openapi", "json-schema"] {
            assert_eq!(
                resolve(lang, "").and_then(ResolvedFence::module),
                Some(FenceModule::Specifications)
            );
            assert_eq!(
                resolve(lang, "diagram").and_then(ResolvedFence::module),
                Some(FenceModule::Diagrams)
            );
        }
        assert!(resolve("json", "").is_none());
        assert_eq!(
            resolve("json", "diagram").and_then(ResolvedFence::module),
            Some(FenceModule::Diagrams)
        );
        assert_eq!(
            resolve("json", "preview").and_then(ResolvedFence::structured_preview_format),
            Some(PreviewFormat::Json)
        );
        for lang in ["markdown", "md"] {
            assert!(resolve(lang, "").is_none());
            assert_eq!(
                resolve(lang, "diagram").and_then(ResolvedFence::module),
                Some(FenceModule::Diagrams)
            );
        }

        assert_eq!(
            resolve("geojson", "").map(ResolvedFence::input_limit),
            Some(InputLimit::Map)
        );
        assert_eq!(
            resolve("cyclonedx", "preview").map(ResolvedFence::input_limit),
            Some(InputLimit::CycloneDx)
        );
        assert_eq!(
            resolve("sarif", "preview").map(ResolvedFence::input_limit),
            Some(InputLimit::LargeSpec)
        );

        let dbml_img = resolve("dbml", "").unwrap();
        assert!(dbml_img.is_visual("") && dbml_img.produces_svg(""));
        assert!(!dbml_img.is_visual("table=users") && !dbml_img.produces_svg("table=users"));

        let trace = resolve("otel-trace", "preview").unwrap();
        assert!(trace.is_visual("preview") && trace.produces_svg("preview"));
        assert!(!trace.is_visual("preview layout=table"));

        let canvas = resolve("jsoncanvas", "").unwrap();
        assert!(canvas.is_visual("") && canvas.produces_svg(""));
        assert!(!canvas.is_visual("layout=tree"));

        let abnf = resolve("abnf", "preview").unwrap();
        assert!(abnf.is_visual("preview") && abnf.produces_svg("preview"));
        assert!(!abnf.is_visual("preview layout=source"));

        let browser = resolve("browser", "").unwrap();
        assert!(browser.is_visual("") && !browser.produces_svg(""));

        let typst = resolve("typst", "preview").unwrap();
        assert!(typst.is_visual("preview") && !typst.produces_svg("preview"));

        for svg_core in ["qr", "qrcode", "svg"] {
            let resolved = resolve(svg_core, "").unwrap();
            assert!(resolved.is_visual("") && resolved.produces_svg(""));
        }

        assert_eq!(catalog_title("ics"), Some("Conformance"));
        assert_eq!(catalog_title("gantt"), Some("Roadmap"));
        assert_eq!(catalog_title("asyncapi"), Some("AsyncAPI"));
        assert_eq!(default_alt_text("svg"), "svg diagram");
        assert_eq!(default_alt_text("qrcode"), "QR code");
        assert_eq!(default_alt_text("gpx-profile"), "GPX elevation profile");
        assert!(resolve("mermaid", "").unwrap().is_theme_sensitive(""));
        assert!(
            !resolve("sarif", "preview")
                .unwrap()
                .is_theme_sensitive("preview")
        );

        let arazzo_tbl = resolve("arazzo", "preview").unwrap();
        assert!(
            !arazzo_tbl.is_visual("preview")
                && !arazzo_tbl.produces_svg("preview")
                && !arazzo_tbl.is_theme_sensitive("preview")
        );
        let arazzo_diag = resolve("arazzo", "preview layout=diagram").unwrap();
        assert!(
            arazzo_diag.is_visual("preview layout=diagram")
                && arazzo_diag.produces_svg("preview layout=diagram")
                && arazzo_diag.is_theme_sensitive("preview layout=diagram")
        );
    }
}
