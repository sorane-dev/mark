// SPDX-License-Identifier: MIT OR Apache-2.0

pub(super) const ATTRS_CATALOG: &[(&str, &str)] = &[
    ("title=\"\"", "Custom title"),
    ("source=full", "Include collapsible original YAML"),
];

pub(super) const ATTRS_DIAGRAM_TEXT: &[(&str, &str)] = &[
    ("title=\"\"", "Custom figure caption"),
    ("source=full", "Include collapsible original text"),
];

pub(super) const ATTRS_DIAGRAM_JSON: &[(&str, &str)] = &[
    ("title=\"\"", "Custom figure caption"),
    ("source=full", "Include collapsible original JSON"),
];

pub(super) const ATTRS_DIAGRAM_SOURCE: &[(&str, &str)] = &[
    ("title=\"\"", "Custom figure caption"),
    ("source=full", "Include collapsible original source"),
];

pub(super) const ATTRS_DIAGRAM_YAML_ALT: &[(&str, &str)] = &[
    ("title=\"\"", "Custom figure caption"),
    ("alt=\"\"", "Accessible alt text"),
    ("source=full", "Include collapsible original YAML"),
];

pub(super) const ATTRS_DIAGRAM_ALT_CAPTION: &[(&str, &str)] = &[
    ("alt=\"\"", "Accessible alt text"),
    ("caption=\"\"", "Figure caption"),
    ("source=full", "Include collapsible original source"),
];

pub(super) const ATTRS_SHEET: &[(&str, &str)] = &[
    ("title=\"\"", "Custom sheet title"),
    ("caption=\"\"", "Sheet caption"),
    ("alt=\"\"", "Accessible alt text"),
    ("source=full", "Include collapsible original YAML"),
];

pub(super) const ATTRS_ERA_TIMELINE: &[(&str, &str)] = &[
    ("title=\"\"", "Custom timeline title"),
    ("alt=\"\"", "Accessible alt text"),
    ("source=full", "Include collapsible original YAML"),
];

pub(super) const ATTRS_BIB: &[(&str, &str)] = &[("title=\"\"", "Custom bibliography caption")];

pub(super) const ATTRS_LINK: &[(&str, &str)] = &[("title=\"\"", "Override card title")];

pub(super) const ATTRS_METRICS: &[(&str, &str)] = &[
    ("metric=", "Filter by metric family name"),
    ("type=", "Filter by metric type"),
    ("layout=table", "Render metrics table (default)"),
    ("layout=tree", "Render collapsible metrics tree"),
    (
        "source=full",
        "Include collapsible original exposition text",
    ),
];

pub(super) const ATTRS_RDF: &[(&str, &str)] = &[
    ("layout=table", "Render triples table (default)"),
    ("layout=tree", "Render collapsible resource tree"),
    ("source=full", "Include collapsible original Turtle"),
];

pub(super) const ATTRS_SPEC_TABLE_TITLE: &[(&str, &str)] = &[
    ("layout=table", "Render specification table"),
    ("title=\"\"", "Custom title"),
    ("source=full", "Include collapsible original YAML"),
];

pub(super) const ATTRS_BROWSER: &[(&str, &str)] = &[
    ("width=", "Mockup viewport width in CSS px"),
    ("url=\"\"", "Displayed address bar URL"),
    ("title=\"\"", "Custom figure caption"),
    ("source=full", "Include collapsible original source"),
];

pub(super) const ATTRS_YAML_PREVIEW: &[(&str, &str)] = &[
    ("layout=table", "Render structured preview table"),
    ("layout=tree", "Render collapsible tree view"),
    ("layout=source", "Show original YAML"),
    ("title=\"\"", "Custom title"),
    ("source=full", "Include collapsible original source"),
];

pub(super) const ATTRS_TSV_PREVIEW: &[(&str, &str)] = &[
    ("layout=table", "Render HTML table (default)"),
    ("layout=tree", "Render collapsible tree view"),
    ("layout=source", "Show original TSV"),
    ("title=\"\"", "Custom table caption"),
    ("source=full", "Include collapsible original TSV"),
];

pub(super) const ATTRS_VTT_PREVIEW: &[(&str, &str)] = &[
    ("speaker=", "Filter cues by speaker"),
    ("layout=table", "Render transcript table"),
    ("title=\"\"", "Custom caption"),
    ("source=full", "Include collapsible original WebVTT"),
];

pub(super) const ATTRS_AMENDMENT: &[(&str, &str)] = &[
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

pub(super) const ATTRS_LAW_PROVISION: &[(&str, &str)] = &[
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

pub(super) const ATTRS_TRACE: &[(&str, &str)] = &[
    ("service=", "Filter spans by service name"),
    ("width=", "SVG canvas width"),
    ("layout=svg", "Render SVG waterfall (default)"),
    ("layout=tree", "Render collapsible tree view"),
    ("layout=table", "Render spans table"),
    ("layout=source", "Show original source only"),
    ("source=full", "Include collapsible original source"),
];

pub(super) const ATTRS_SPEC_PREVIEW: &[(&str, &str)] = &[
    ("layout=table", "Render table view (default)"),
    ("layout=tree", "Render collapsible tree view"),
    ("layout=source", "Show original source only"),
    ("source=full", "Include collapsible original source"),
    ("title=\"\"", "Custom title"),
];
