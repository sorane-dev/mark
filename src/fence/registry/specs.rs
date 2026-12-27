// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(any(test, feature = "lsp"))]
use super::attrs::*;
use super::*;

pub(super) const ENTRIES: &[FenceEntry] = &[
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
        canonical: "stix",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "STIX 2.1 bundle preview for indicators, observations, sightings, and report references.",
            &[
                ("report=", "Show objects related to a report ID"),
                ("layout=table", "Render object tables"),
                ("layout=tree", "Render collapsible objects"),
                ("layout=source", "Show original JSON"),
                ("source=full", "Include collapsible original JSON"),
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
        visual: VisualRule::SpecDiagramLayout,
        alt: Some("Kubernetes topology diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "Multi-document Kubernetes YAML/JSON and `List` manifest preview with Secret masking, security checks, and SVG topology (`layout=diagram`).",
            &[
                (
                    "kind=",
                    "Filter by Kubernetes resource kind (e.g. Deployment, Secret)",
                ),
                ("namespace=", "Filter by metadata.namespace"),
                ("mask=false", "Reveal Secret and sensitive env values"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=diagram", "Render themed SVG topology diagram"),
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
        canonical: "oscal",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "NIST OSCAL Catalog, Profile, SSP, Component Definition, and Assessment Results preview.",
            &[
                (
                    "control=",
                    "Filter by control ID or prefix (e.g. ac or ac-2)",
                ),
                (
                    "status=",
                    "Filter by implementation or finding status (e.g. implemented, partial, not-satisfied)",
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
        canonical: "csaf",
        aliases: &["csaf-vex"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "OASIS CSAF 2.0 security advisory and VEX statement preview.",
            &[
                ("cve=", "Filter by CVE ID, advisory ID, or title"),
                (
                    "status=",
                    "Filter by CSAF product status bucket (e.g. known_affected, fixed, known_not_affected)",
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
        canonical: "slsa",
        aliases: &["in-toto", "intoto"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "SLSA Provenance, in-toto Statement, VSA, and DSSE Envelope preview.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "akoma-ntoso",
        aliases: &["akn"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "DTD-safe OASIS Akoma Ntoso 3.0 legislative XML preview with FRBR metadata and audits.",
            ATTRS_LAW_PROVISION
        ),
    ),
    fence_entry!(
        canonical: "csvw",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "W3C CSV on the Web (CSVW) table group, schema, dialect, and foreign-key audit preview.",
            &[
                ("table=", "Filter tables by URL, ID, or title substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "json-ld",
        aliases: &["jsonld"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "W3C JSON-LD 1.1 @context, @graph entity, and RDF statement preview.",
            &[
                ("type=", "Filter entities by @type substring"),
                ("id=", "Filter entities by @id or label substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "arazzo",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::SpecDiagramLayout,
        alt: Some("Arazzo API workflow diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "OpenAPI Arazzo 1.x multi-step API workflow preview, audit, and SVG flow diagram.",
            &[
                ("workflow=", "Filter by comma-separated workflowId list"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=diagram", "Render themed SVG workflow diagram"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
                ("alt=\"\"", "Accessible alt text for SVG diagram"),
                ("caption=\"\"", "Figure caption for SVG diagram"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "openslo",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "OpenSLO v1 multi-document Service, SLI, SLO, and AlertPolicy specification preview and audit.",
            &[
                ("kind=", "Filter by comma-separated OpenSLO resource kind list"),
                ("service=", "Filter by comma-separated service name list"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "cloudevents",
        aliases: &["cloudevent"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "CNCF CloudEvents 1.0 structured event and batch envelope preview and audit.",
            &[
                ("type=", "Filter by comma-separated CloudEvent type list"),
                ("subject=", "Filter by comma-separated subject substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "a2a-card",
        aliases: &["agent-card"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "A2A (Agent-to-Agent) Agent Card capabilities, security schemes, and skills preview and audit.",
            &[
                ("skill=", "Filter by comma-separated skill id/name/tag list"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "mcp-tools",
        aliases: &["mcp"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Model Context Protocol (MCP) server tools, resources, prompts, and schema preview and audit.",
            &[
                ("tool=", "Filter by comma-separated tool name list"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "aibom",
        aliases: &["ml-bom"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "AI Bill of Materials (CycloneDX ML-BOM, SPDX 3.0 AI, or Model Card) preview and governance audit.",
            &[
                ("kind=", "Filter by comma-separated component type or card section"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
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
        visual: VisualRule::SpecDiagramLayout,
        alt: Some("GitHub Actions workflow DAG"),
        catalog: None,
        lsp: lsp_doc!(
            "GitHub Actions workflow jobs, steps, SHA-pinning inspection, and job DAG (`layout=diagram`).",
            &[
                ("job=", "Filter by workflow job ID"),
                ("layout=tree", "Render collapsible tree view (default)"),
                ("layout=table", "Render table view"),
                ("layout=diagram", "Render themed SVG job dependency DAG"),
                ("source=full", "Include collapsible original source"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "docker-compose",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::SpecDiagramLayout,
        alt: Some("Docker Compose service graph"),
        catalog: None,
        lsp: lsp_doc!(
            "Docker Compose services, ports, volumes, masked environment preview, and service graph (`layout=diagram`).",
            &[
                ("service=", "Filter by service name"),
                ("mask=false", "Reveal sensitive environment variables"),
                ("layout=tree", "Render collapsible tree view (default)"),
                ("layout=table", "Render table view"),
                ("layout=diagram", "Render themed SVG service dependency graph"),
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
    fence_entry!(
        canonical: "rego",
        aliases: &["opa"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "OPA Rego policy rule summary, default-deny check, and unconditional allow audit.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "cedar",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "AWS Cedar authorization policy scope/condition summary and broad-permit audit.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "form-spec",
        aliases: &["application-form"],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Administrative application form field schema, PII retention, and attachment specification.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "dcat",
        aliases: &["dcat-ap"],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "W3C DCAT / DCAT-AP open data catalog, dataset metadata, and distribution audit.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "dpia",
        aliases: &["pia"],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Data Protection / Privacy Impact Assessment (DPIA/PIA) data categories, risks, and controls.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "ocds",
        aliases: &["open-contracting"],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Open Contracting Data Standard (OCDS) 1.1 release, tender, award, and contract audit.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "bilingual",
        aliases: &["parallel-text"],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Side-by-side bilingual/multilingual parallel text for legislation, treaties, and administrative documents.",
            &[
                ("layout=parallel", "Render side-by-side parallel table (default)"),
                ("layout=table", "Render summary table view"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "cddl",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::SpecDiagramLayout,
        alt: Some("CDDL schema dependency diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "RFC 8610 CDDL schema rule table, undefined/unused rule audit, and type-dependency SVG diagram.",
            &[
                ("rule=", "Filter by comma-separated CDDL rule name list"),
                ("layout=table", "Render rule summary table (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=diagram", "Render themed SVG rule-dependency diagram"),
                ("layout=source", "Show original CDDL only"),
                ("source=full", "Include collapsible original CDDL"),
                ("title=\"\"", "Custom title"),
                ("alt=\"\"", "Accessible alt text for SVG diagram"),
                ("caption=\"\"", "Figure caption for SVG diagram"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "x509",
        aliases: &["pem", "csr"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Pure-Rust X.509 certificate, PKCS#10 CSR, and PEM block inspection with PQC OID recognition and private key redaction.",
            &[
                ("mask=false", "Reveal redacted private key PEM blocks (masked by default)"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original PEM only"),
                ("source=full", "Include collapsible PEM source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "sd-jwt",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "RFC 9901 SD-JWT compact inspection with SHA-256 selective disclosure digest matching and Key Binding JWT checks.",
            &[
                ("redact=", "Comma-separated claims to redact"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original SD-JWT only"),
                ("source=full", "Include collapsible original SD-JWT"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "did",
        aliases: &["did-doc"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "W3C DID Core 1.0 Document verification methods, relationships, services, and key-safety audit.",
            &[
                ("method=", "Filter verification methods by id or type substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "vc",
        aliases: &["verifiable-credential"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "W3C Verifiable Credential 1.1 / 2.0 subject, status, proof, and validity audit preview.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "security-txt",
        aliases: &["security.txt"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "RFC 9116 security.txt field inspection, OpenPGP clearsign detection, and compliance audit.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "osv",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Open Source Vulnerability (OSV) Schema advisory preview with CVSS scoring and affected range audit.",
            &[
                ("ecosystem=", "Filter affected entries by ecosystem"),
                ("package=", "Filter affected entries by package name substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "sigma",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Sigma detection rule preview with MITRE ATT&CK extraction and condition/selection audit.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "aws-iam",
        aliases: &["iam-policy"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "AWS IAM / S3 / SCP policy statement preview and least-privilege wildcard audit.",
            &[
                ("effect=", "Filter statements by Effect (Allow or Deny)"),
                ("action=", "Filter statements by action substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "gitlab-ci",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::SpecDiagramLayout,
        alt: Some("GitLab CI pipeline diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "GitLab CI `.gitlab-ci.yml` stages, jobs, masked variables, image audits, and pipeline DAG (`layout=diagram`).",
            &[
                ("stage=", "Filter jobs by stage name"),
                ("job=", "Filter jobs by name substring"),
                ("mask=false", "Reveal masked secret variables"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=diagram", "Render themed SVG pipeline stage/needs DAG"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "wireguard",
        aliases: &["wg"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::SpecDiagramLayout,
        alt: Some("WireGuard tunnel topology"),
        catalog: None,
        lsp: lsp_doc!(
            "WireGuard configuration preview with automatic PrivateKey/PresharedKey masking and SVG topology (`layout=diagram`).",
            &[
                ("mask=false", "Reveal redacted PrivateKey / PresharedKey values"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=diagram", "Render themed SVG peer topology diagram"),
                ("layout=source", "Show original config only"),
                ("source=full", "Include collapsible config source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "ssh-config",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "OpenSSH client config host summary and security hardening audit (`ForwardAgent`, `StrictHostKeyChecking`, legacy crypto).",
            &[
                ("host=", "Filter host blocks by pattern substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original ssh_config only"),
                ("source=full", "Include collapsible original ssh_config"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "otel-collector",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::SpecDiagramLayout,
        alt: Some("OpenTelemetry Collector pipeline diagram"),
        catalog: None,
        lsp: lsp_doc!(
            "OpenTelemetry Collector YAML receivers/processors/exporters preview, OOM/TLS audit, and pipeline SVG (`layout=diagram`).",
            &[
                ("pipeline=", "Filter service pipelines by name substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=diagram", "Render themed SVG pipeline diagram"),
                ("layout=source", "Show original YAML only"),
                ("source=full", "Include collapsible original YAML"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "prom-rules",
        aliases: &["prometheus-rules"],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Prometheus alerting and recording rule groups preview and metadata/stability audit.",
            &[
                ("group=", "Filter rule groups by name substring"),
                ("severity=", "Filter alerts by labels.severity"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original YAML only"),
                ("source=full", "Include collapsible original YAML"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "openapi-overlay",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "OpenAPI Overlay 1.0 JSONPath update/remove actions preview and static audit.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "openrpc",
        aliases: &[],
        dispatch: P_SPEC,
        limit: InputLimit::LargeSpec,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "OpenRPC 1.x JSON-RPC methods, parameters, results, and errors preview and audit.",
            &[
                ("method=", "Filter RPC methods by name substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original source only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "cose",
        aliases: &["cwt"],
        dispatch: P_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Pure-Rust CBOR/COSE/CWT (RFC 9052 / RFC 8392) static header, PQC algorithm, and claims inspection.",
            &[
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original hex/base64 only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
    fence_entry!(
        canonical: "vpat",
        aliases: &["acr"],
        dispatch: D_SPEC,
        limit: InputLimit::Default,
        visual: VisualRule::ModuleDefault,
        alt: None,
        catalog: None,
        lsp: lsp_doc!(
            "Accessibility Conformance Report (VPAT / ACR) for WCAG 2.1/2.2 and JIS X 8341-3 with compliance stats and remarks audit.",
            &[
                ("level=", "Filter criteria by WCAG level (A, AA, AAA)"),
                ("status=", "Filter criteria by conformance status substring"),
                ("layout=table", "Render table view (default)"),
                ("layout=tree", "Render collapsible tree view"),
                ("layout=source", "Show original YAML/JSON only"),
                ("source=full", "Include collapsible original source"),
                ("title=\"\"", "Custom title"),
            ]
        ),
    ),
];
