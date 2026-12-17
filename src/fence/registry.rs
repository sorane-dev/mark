// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(any(test, feature = "lsp"))]
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::PreviewFormat;

use super::{FenceModule, attribute};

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

    #[cfg(any(test, feature = "lsp"))]
    pub(super) const fn lsp_requires_preview(self) -> bool {
        matches!(
            self,
            Self::PreviewOnly(_) | Self::DirectOrPreview { .. } | Self::PreviewOrDiagram { .. }
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum VisualRule {
    ModuleDefault,
    UnlessTableAttr,
    UnlessNonSvgLayout,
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
    #[cfg(any(test, feature = "specifications"))]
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

    pub(super) const fn is_theme_sensitive(self) -> bool {
        matches!(
            self.target,
            FenceTarget::Module(
                FenceModule::Diagrams
                    | FenceModule::Plantuml
                    | FenceModule::Maps
                    | FenceModule::BrowserMockups
                    | FenceModule::Canvases
                    | FenceModule::Grammars
            )
        )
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
        let mut specs = Vec::with_capacity(166);
        for entry in FENCE_REGISTRY {
            let Some(doc) = &entry.lsp else {
                continue;
            };
            let requires_preview = entry.dispatch.lsp_requires_preview();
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
            let mut map = HashMap::with_capacity(FENCE_REGISTRY.len() * 2);
            for entry in FENCE_REGISTRY {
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

#[cfg(any(test, feature = "specifications"))]
pub(crate) fn catalog_title(language: &str) -> Option<&'static str> {
    lookup(language).and_then(|entry| entry.catalog_title)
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

#[cfg(any(test, feature = "lsp"))]
const ATTRS_CATALOG: &[(&str, &str)] = &[
    ("title=\"\"", "Custom title"),
    ("source=full", "Include collapsible original YAML"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_DIAGRAM_TEXT: &[(&str, &str)] = &[
    ("title=\"\"", "Custom figure caption"),
    ("source=full", "Include collapsible original text"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_DIAGRAM_JSON: &[(&str, &str)] = &[
    ("title=\"\"", "Custom figure caption"),
    ("source=full", "Include collapsible original JSON"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_DIAGRAM_SOURCE: &[(&str, &str)] = &[
    ("title=\"\"", "Custom figure caption"),
    ("source=full", "Include collapsible original source"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_DIAGRAM_YAML_ALT: &[(&str, &str)] = &[
    ("title=\"\"", "Custom figure caption"),
    ("alt=\"\"", "Accessible alt text"),
    ("source=full", "Include collapsible original YAML"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_DIAGRAM_ALT_CAPTION: &[(&str, &str)] = &[
    ("alt=\"\"", "Accessible alt text"),
    ("caption=\"\"", "Figure caption"),
    ("source=full", "Include collapsible original source"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_SHEET: &[(&str, &str)] = &[
    ("title=\"\"", "Custom sheet title"),
    ("caption=\"\"", "Sheet caption"),
    ("alt=\"\"", "Accessible alt text"),
    ("source=full", "Include collapsible original YAML"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_ERA_TIMELINE: &[(&str, &str)] = &[
    ("title=\"\"", "Custom timeline title"),
    ("alt=\"\"", "Accessible alt text"),
    ("source=full", "Include collapsible original YAML"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_BIB: &[(&str, &str)] = &[("title=\"\"", "Custom bibliography caption")];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_LINK: &[(&str, &str)] = &[("title=\"\"", "Override card title")];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_METRICS: &[(&str, &str)] = &[
    ("metric=", "Filter by metric family name"),
    ("type=", "Filter by metric type"),
    ("layout=table", "Render metrics table (default)"),
    ("layout=tree", "Render collapsible metrics tree"),
    (
        "source=full",
        "Include collapsible original exposition text",
    ),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_RDF: &[(&str, &str)] = &[
    ("layout=table", "Render triples table (default)"),
    ("layout=tree", "Render collapsible resource tree"),
    ("source=full", "Include collapsible original Turtle"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_SPEC_TABLE_TITLE: &[(&str, &str)] = &[
    ("layout=table", "Render specification table"),
    ("title=\"\"", "Custom title"),
    ("source=full", "Include collapsible original YAML"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_BROWSER: &[(&str, &str)] = &[
    ("width=", "Mockup viewport width in CSS px"),
    ("url=\"\"", "Displayed address bar URL"),
    ("title=\"\"", "Custom figure caption"),
    ("source=full", "Include collapsible original source"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_YAML_PREVIEW: &[(&str, &str)] = &[
    ("layout=table", "Render structured preview table"),
    ("layout=tree", "Render collapsible tree view"),
    ("layout=source", "Show original YAML"),
    ("title=\"\"", "Custom title"),
    ("source=full", "Include collapsible original source"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_TSV_PREVIEW: &[(&str, &str)] = &[
    ("layout=table", "Render HTML table (default)"),
    ("layout=tree", "Render collapsible tree view"),
    ("layout=source", "Show original TSV"),
    ("title=\"\"", "Custom table caption"),
    ("source=full", "Include collapsible original TSV"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_VTT_PREVIEW: &[(&str, &str)] = &[
    ("speaker=", "Filter cues by speaker"),
    ("layout=table", "Render transcript table"),
    ("title=\"\"", "Custom caption"),
    ("source=full", "Include collapsible original WebVTT"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_AMENDMENT: &[(&str, &str)] = &[
    (
        "order=after-first",
        "Place amended text before current text",
    ),
    (
        "order=before-first",
        "Place current text before amended text",
    ),
    ("diff=false", "Disable inline <ins>/<del> diff highlighting"),
    ("layout=table", "Render comparison table (default)"),
    ("layout=tree", "Render collapsible tree view"),
    ("layout=source", "Show original YAML/JSON source only"),
    ("source=full", "Include collapsible original source"),
    ("title=\"\"", "Custom figure caption"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_LAW_PROVISION: &[(&str, &str)] = &[
    (
        "article=",
        "Filter by article number or range (e.g. 1, 2-4)",
    ),
    (
        "layout=provision",
        "Render hanging-indent legal provisions (default)",
    ),
    ("layout=table", "Render structured table view"),
    ("layout=tree", "Render collapsible tree view"),
    ("layout=source", "Show original source only"),
    ("source=full", "Include collapsible original source"),
    ("title=\"\"", "Custom title"),
];

#[cfg(any(test, feature = "lsp"))]
const ATTRS_TRACE: &[(&str, &str)] = &[
    ("service=", "Filter spans by service name"),
    ("width=", "SVG canvas width"),
    ("layout=svg", "Render SVG waterfall (default)"),
    ("layout=tree", "Render collapsible tree view"),
    ("layout=table", "Render spans table"),
    ("layout=source", "Show original source only"),
    ("source=full", "Include collapsible original source"),
];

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
            #[cfg(any(test, feature = "specifications"))]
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

const FENCE_REGISTRY: &[FenceEntry] = &[
    // Diagrams (Direct)
    fence_entry!(
        canonical: "mermaid",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("Mermaid diagram"),
        catalog: None,
        lsp: lsp_doc!("Static theme-styled Mermaid diagram.", ATTRS_DIAGRAM_ALT_CAPTION),
    ),
    fence_entry!(
        canonical: "chart",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("Chart"),
        catalog: None,
        lsp: lsp_doc!(
            "Theme-styled YAML/CSV charts (bar, line, pie, gantt, timeline, heatmap, sankey, etc.).",
            &[
                ("type=", "Chart type override"),
                ("title=\"\"", "Chart title"),
                ("alt=\"\"", "Accessible alt text"),
                ("caption=\"\"", "Figure caption"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "bpmn",
        aliases: &["bpmn-yaml"],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "BPMN process flowchart rendered from structured YAML.",
            ATTRS_DIAGRAM_YAML_ALT
        ),
    ),
    fence_entry!(
        canonical: "structurizr",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Structurizr DSL architecture views rendered as C4 diagrams.",
            &[
                ("view=", "Select view key from the workspace"),
                ("title=\"\"", "Custom figure caption"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "protobuf",
        aliases: &["proto"],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Protocol Buffers message and RPC service diagram.",
            &[
                ("title=\"\"", "Custom figure caption"),
                ("source=full", "Include collapsible original proto"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "dbml",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::UnlessTableAttr,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Database Markup Language (DBML) entity-relationship diagram.",
            &[
                ("title=\"\"", "Custom figure caption"),
                ("source=full", "Include collapsible original DBML"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "dot",
        aliases: &["graphviz"],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Graphviz DOT directed/undirected graph diagram.",
            &[
                ("title=\"\"", "Custom figure caption"),
                ("source=full", "Include collapsible original DOT"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "d2",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Declarative D2 architecture/flow diagram.",
            &[
                ("title=\"\"", "Custom figure caption"),
                ("source=full", "Include collapsible original D2"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "wavedrom",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!("WaveDrom digital timing waveform diagram.", ATTRS_DIAGRAM_JSON),
    ),
    fence_entry!(
        canonical: "c4",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "C4 software architecture context/container/component diagram.",
            ATTRS_DIAGRAM_SOURCE
        ),
    ),
    fence_entry!(
        canonical: "ascii-art",
        aliases: &["aasvg"],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Convert ASCII/Unicode box-and-arrow diagrams to clean SVG.",
            ATTRS_DIAGRAM_TEXT
        ),
    ),
    fence_entry!(
        canonical: "ditaa",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!("Ditaa-compatible ASCII box diagram to SVG fence.", ATTRS_DIAGRAM_TEXT),
    ),
    fence_entry!(
        canonical: "rfc-diagram",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!("RFC-style ASCII diagram converted to crisp SVG.", ATTRS_DIAGRAM_TEXT),
    ),
    fence_entry!(
        canonical: "svgbob",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!("Svgbob-compatible ASCII diagram converted to SVG.", ATTRS_DIAGRAM_TEXT),
    ),
    fence_entry!(
        canonical: "tree",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Hierarchical tree diagram rendered from indented/ASCII tree text.",
            ATTRS_DIAGRAM_TEXT
        ),
    ),
    fence_entry!(
        canonical: "filetree",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!("Directory/file hierarchy diagram.", ATTRS_DIAGRAM_TEXT),
    ),
    fence_entry!(
        canonical: "trace-waterfall",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::UnlessNonSvgLayout,
        alt: Some("OpenTelemetry trace waterfall"),
        catalog: None,
        lsp: lsp_doc!("Distributed trace span waterfall diagram.", ATTRS_TRACE),
    ),
    fence_entry!(
        canonical: "cargo-metadata",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: Some("Cargo dependency graph"),
        catalog: None,
        lsp: lsp_doc!(
            "Cargo crate dependency graph from `cargo metadata` JSON.",
            ATTRS_DIAGRAM_JSON
        ),
    ),
    fence_entry!(
        canonical: "go-mod-graph",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: Some("Go module dependency graph"),
        catalog: None,
        lsp: lsp_doc!(
            "Go module dependency graph from `go mod graph` output.",
            ATTRS_DIAGRAM_TEXT
        ),
    ),
    fence_entry!(
        canonical: "package-lock",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: Some("npm dependency graph"),
        catalog: None,
        lsp: lsp_doc!(
            "npm/package-lock dependency graph visualization.",
            ATTRS_DIAGRAM_JSON
        ),
    ),
    fence_entry!(
        canonical: "markdown-outline",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("Markdown outline diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "Heading outline diagram rendered from Markdown.",
            &[
                ("title=\"\"", "Custom figure caption"),
                ("source=full", "Include collapsible original Markdown"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "json-mindmap",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("JSON mindmap diagram"),
        catalog: None,
        lsp: lsp_doc!("JSON structure rendered as a mindmap diagram.", ATTRS_DIAGRAM_JSON),
    ),
    fence_entry!(
        canonical: "packet",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("Packet bitfield diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "Network protocol header / packet layout diagram.",
            ATTRS_DIAGRAM_SOURCE
        ),
    ),
    fence_entry!(
        canonical: "bitfield",
        aliases: &[],
        dispatch: D_DIAG,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("Register bitfield diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "Hardware register / binary bitfield layout diagram.",
            ATTRS_DIAGRAM_SOURCE
        ),
    ),
    // Diagrams (PreviewOnly / DiagramOnly)
    fence_entry!(
        canonical: "otel-trace",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Diagrams)),
        limit: InputLimit::LargeSpec,
        visual: VisualRule::UnlessNonSvgLayout,
        alt: Some("OpenTelemetry trace waterfall"),
        catalog: None,
        lsp: lsp_doc!("OpenTelemetry OTLP / YAML trace waterfall diagram.", ATTRS_TRACE),
    ),
    fence_entry!(
        canonical: "markdown",
        aliases: &["md"],
        dispatch: FenceDispatch::DiagramOnly(FenceModule::Diagrams),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("Markdown outline diagram"),
        catalog: None,
        lsp: None,
    ),
    // Dual-mode
    fence_entry!(
        canonical: "graphql",
        aliases: &[],
        dispatch: FenceDispatch::DirectOrPreview {
            default: FenceModule::Diagrams,
            preview: FenceModule::Specifications,
        },
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "GraphQL SDL/operation preview (`graphql preview`) or class diagram (bare `graphql`).",
            &[
                ("type=", "Filter by GraphQL type name"),
                (
                    "kind=",
                    "Filter by kind (type, input, enum, interface, union)",
                ),
                ("layout=table", "Render table view"),
                ("layout=tree", "Render collapsible tree view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "sql-ddl",
        aliases: &[],
        dispatch: FenceDispatch::DirectOrDiagram {
            default: FenceTarget::Module(FenceModule::Specifications),
        },
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("SQL schema diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "SQL DDL table/column schema summary (`sql-ddl diagram` for ERD).",
            &[
                ("diagram", "Render entity-relationship diagram"),
                ("layout=table", "Render table summary"),
                ("layout=tree", "Render collapsible tree"),
                ("source=full", "Include collapsible original SQL"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "openapi",
        aliases: &[],
        dispatch: FenceDispatch::DirectOrDiagram {
            default: FenceTarget::Module(FenceModule::Specifications),
        },
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("OpenAPI schema diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "OpenAPI 3.x / Swagger API specification preview.",
            &[
                ("operation=", "Filter by operationId or path"),
                ("tag=", "Filter by OpenAPI tag"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "json-schema",
        aliases: &[],
        dispatch: FenceDispatch::DirectOrDiagram {
            default: FenceTarget::Module(FenceModule::Specifications),
        },
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("JSON Schema diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "JSON Schema properties, types, constraints, or class diagram.",
            &[
                ("diagram", "Render as UML class diagram"),
                ("layout=table", "Render schema table"),
                ("layout=tree", "Render collapsible tree"),
                ("source=full", "Include collapsible original JSON"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "json",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOrDiagram {
            preview: PreviewFormat::Json,
        },
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("JSON mindmap diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "Structured JSON preview (`json preview`) or mindmap (`json diagram`).",
            &[
                ("layout=table", "Render structured preview table"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original JSON"),
                ("title=\"\"", "Custom title"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    // PlantUML, Maps, Calendars, Canvases, RDF, Terminals, References, Grammars, BrowserMockups
    fence_entry!(
        canonical: "plantuml",
        aliases: &["puml"],
        dispatch: FenceDispatch::Direct(FenceTarget::Module(FenceModule::Plantuml)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("PlantUML diagram"),
        catalog: None,
        lsp: lsp_doc!("Static theme-styled PlantUML diagram.", ATTRS_DIAGRAM_ALT_CAPTION),
    ),
    fence_entry!(
        canonical: "geojson",
        aliases: &[],
        dispatch: FenceDispatch::Direct(FenceTarget::Module(FenceModule::Maps)),
        limit: InputLimit::Map,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Static Web Mercator GeoJSON map.",
            &[
                ("scale=true", "Show scale bar"),
                ("north=true", "Show north arrow"),
                ("alt=\"\"", "Accessible alt text"),
                ("caption=\"\"", "Map caption / attribution"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "topojson",
        aliases: &[],
        dispatch: FenceDispatch::Direct(FenceTarget::Module(FenceModule::Maps)),
        limit: InputLimit::Map,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "TopoJSON vector geographic map rendered to SVG.",
            &[
                ("title=\"\"", "Custom map title"),
                ("alt=\"\"", "Accessible alt text"),
                ("source=full", "Include collapsible original TopoJSON"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "gpx",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Maps)),
        limit: InputLimit::Map,
        visual: VisualRule::ModuleDefault,
        alt: Some("GPX route map"),
        catalog: None,
        lsp: lsp_doc!(
            "GPX route map and themed elevation profile.",
            &[
                ("labels=false", "Hide waypoint labels"),
                ("legend=true", "Show legend"),
                ("scale=true", "Show scale bar"),
                ("north=true", "Show north arrow"),
                ("caption=\"\"", "Map caption"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "icalendar",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Calendars)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "RFC 5545 iCalendar (ICS) schedule and event preview.",
            &[
                ("layout=table", "Render event schedule table (default)"),
                ("layout=tree", "Render collapsible event tree"),
                ("source=full", "Include collapsible original iCalendar"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "jsoncanvas",
        aliases: &[],
        dispatch: FenceDispatch::Direct(FenceTarget::Module(FenceModule::Canvases)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("JSON Canvas diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "Theme-styled JSON Canvas diagram.",
            &[
                ("layout=svg", "Render SVG canvas (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=table", "Render node/edge table"),
                ("layout=source", "Show original source only"),
                ("caption=\"\"", "Figure caption"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "turtle",
        aliases: &["ttl"],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Rdf)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!("RDF Turtle triples, prefixes, and graph preview.", ATTRS_RDF),
    ),
    fence_entry!(
        canonical: "ntriples",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Rdf)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "RDF N-Triples statement table preview.",
            &[
                ("layout=table", "Render triples table (default)"),
                ("layout=tree", "Render collapsible resource tree"),
                ("source=full", "Include collapsible original N-Triples"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "ansi",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Terminals)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "ANSI terminal output styled HTML transcript preview.",
            &[
                ("title=\"\"", "Custom terminal window title"),
                ("source=full", "Include collapsible raw ANSI text"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "asciicast",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Terminals)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "asciinema v2/v3 terminal recording snapshot preview.",
            &[
                ("at=", "Timestamp in seconds for frame snapshot"),
                ("title=\"\"", "Custom terminal title"),
                ("source=full", "Include collapsible raw recording"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "bibtex",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::References)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "BibTeX bibliography entries preview (`bibtex preview`).",
            ATTRS_BIB
        ),
    ),
    fence_entry!(
        canonical: "csl-json",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::References)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "CSL-JSON bibliography items preview (`csl-json preview`).",
            ATTRS_BIB
        ),
    ),
    fence_entry!(
        canonical: "abnf",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Grammars)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("ABNF grammar railroad diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "RFC 5234 / 7405 ABNF grammar railroad SVG diagram.",
            &[
                ("rule=", "Select rule name(s) to render"),
                ("layout=diagram", "Render railroad SVG (default)"),
                ("layout=source", "Show ABNF source only"),
                ("source=full", "Include ABNF source disclosure"),
                ("source=none", "Omit ABNF source disclosure"),
                ("alt=\"\"", "Accessible alt text"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "regex",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Grammars)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("Regular expression railroad diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "Pure-Rust bounded regular expression railroad SVG diagram.",
            &[
                ("layout=diagram", "Render railroad SVG (default)"),
                ("layout=source", "Show original regex only"),
                ("source=full", "Include regex source disclosure (default)"),
                ("source=none", "Omit regex source disclosure"),
                ("alt=\"\"", "Accessible alt text for SVG"),
                ("caption=\"\"", "Figure caption"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "browser",
        aliases: &["window"],
        dispatch: FenceDispatch::Direct(FenceTarget::Module(FenceModule::BrowserMockups)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Declarative browser window mockup rendered from HTML/YAML spec.",
            ATTRS_BROWSER
        ),
    ),
    // Specifications (Direct non-catalog)
    fence_entry!(
        canonical: "amendment",
        aliases: &["law-diff"],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "New/old legal comparison table (新旧対照表) with grapheme-level `<ins>`/`<del>` diffs.",
            ATTRS_AMENDMENT
        ),
    ),
    fence_entry!(
        canonical: "gherkin",
        aliases: &[],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Gherkin Feature/Scenario specification preview.",
            &[
                ("layout=table", "Render scenario table"),
                ("layout=tree", "Render collapsible scenario tree"),
                ("source=full", "Include collapsible original Gherkin"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "decision-table",
        aliases: &[],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Structured decision table rules and hit policy specification.",
            &[
                ("layout=table", "Render decision table (default)"),
                ("source=full", "Include collapsible original YAML/JSON"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "dmn",
        aliases: &[],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "DMN decision table and requirement specification.",
            &[
                ("layout=table", "Render decision table (default)"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "traceability",
        aliases: &[],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Requirement traceability matrix mapping decisions and verification tests.",
            &[
                ("status=", "Filter requirements by status"),
                ("layout=table", "Render matrix table (default)"),
                ("layout=tree", "Render collapsible tree"),
                ("title=\"\"", "Custom table caption"),
                ("source=full", "Include collapsible original YAML"),
            ]
        ),
    ),
    // Specifications (PreviewOnly)
    fence_entry!(
        canonical: "cyclonedx",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::CycloneDx,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "CycloneDX SBOM / CBOM component and dependency preview.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "sarif",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "SARIF 2.1.0 security findings and rule definitions preview.",
            &[
                ("view=findings", "Show findings only"),
                ("view=rules", "Show rule definitions only"),
                ("level=", "Filter by level (error, warning, note)"),
                ("rule=", "Filter by ruleId"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "spdx",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "SPDX 2.x SBOM packages, files, PURLs, and relationships preview.",
            &[
                ("view=all", "Show all sections (default)"),
                ("view=packages", "Show packages only"),
                ("view=files", "Show files only"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "har",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "HAR 1.2 HTTP archive exchange table preview.",
            &[
                ("method=", "Filter by HTTP method"),
                ("status=", "Filter by HTTP status code or class (e.g. 2xx)"),
                ("headers=false", "Hide HTTP headers"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "prometheus",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Prometheus exposition format metrics families and samples preview.",
            ATTRS_METRICS
        ),
    ),
    fence_entry!(
        canonical: "openmetrics",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "OpenMetrics text format families and samples preview.",
            ATTRS_METRICS
        ),
    ),
    fence_entry!(
        canonical: "rss",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "DTD-safe RSS 2.0 / 1.0 feed table preview.",
            &[
                ("limit=", "Max feed items (1..=200)"),
                ("category=", "Filter items by category"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "atom",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "DTD-safe Atom 1.0 feed table preview.",
            &[
                ("limit=", "Max feed items (1..=200)"),
                ("category=", "Filter entries by category"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "egov-law",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "DTD-safe e-Gov Law XML and structured YAML/JSON legal provision preview.",
            &[
                (
                    "article=",
                    "Filter by article number or range (e.g. 1, 2-4)",
                ),
                (
                    "layout=provision",
                    "Render hanging-indent legal provisions (default)",
                ),
                ("layout=table", "Render structured table view"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom law title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "law-provision",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Structured YAML/JSON or e-Gov XML legal provision preview.",
            ATTRS_LAW_PROVISION
        ),
    ),
    fence_entry!(
        canonical: "tfplan",
        aliases: &["terraform-plan"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Terraform plan JSON/YAML summary with diffs, `replace_paths`, and sensitive value masking.",
            &[
                (
                    "action=",
                    "Filter by action (create, update, delete, replace, read, no-op, changes)",
                ),
                ("noop=true", "Include unchanged no-op resources"),
                ("mask=false", "Reveal sensitive values (masked by default)"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("layout=json", "Alias for source layout"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "k8s",
        aliases: &["kubernetes"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Multi-document Kubernetes YAML/JSON and `List` manifest preview with Secret masking and security checks.",
            &[
                (
                    "kind=",
                    "Filter by Kubernetes resource kind (e.g. Deployment, Secret)",
                ),
                ("namespace=", "Filter by metadata.namespace"),
                ("mask=false", "Reveal Secret and sensitive env values"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "dns",
        aliases: &["zonefile"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "RFC 1035 / BIND master zone preview with SOA, SPF/DMARC/DKIM, and CNAME audits.",
            &[
                ("type=", "Filter by RR type (e.g. A, TXT, MX)"),
                ("name=", "Filter by resolved owner substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "nginx",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Nginx configuration block preview (`server`, `location`, `upstream`) and static security audit.",
            &[
                (
                    "server=",
                    "Filter servers/locations by server_name substring",
                ),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "sitemap",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "DTD-safe XML `<urlset>` / `<sitemapindex>` preview and HTTPS/duplicate/priority audit.",
            &[
                ("limit=", "Max rows to display (1..=500, default 100)"),
                ("host=", "Filter entries by URL host substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "vex",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "OpenVEX vulnerability exploitability statement preview.",
            &[
                ("status=", "Filter by VEX status"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "http-exchange",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "HTTP request/response exchange trace preview.",
            &[
                ("headers=false", "Hide HTTP headers"),
                ("layout=table", "Render exchange table (default)"),
                ("layout=tree", "Render collapsible tree"),
                ("source=full", "Include collapsible original HTTP text"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "table-schema",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Frictionless Table Schema fields, types, and constraints preview.",
            &[
                ("layout=table", "Render schema table (default)"),
                ("layout=tree", "Render collapsible schema tree"),
                ("source=full", "Include collapsible original JSON/YAML"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "jwt",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Unverified compact JWT header/payload inspection with UTC timestamps and warnings.",
            &[
                ("redact=", "Comma-separated claims to redact"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "jwks",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "JWKS key set inspection with automatic private/symmetric key redaction.",
            &[
                ("kid=", "Filter by key ID"),
                ("kty=", "Filter by key type"),
                ("use=", "Filter by key use"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "cron",
        aliases: &["crontab"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Crontab / YAML schedule validation and deterministic next UTC run timestamps.",
            &[
                ("from=", "Reference UTC ISO timestamp for next runs"),
                ("count=", "Number of upcoming runs (1..=10)"),
                (
                    "seconds=true",
                    "Allow 6-field cron expressions with seconds",
                ),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "dotenv",
        aliases: &["env"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Environment variable table with automatic secret masking.",
            &[
                ("mask=false", "Reveal sensitive values"),
                ("prefix=", "Filter variables by key prefix"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "ini",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "INI configuration section/key preview with secret masking.",
            &[
                ("mask=false", "Reveal sensitive values"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("source=full", "Include collapsible original INI"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "properties",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Java `.properties` key/value preview with secret masking.",
            &[
                ("mask=false", "Reveal sensitive values"),
                ("prefix=", "Filter properties by prefix"),
                ("layout=table", "Render table view (default)"),
                ("source=full", "Include collapsible original file"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "json-patch",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "RFC 6902 JSON Patch operation list and dry-run simulation preview.",
            &[
                ("layout=table", "Render patch operations table (default)"),
                ("layout=tree", "Render collapsible operation tree"),
                ("source=full", "Include collapsible original JSON"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "json-merge-patch",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "RFC 7396 JSON Merge Patch diff simulation preview.",
            &[
                ("layout=table", "Render merge patch table (default)"),
                ("layout=tree", "Render collapsible tree"),
                ("source=full", "Include collapsible original JSON"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "github-actions",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "GitHub Actions workflow jobs, steps, and action SHA-pinning inspection.",
            &[
                ("job=", "Filter by workflow job ID"),
                ("layout=tree", "Render collapsible tree view (default)"),
                ("layout=table", "Render table view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "docker-compose",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Docker Compose services, ports, volumes, and masked environment preview.",
            &[
                ("service=", "Filter by service name"),
                ("mask=false", "Reveal sensitive environment variables"),
                ("layout=tree", "Render collapsible tree view (default)"),
                ("layout=table", "Render table view"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "csp",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Content Security Policy directive breakdown and static security findings.",
            &[
                (
                    "directive=",
                    "Filter by CSP directive name (e.g. script-src)",
                ),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "dockerfile",
        aliases: &["containerfile"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Multi-stage Dockerfile preview with secret masking and container security audit.",
            &[
                ("stage=", "Filter by stage index (1-based) or alias"),
                ("mask=false", "Reveal masked ENV/ARG secrets"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "systemd",
        aliases: &["systemd-unit"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "systemd unit directive parser with `Environment=` masking and `[Service]` hardening audit.",
            &[
                (
                    "section=",
                    "Filter by section (e.g. Unit, Service, Install)",
                ),
                ("mask=false", "Reveal masked Environment= secrets"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "robots",
        aliases: &["robots-txt"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "RFC 9309 `robots.txt` agent grouping, sitemaps, and crawl rule audit.",
            &[
                ("agent=", "Filter rules by exact User-agent token"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    // Specifications (21 Catalog specs)
    catalog_entry!(
        "ui-spec",
        &["screen-spec"],
        "Screen specification",
        "Screen / UI element specification table.",
        ATTRS_SPEC_TABLE_TITLE
    ),
    catalog_entry!(
        "rev-history",
        &["revision-history"],
        "Revision history",
        "Document revision history table.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "raci",
        &[],
        "Responsibility matrix",
        "RACI responsibility assignment matrix.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "slo",
        &["sla"],
        "Service objectives",
        "Service level objective (SLO) target and error budget table.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "stride",
        &["threat-model"],
        "Threat model",
        "STRIDE threat model risk table.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "adr",
        &[],
        "Architecture decision",
        "Architecture Decision Record (ADR) summary block.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "roadmap",
        &["gantt"],
        "Roadmap",
        "Milestone / roadmap schedule specification.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "incident",
        &["postmortem"],
        "Incident report",
        "Incident report timeline and impact summary.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "api",
        &["http"],
        "API specification",
        "HTTP endpoint / API contract specification table.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "arch",
        &[],
        "Architecture",
        "System architecture component inventory specification.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "state-table",
        &[],
        "State transitions",
        "State transition table specification.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "asyncapi",
        &[],
        "AsyncAPI",
        "AsyncAPI operations, channels, and message schema preview.",
        &[
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ]
    ),
    catalog_entry!(
        "test-vectors",
        &[],
        "Test vectors",
        "Normative test vectors input/expected output table.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "finding",
        &["vuln"],
        "Finding",
        "Audit/security finding card specification.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "fw-rule",
        &["network-matrix"],
        "Network requirements",
        "Firewall / network security requirements matrix.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "iam-matrix",
        &[],
        "Access requirements",
        "Identity and access control permission matrix.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "terms",
        &["glossary"],
        "Terms",
        "Defined terms and abbreviations catalog.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "references",
        &["normative-refs"],
        "References",
        "Normative and informative document references table.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "itu-header",
        &[],
        "ITU document information",
        "ITU-style standards document metadata block.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "iana",
        &[],
        "IANA considerations",
        "IANA registry considerations specification table.",
        ATTRS_CATALOG
    ),
    catalog_entry!(
        "conformance",
        &["ics", "pics"],
        "Conformance",
        "Implementation conformance statement (ICS/PICS) matrix.",
        ATTRS_CATALOG
    ),
    // Core StructuredPreview
    fence_entry!(
        canonical: "csv",
        aliases: &[],
        dispatch: FenceDispatch::Direct(FenceTarget::StructuredPreview(PreviewFormat::Csv)),
        limit: InputLimit::StructuredPreview,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Structured CSV table preview.",
            &[
                ("layout=table", "Render HTML table (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original CSV"),
                ("title=\"\"", "Custom table caption"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "tsv",
        aliases: &["tab"],
        dispatch: FenceDispatch::Direct(FenceTarget::StructuredPreview(PreviewFormat::Tsv)),
        limit: InputLimit::StructuredPreview,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Structured TSV (tab-separated values) table preview.",
            ATTRS_TSV_PREVIEW
        ),
    ),
    fence_entry!(
        canonical: "jsonl",
        aliases: &["ndjson"],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::StructuredPreview(PreviewFormat::Jsonl)),
        limit: InputLimit::StructuredPreview,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Structured JSON Lines (NDJSON) preview.",
            &[
                ("layout=table", "Render records table (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original JSON Lines"),
                ("title=\"\"", "Custom title"),
                ("source=full", "Include collapsible original JSONL"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "yaml",
        aliases: &["yml"],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::StructuredPreview(PreviewFormat::Yaml)),
        limit: InputLimit::StructuredPreview,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!("Structured YAML preview.", ATTRS_YAML_PREVIEW),
    ),
    fence_entry!(
        canonical: "toml",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::StructuredPreview(PreviewFormat::Toml)),
        limit: InputLimit::StructuredPreview,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Structured TOML preview.",
            &[
                ("layout=table", "Render structured preview table"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original TOML"),
                ("title=\"\"", "Custom title"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "xml",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::StructuredPreview(PreviewFormat::Xml)),
        limit: InputLimit::StructuredPreview,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Structured XML preview with namespace/attribute tree and table.",
            &[
                ("layout=table", "Render structured preview table"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original XML"),
                ("title=\"\"", "Custom title"),
                ("source=full", "Include collapsible original XML"),
            ]
        ),
    ),
    // Core Publication & Built-ins
    fence_entry!(
        canonical: "diff",
        aliases: &["patch"],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Core),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Unified diff table with line-by-line additions/deletions.",
            &[
                ("title=\"\"", "Custom diff title"),
                ("source=full", "Include collapsible original diff"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "vtt",
        aliases: &["webvtt"],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Core),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "WebVTT subtitle transcript preview with timestamps and speakers.",
            ATTRS_VTT_PREVIEW
        ),
    ),
    fence_entry!(
        canonical: "srt",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Core),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "SubRip (.srt) subtitle transcript preview.",
            &[
                ("speaker=", "Filter cues by speaker"),
                ("layout=table", "Render transcript table"),
                ("title=\"\"", "Custom caption"),
                ("source=full", "Include collapsible original SRT"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "typst",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Core),
        limit: InputLimit::Default,
        visual: VisualRule::CoreHtmlOnly,
        alt: Some("Typst document fragment"),
        catalog: None,
        lsp: lsp_doc!(
            "Embedded Typst typesetting SVG/HTML preview (`typst preview`).",
            &[
                ("title=\"\"", "Custom figure caption"),
                ("alt=\"\"", "Accessible alt text"),
                ("source=full", "Include collapsible original Typst source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "link",
        aliases: &["url"],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!("Rich local/external link preview card.", ATTRS_LINK),
    ),
    fence_entry!(
        canonical: crate::bibliography::LEGACY,
        aliases: &[],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: None,
    ),
    fence_entry!(
        canonical: "qr",
        aliases: &["qrcode"],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::CoreSvg,
        alt: Some("QR code"),
        catalog: None,
        lsp: lsp_doc!(
            "Static SVG QR code with configurable size, error correction, and transparency.",
            &[
                ("size=", "Pixel dimension (64..=1024)"),
                ("ec=M", "Error correction level (L, M, Q, H)"),
                ("transparent=none", "Transparency mode (none, light, dark)"),
                ("alt=\"\"", "Accessible alt text"),
                ("caption=\"\"", "Figure caption"),
                ("source=full", "Include collapsible original data"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "svg",
        aliases: &[],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::CoreSvg,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Validated, sanitized inline SVG graphic block.",
            &[
                ("title=\"\"", "Custom figure caption"),
                ("alt=\"\"", "Accessible alt text"),
                ("source=full", "Include collapsible original SVG"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "prompt",
        aliases: &[],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Formatted AI prompt specification block.",
            &[("title=\"\"", "Custom prompt block title")]
        ),
    ),
    fence_entry!(
        canonical: "policy",
        aliases: &[],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Single-source policy catalog item (YAML fields: id, title, pillar, category, brief, overview, goals, lead_ministry, related_ministries, deadline, tags, refs).",
            ATTRS_CATALOG
        ),
    ),
    fence_entry!(
        canonical: "policy-list",
        aliases: &[],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Catalog list of multiple policy items parsed from YAML sequence entries.",
            &[
                ("title=\"\"", "Custom list title"),
                ("source=full", "Include collapsible original YAML"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "policy-refs",
        aliases: &[],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Render linked summary cards for referenced policy IDs resolved across the document or workspace.",
            &[
                ("title=\"\"", "Custom reference section title"),
                ("source=full", "Include collapsible original list"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "sheet",
        aliases: &["overview-sheet", "policy-sheet"],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Structured 2D executive/overview sheet grid with banner, panels, rows, and cols.",
            &[
                (
                    "overview-sheet",
                    "Executive overview sheet grid (alias of `sheet` with banner, panels, rows, and cols)."
                ),
                (
                    "policy-sheet",
                    "Policy overview sheet grid (alias of `sheet` for executive policy summaries)."
                ),
            ],
            ATTRS_SHEET
        ),
    ),
    fence_entry!(
        canonical: "era-timeline",
        aliases: &["policy-timeline"],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Chronological multi-era timeline visualization from YAML.",
            &[(
                "policy-timeline",
                "Policy milestone chronological timeline (alias of `era-timeline`)."
            )],
            ATTRS_ERA_TIMELINE
        ),
    ),
    fence_entry!(
        canonical: "annotated-image",
        aliases: &["callout-image"],
        dispatch: D_CORE,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Interactive callout/numbered-marker annotated image.",
            ATTRS_DIAGRAM_YAML_ALT
        ),
    ),
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn registry_has_no_duplicate_names_and_is_lowercase() {
        let mut seen = HashSet::new();
        for entry in FENCE_REGISTRY {
            for &name in std::iter::once(&entry.canonical).chain(entry.aliases.iter()) {
                assert_eq!(name, name.to_ascii_lowercase(), "not lowercase: {name}");
                assert!(seen.insert(name), "duplicate fence language: {name}");
            }
        }
        assert_eq!(FENCE_REGISTRY.len(), 125);
        assert_eq!(seen.len(), 166);
    }

    #[test]
    fn lsp_specs_cover_expected_entries() {
        let specs = fence_specs();
        assert_eq!(specs.len(), 163);
        let mut seen = HashSet::new();
        for spec in specs {
            assert!(
                seen.insert(spec.language),
                "duplicate spec: {}",
                spec.language
            );
            let entry = lookup(spec.language).expect("spec must exist in registry");
            assert_eq!(spec.canonical, entry.canonical);
            assert_eq!(spec.requires_preview, entry.dispatch.lsp_requires_preview());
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
        assert!(resolve("mermaid", "").unwrap().is_theme_sensitive());
        assert!(!resolve("sarif", "preview").unwrap().is_theme_sensitive());
    }
}
