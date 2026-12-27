// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(any(test, feature = "lsp"))]
use super::attrs::*;
use super::*;

pub(super) const ENTRIES: &[FenceEntry] = &[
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
        canonical: "ebnf",
        aliases: &[],
        dispatch: FenceDispatch::PreviewOnly(FenceTarget::Module(FenceModule::Grammars)),
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: Some("EBNF grammar railroad diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "Pure-Rust ISO/IEC 14977 and W3C EBNF grammar railroad SVG diagram.",
            &[
                ("rule=", "Select rule name(s) to render"),
                ("layout=diagram", "Render railroad SVG (default)"),
                ("layout=source", "Show EBNF source only"),
                ("source=full", "Include EBNF source disclosure (default)"),
                ("source=none", "Omit EBNF source disclosure"),
                ("alt=\"\"", "Accessible alt text"),
                ("caption=\"\"", "Figure caption"),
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
];
