// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(any(test, feature = "lsp"))]
use super::attrs::*;
use super::*;

pub(super) const ENTRIES: &[FenceEntry] = &[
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
];
