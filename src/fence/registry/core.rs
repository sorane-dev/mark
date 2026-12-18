// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(any(test, feature = "lsp"))]
use super::attrs::*;
use super::*;

pub(super) const ENTRIES: &[FenceEntry] = &[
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
