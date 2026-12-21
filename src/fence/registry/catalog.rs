// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(any(test, feature = "lsp"))]
use super::attrs::*;
use super::*;

pub(super) const ENTRIES: &[FenceEntry] = &[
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
    fence_entry!(
        canonical: "incident",
        aliases: &["postmortem"],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::SpecDiagramLayout,
        alt: Some("Incident timeline"),
        catalog: Some("Incident report"),
        lsp: lsp_doc!(
            "Incident report table or chronological timeline from incident events.",
            &[
                ("format=events", "Read structured YAML/JSON events"),
                ("format=csv", "Read CSV events"),
                ("format=jsonl", "Read JSON Lines events"),
                ("layout=table", "Render a chronological event table"),
                ("layout=diagram", "Render an SVG timeline by system"),
                ("table=true", "Include the full table after the diagram"),
                ("system=", "Filter events by system"),
                ("lang=ja", "Use Japanese labels"),
                ("source=full", "Include collapsible event source"),
            ]
        ),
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
];
