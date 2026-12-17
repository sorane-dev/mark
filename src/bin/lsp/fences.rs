// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::{Value, json};

use super::utf16::Utf16Index;

struct FenceSpec {
    language: &'static str,
    requires_preview: bool,
    summary: &'static str,
    attributes: &'static [(&'static str, &'static str)],
}

const FENCE_SPECS: &[FenceSpec] = &[
    // Legal & Regex (Wave 1)
    FenceSpec {
        language: "amendment",
        requires_preview: false,
        summary: "New/old legal comparison table (新旧対照表) with grapheme-level `<ins>`/`<del>` diffs.",
        attributes: &[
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
        ],
    },
    FenceSpec {
        language: "law-diff",
        requires_preview: false,
        summary: "Alias for `amendment` comparison table fence.",
        attributes: &[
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
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom figure caption"),
        ],
    },
    FenceSpec {
        language: "egov-law",
        requires_preview: true,
        summary: "DTD-safe e-Gov Law XML and structured YAML/JSON legal provision preview.",
        attributes: &[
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
        ],
    },
    FenceSpec {
        language: "law-provision",
        requires_preview: true,
        summary: "Structured YAML/JSON or e-Gov XML legal provision preview.",
        attributes: &[
            ("article=", "Filter by article number or range"),
            (
                "layout=provision",
                "Render hanging-indent legal provisions (default)",
            ),
            ("layout=table", "Render structured table view"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "regex",
        requires_preview: true,
        summary: "Pure-Rust bounded regular expression railroad SVG diagram.",
        attributes: &[
            ("layout=diagram", "Render railroad SVG (default)"),
            ("layout=source", "Show original regex only"),
            ("source=full", "Include regex source disclosure (default)"),
            ("source=none", "Omit regex source disclosure"),
            ("alt=\"\"", "Accessible alt text for SVG"),
            ("caption=\"\"", "Figure caption"),
        ],
    },
    // Infrastructure & Security (Wave 1)
    FenceSpec {
        language: "tfplan",
        requires_preview: true,
        summary: "Terraform plan JSON/YAML summary with diffs, `replace_paths`, and sensitive value masking.",
        attributes: &[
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
        ],
    },
    FenceSpec {
        language: "terraform-plan",
        requires_preview: true,
        summary: "Alias for `tfplan preview` Terraform plan preview.",
        attributes: &[
            ("action=", "Filter by action"),
            ("noop=true", "Include unchanged no-op resources"),
            ("mask=false", "Reveal sensitive values"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "k8s",
        requires_preview: true,
        summary: "Multi-document Kubernetes YAML/JSON and `List` manifest preview with Secret masking and security checks.",
        attributes: &[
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
        ],
    },
    FenceSpec {
        language: "kubernetes",
        requires_preview: true,
        summary: "Alias for `k8s preview` Kubernetes manifest preview.",
        attributes: &[
            ("kind=", "Filter by resource kind"),
            ("namespace=", "Filter by metadata.namespace"),
            ("mask=false", "Reveal Secret and sensitive env values"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "csp",
        requires_preview: true,
        summary: "Content Security Policy directive breakdown and static security findings.",
        attributes: &[
            (
                "directive=",
                "Filter by CSP directive name (e.g. script-src)",
            ),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "dns",
        requires_preview: true,
        summary: "RFC 1035 / BIND master zone preview with SOA, SPF/DMARC/DKIM, and CNAME audits.",
        attributes: &[
            ("type=", "Filter by RR type (e.g. A, TXT, MX)"),
            ("name=", "Filter by resolved owner substring"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "zonefile",
        requires_preview: true,
        summary: "Alias for `dns preview` BIND master zone preview.",
        attributes: &[
            ("type=", "Filter by RR type"),
            ("name=", "Filter by owner substring"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    // Server, Containers & Web Crawl (Wave 2)
    FenceSpec {
        language: "dockerfile",
        requires_preview: true,
        summary: "Multi-stage Dockerfile preview with secret masking and container security audit.",
        attributes: &[
            ("stage=", "Filter by stage index (1-based) or alias"),
            ("mask=false", "Reveal masked ENV/ARG secrets"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "containerfile",
        requires_preview: true,
        summary: "Alias for `dockerfile preview` multi-stage Containerfile preview.",
        attributes: &[
            ("stage=", "Filter by stage index or alias"),
            ("mask=false", "Reveal masked ENV/ARG secrets"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "systemd",
        requires_preview: true,
        summary: "systemd unit directive parser with `Environment=` masking and `[Service]` hardening audit.",
        attributes: &[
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
        ],
    },
    FenceSpec {
        language: "systemd-unit",
        requires_preview: true,
        summary: "Alias for `systemd preview` unit file preview.",
        attributes: &[
            ("section=", "Filter by section name"),
            ("mask=false", "Reveal masked Environment= secrets"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "nginx",
        requires_preview: true,
        summary: "Nginx configuration block preview (`server`, `location`, `upstream`) and static security audit.",
        attributes: &[
            (
                "server=",
                "Filter servers/locations by server_name substring",
            ),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "robots",
        requires_preview: true,
        summary: "RFC 9309 `robots.txt` agent grouping, sitemaps, and crawl rule audit.",
        attributes: &[
            ("agent=", "Filter rules by exact User-agent token"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "robots-txt",
        requires_preview: true,
        summary: "Alias for `robots preview` RFC 9309 `robots.txt` preview.",
        attributes: &[
            ("agent=", "Filter rules by User-agent token"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "sitemap",
        requires_preview: true,
        summary: "DTD-safe XML `<urlset>` / `<sitemapindex>` preview and HTTPS/duplicate/priority audit.",
        attributes: &[
            ("limit=", "Max rows to display (1..=500, default 100)"),
            ("host=", "Filter entries by URL host substring"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    // Core & Standard Built-ins
    FenceSpec {
        language: "mermaid",
        requires_preview: false,
        summary: "Static theme-styled Mermaid diagram.",
        attributes: &[
            ("alt=\"\"", "Accessible alt text"),
            ("caption=\"\"", "Figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "plantuml",
        requires_preview: false,
        summary: "Static theme-styled PlantUML diagram.",
        attributes: &[
            ("alt=\"\"", "Accessible alt text"),
            ("caption=\"\"", "Figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "chart",
        requires_preview: false,
        summary: "Theme-styled YAML/CSV charts (bar, line, pie, gantt, timeline, heatmap, sankey, etc.).",
        attributes: &[
            ("type=", "Chart type override"),
            ("title=\"\"", "Chart title"),
            ("alt=\"\"", "Accessible alt text"),
            ("caption=\"\"", "Figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "abnf",
        requires_preview: true,
        summary: "RFC 5234 / 7405 ABNF grammar railroad SVG diagram.",
        attributes: &[
            ("rule=", "Select rule name(s) to render"),
            ("layout=diagram", "Render railroad SVG (default)"),
            ("layout=source", "Show ABNF source only"),
            ("source=full", "Include ABNF source disclosure"),
            ("source=none", "Omit ABNF source disclosure"),
            ("alt=\"\"", "Accessible alt text"),
        ],
    },
    FenceSpec {
        language: "otel-trace",
        requires_preview: true,
        summary: "OpenTelemetry OTLP / YAML trace waterfall diagram.",
        attributes: &[
            ("service=", "Filter spans by service name"),
            ("width=", "SVG canvas width"),
            ("layout=svg", "Render SVG waterfall (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=table", "Render spans table"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "geojson",
        requires_preview: false,
        summary: "Static Web Mercator GeoJSON map.",
        attributes: &[
            ("scale=true", "Show scale bar"),
            ("north=true", "Show north arrow"),
            ("alt=\"\"", "Accessible alt text"),
            ("caption=\"\"", "Map caption / attribution"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "gpx",
        requires_preview: true,
        summary: "GPX route map and themed elevation profile.",
        attributes: &[
            ("labels=false", "Hide waypoint labels"),
            ("legend=true", "Show legend"),
            ("scale=true", "Show scale bar"),
            ("north=true", "Show north arrow"),
            ("caption=\"\"", "Map caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "jsoncanvas",
        requires_preview: false,
        summary: "Theme-styled JSON Canvas diagram.",
        attributes: &[
            ("layout=svg", "Render SVG canvas (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=table", "Render node/edge table"),
            ("layout=source", "Show original source only"),
            ("caption=\"\"", "Figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "openapi",
        requires_preview: false,
        summary: "OpenAPI 3.x / Swagger API specification preview.",
        attributes: &[
            ("operation=", "Filter by operationId or path"),
            ("tag=", "Filter by OpenAPI tag"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "asyncapi",
        requires_preview: false,
        summary: "AsyncAPI operations, channels, and message schema preview.",
        attributes: &[
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
            ("title=\"\"", "Custom title"),
        ],
    },
    FenceSpec {
        language: "sarif",
        requires_preview: true,
        summary: "SARIF 2.1.0 security findings and rule definitions preview.",
        attributes: &[
            ("view=findings", "Show findings only"),
            ("view=rules", "Show rule definitions only"),
            ("level=", "Filter by level (error, warning, note)"),
            ("rule=", "Filter by ruleId"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "spdx",
        requires_preview: true,
        summary: "SPDX 2.x SBOM packages, files, PURLs, and relationships preview.",
        attributes: &[
            ("view=all", "Show all sections (default)"),
            ("view=packages", "Show packages only"),
            ("view=files", "Show files only"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "vex",
        requires_preview: true,
        summary: "OpenVEX vulnerability exploitability statement preview.",
        attributes: &[
            ("status=", "Filter by VEX status"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "cyclonedx",
        requires_preview: true,
        summary: "CycloneDX SBOM / CBOM component and dependency preview.",
        attributes: &[
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original source only"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "har",
        requires_preview: true,
        summary: "HAR 1.2 HTTP archive exchange table preview.",
        attributes: &[
            ("method=", "Filter by HTTP method"),
            ("status=", "Filter by HTTP status code or class (e.g. 2xx)"),
            ("headers=false", "Hide HTTP headers"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "jwt",
        requires_preview: true,
        summary: "Unverified compact JWT header/payload inspection with UTC timestamps and warnings.",
        attributes: &[
            ("redact=", "Comma-separated claims to redact"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "jwks",
        requires_preview: true,
        summary: "JWKS key set inspection with automatic private/symmetric key redaction.",
        attributes: &[
            ("kid=", "Filter by key ID"),
            ("kty=", "Filter by key type"),
            ("use=", "Filter by key use"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "cron",
        requires_preview: true,
        summary: "Crontab / YAML schedule validation and deterministic next UTC run timestamps.",
        attributes: &[
            ("from=", "Reference UTC ISO timestamp for next runs"),
            ("count=", "Number of upcoming runs (1..=10)"),
            (
                "seconds=true",
                "Allow 6-field cron expressions with seconds",
            ),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "dotenv",
        requires_preview: true,
        summary: "Environment variable table with automatic secret masking.",
        attributes: &[
            ("mask=false", "Reveal sensitive values"),
            ("prefix=", "Filter variables by key prefix"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "github-actions",
        requires_preview: true,
        summary: "GitHub Actions workflow jobs, steps, and action SHA-pinning inspection.",
        attributes: &[
            ("job=", "Filter by workflow job ID"),
            ("layout=tree", "Render collapsible tree view (default)"),
            ("layout=table", "Render table view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "docker-compose",
        requires_preview: true,
        summary: "Docker Compose services, ports, volumes, and masked environment preview.",
        attributes: &[
            ("service=", "Filter by service name"),
            ("mask=false", "Reveal sensitive environment variables"),
            ("layout=tree", "Render collapsible tree view (default)"),
            ("layout=table", "Render table view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "graphql",
        requires_preview: true,
        summary: "GraphQL SDL/operation preview (`graphql preview`) or class diagram (bare `graphql`).",
        attributes: &[
            ("type=", "Filter by GraphQL type name"),
            (
                "kind=",
                "Filter by kind (type, input, enum, interface, union)",
            ),
            ("layout=table", "Render table view"),
            ("layout=tree", "Render collapsible tree view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "rss",
        requires_preview: true,
        summary: "DTD-safe RSS 2.0 / 1.0 feed table preview.",
        attributes: &[
            ("limit=", "Max feed items (1..=200)"),
            ("category=", "Filter items by category"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "atom",
        requires_preview: true,
        summary: "DTD-safe Atom 1.0 feed table preview.",
        attributes: &[
            ("limit=", "Max feed items (1..=200)"),
            ("category=", "Filter entries by category"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "csv",
        requires_preview: false,
        summary: "Structured CSV table preview.",
        attributes: &[
            ("layout=table", "Render HTML table (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original CSV"),
            ("title=\"\"", "Custom table caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "json",
        requires_preview: true,
        summary: "Structured JSON preview (`json preview`) or mindmap (`json diagram`).",
        attributes: &[
            ("layout=table", "Render structured preview table"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original JSON"),
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "yaml",
        requires_preview: true,
        summary: "Structured YAML preview.",
        attributes: &[
            ("layout=table", "Render structured preview table"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original YAML"),
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "toml",
        requires_preview: true,
        summary: "Structured TOML preview.",
        attributes: &[
            ("layout=table", "Render structured preview table"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original TOML"),
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "diff",
        requires_preview: true,
        summary: "Unified diff table with line-by-line additions/deletions.",
        attributes: &[
            ("title=\"\"", "Custom diff title"),
            ("source=full", "Include collapsible original diff"),
        ],
    },
    FenceSpec {
        language: "qr",
        requires_preview: false,
        summary: "Static SVG QR code with configurable size, error correction, and transparency.",
        attributes: &[
            ("size=", "Pixel dimension (64..=1024)"),
            ("ec=M", "Error correction level (L, M, Q, H)"),
            ("transparent=none", "Transparency mode (none, light, dark)"),
            ("alt=\"\"", "Accessible alt text"),
            ("caption=\"\"", "Figure caption"),
            ("source=full", "Include collapsible original data"),
        ],
    },
    FenceSpec {
        language: "policy",
        requires_preview: false,
        summary: "Single-source policy catalog item (YAML fields: id, title, pillar, category, brief, overview, goals, lead_ministry, related_ministries, deadline, tags, refs).",
        attributes: &[
            ("title=\"\"", "Custom panel title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "policy-list",
        requires_preview: false,
        summary: "Catalog list of multiple policy items parsed from YAML sequence entries.",
        attributes: &[
            ("title=\"\"", "Custom list title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "policy-refs",
        requires_preview: false,
        summary: "Render linked summary cards for referenced policy IDs resolved across the document or workspace.",
        attributes: &[
            ("title=\"\"", "Custom reference section title"),
            ("source=full", "Include collapsible original list"),
        ],
    },
    FenceSpec {
        language: "sheet",
        requires_preview: false,
        summary: "Structured 2D executive/overview sheet grid with banner, panels, rows, and cols.",
        attributes: &[
            ("title=\"\"", "Custom sheet title"),
            ("caption=\"\"", "Sheet caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "overview-sheet",
        requires_preview: false,
        summary: "Executive overview sheet grid (alias of `sheet` with banner, panels, rows, and cols).",
        attributes: &[
            ("title=\"\"", "Custom sheet title"),
            ("caption=\"\"", "Sheet caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "policy-sheet",
        requires_preview: false,
        summary: "Policy overview sheet grid (alias of `sheet` for executive policy summaries).",
        attributes: &[
            ("title=\"\"", "Custom sheet title"),
            ("caption=\"\"", "Sheet caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    // Additional Diagrams, PlantUML, Maps, Calendars, RDF, Terminals, References & Browser Mockups
    FenceSpec {
        language: "bpmn",
        requires_preview: false,
        summary: "BPMN process flowchart rendered from structured YAML.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "bpmn-yaml",
        requires_preview: false,
        summary: "Alias for `bpmn` process flowchart YAML fence.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "structurizr",
        requires_preview: false,
        summary: "Structurizr DSL architecture views rendered as C4 diagrams.",
        attributes: &[
            ("view=", "Select view key from the workspace"),
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "protobuf",
        requires_preview: false,
        summary: "Protocol Buffers message and RPC service diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original proto"),
        ],
    },
    FenceSpec {
        language: "proto",
        requires_preview: false,
        summary: "Alias for `protobuf` diagram fence.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original proto"),
        ],
    },
    FenceSpec {
        language: "dbml",
        requires_preview: false,
        summary: "Database Markup Language (DBML) entity-relationship diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original DBML"),
        ],
    },
    FenceSpec {
        language: "dot",
        requires_preview: false,
        summary: "Graphviz DOT directed/undirected graph diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original DOT"),
        ],
    },
    FenceSpec {
        language: "graphviz",
        requires_preview: false,
        summary: "Alias for `dot` Graphviz diagram fence.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original DOT"),
        ],
    },
    FenceSpec {
        language: "d2",
        requires_preview: false,
        summary: "Declarative D2 architecture/flow diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original D2"),
        ],
    },
    FenceSpec {
        language: "wavedrom",
        requires_preview: false,
        summary: "WaveDrom digital timing waveform diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original JSON"),
        ],
    },
    FenceSpec {
        language: "c4",
        requires_preview: false,
        summary: "C4 software architecture context/container/component diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "ascii-art",
        requires_preview: false,
        summary: "Convert ASCII/Unicode box-and-arrow diagrams to clean SVG.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original text"),
        ],
    },
    FenceSpec {
        language: "aasvg",
        requires_preview: false,
        summary: "Alias for `ascii-art` ASCII diagram to SVG fence.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original text"),
        ],
    },
    FenceSpec {
        language: "ditaa",
        requires_preview: false,
        summary: "Ditaa-compatible ASCII box diagram to SVG fence.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original text"),
        ],
    },
    FenceSpec {
        language: "rfc-diagram",
        requires_preview: false,
        summary: "RFC-style ASCII diagram converted to crisp SVG.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original text"),
        ],
    },
    FenceSpec {
        language: "svgbob",
        requires_preview: false,
        summary: "Svgbob-compatible ASCII diagram converted to SVG.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original text"),
        ],
    },
    FenceSpec {
        language: "tree",
        requires_preview: false,
        summary: "Hierarchical tree diagram rendered from indented/ASCII tree text.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original text"),
        ],
    },
    FenceSpec {
        language: "filetree",
        requires_preview: false,
        summary: "Directory/file hierarchy diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original text"),
        ],
    },
    FenceSpec {
        language: "trace-waterfall",
        requires_preview: false,
        summary: "Distributed trace span waterfall diagram.",
        attributes: &[
            ("layout=table", "Render span table view"),
            ("layout=tree", "Render collapsible span tree"),
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "cargo-metadata",
        requires_preview: false,
        summary: "Cargo crate dependency graph from `cargo metadata` JSON.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original JSON"),
        ],
    },
    FenceSpec {
        language: "go-mod-graph",
        requires_preview: false,
        summary: "Go module dependency graph from `go mod graph` output.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original text"),
        ],
    },
    FenceSpec {
        language: "package-lock",
        requires_preview: false,
        summary: "npm/package-lock dependency graph visualization.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original JSON"),
        ],
    },
    FenceSpec {
        language: "markdown-outline",
        requires_preview: false,
        summary: "Heading outline diagram rendered from Markdown.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original Markdown"),
        ],
    },
    FenceSpec {
        language: "json-mindmap",
        requires_preview: false,
        summary: "JSON structure rendered as a mindmap diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original JSON"),
        ],
    },
    FenceSpec {
        language: "packet",
        requires_preview: false,
        summary: "Network protocol header / packet layout diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "bitfield",
        requires_preview: false,
        summary: "Hardware register / binary bitfield layout diagram.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "puml",
        requires_preview: false,
        summary: "Alias for `plantuml` UML diagram fence.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original PlantUML"),
        ],
    },
    FenceSpec {
        language: "topojson",
        requires_preview: false,
        summary: "TopoJSON vector geographic map rendered to SVG.",
        attributes: &[
            ("title=\"\"", "Custom map title"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original TopoJSON"),
        ],
    },
    FenceSpec {
        language: "icalendar",
        requires_preview: true,
        summary: "RFC 5545 iCalendar (ICS) schedule and event preview.",
        attributes: &[
            ("layout=table", "Render event schedule table (default)"),
            ("layout=tree", "Render collapsible event tree"),
            ("source=full", "Include collapsible original iCalendar"),
        ],
    },
    FenceSpec {
        language: "turtle",
        requires_preview: true,
        summary: "RDF Turtle triples, prefixes, and graph preview.",
        attributes: &[
            ("layout=table", "Render triples table (default)"),
            ("layout=tree", "Render collapsible resource tree"),
            ("source=full", "Include collapsible original Turtle"),
        ],
    },
    FenceSpec {
        language: "ttl",
        requires_preview: true,
        summary: "Alias for `turtle` RDF Turtle triples preview.",
        attributes: &[
            ("layout=table", "Render triples table (default)"),
            ("layout=tree", "Render collapsible resource tree"),
            ("source=full", "Include collapsible original Turtle"),
        ],
    },
    FenceSpec {
        language: "ntriples",
        requires_preview: true,
        summary: "RDF N-Triples statement table preview.",
        attributes: &[
            ("layout=table", "Render triples table (default)"),
            ("layout=tree", "Render collapsible resource tree"),
            ("source=full", "Include collapsible original N-Triples"),
        ],
    },
    FenceSpec {
        language: "ansi",
        requires_preview: true,
        summary: "ANSI terminal output styled HTML transcript preview.",
        attributes: &[
            ("title=\"\"", "Custom terminal window title"),
            ("source=full", "Include collapsible raw ANSI text"),
        ],
    },
    FenceSpec {
        language: "asciicast",
        requires_preview: true,
        summary: "asciinema v2/v3 terminal recording snapshot preview.",
        attributes: &[
            ("at=", "Timestamp in seconds for frame snapshot"),
            ("title=\"\"", "Custom terminal title"),
            ("source=full", "Include collapsible raw recording"),
        ],
    },
    FenceSpec {
        language: "bibtex",
        requires_preview: true,
        summary: "BibTeX bibliography entries preview (`bibtex preview`).",
        attributes: &[("title=\"\"", "Custom bibliography caption")],
    },
    FenceSpec {
        language: "csl-json",
        requires_preview: true,
        summary: "CSL-JSON bibliography items preview (`csl-json preview`).",
        attributes: &[("title=\"\"", "Custom bibliography caption")],
    },
    FenceSpec {
        language: "browser",
        requires_preview: false,
        summary: "Declarative browser window mockup rendered from HTML/YAML spec.",
        attributes: &[
            ("width=", "Mockup viewport width in CSS px"),
            ("url=\"\"", "Displayed address bar URL"),
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "window",
        requires_preview: false,
        summary: "Alias for `browser` UI window mockup fence.",
        attributes: &[
            ("width=", "Mockup viewport width in CSS px"),
            ("url=\"\"", "Displayed address bar URL"),
            ("title=\"\"", "Custom figure caption"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    // Additional Specifications & Previews
    FenceSpec {
        language: "table-schema",
        requires_preview: true,
        summary: "Frictionless Table Schema fields, types, and constraints preview.",
        attributes: &[
            ("layout=table", "Render schema table (default)"),
            ("layout=tree", "Render collapsible schema tree"),
            ("source=full", "Include collapsible original JSON/YAML"),
        ],
    },
    FenceSpec {
        language: "http-exchange",
        requires_preview: true,
        summary: "HTTP request/response exchange trace preview.",
        attributes: &[
            ("headers=false", "Hide HTTP headers"),
            ("layout=table", "Render exchange table (default)"),
            ("layout=tree", "Render collapsible tree"),
            ("source=full", "Include collapsible original HTTP text"),
        ],
    },
    FenceSpec {
        language: "crontab",
        requires_preview: true,
        summary: "Alias for `cron` schedule validation and UTC next runs.",
        attributes: &[
            ("from=", "Reference UTC ISO timestamp"),
            ("count=", "Number of upcoming runs (1..=10)"),
            ("seconds=true", "Allow 6-field cron expressions"),
            ("layout=table", "Render table view (default)"),
            ("source=full", "Include collapsible original crontab"),
        ],
    },
    FenceSpec {
        language: "env",
        requires_preview: true,
        summary: "Alias for `dotenv` environment variable table preview.",
        attributes: &[
            ("mask=false", "Reveal sensitive values"),
            ("prefix=", "Filter variables by key prefix"),
            ("layout=table", "Render table view (default)"),
            ("source=full", "Include collapsible original file"),
        ],
    },
    FenceSpec {
        language: "ini",
        requires_preview: true,
        summary: "INI configuration section/key preview with secret masking.",
        attributes: &[
            ("mask=false", "Reveal sensitive values"),
            ("layout=table", "Render table view (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("source=full", "Include collapsible original INI"),
        ],
    },
    FenceSpec {
        language: "properties",
        requires_preview: true,
        summary: "Java `.properties` key/value preview with secret masking.",
        attributes: &[
            ("mask=false", "Reveal sensitive values"),
            ("prefix=", "Filter properties by prefix"),
            ("layout=table", "Render table view (default)"),
            ("source=full", "Include collapsible original file"),
        ],
    },
    FenceSpec {
        language: "prometheus",
        requires_preview: true,
        summary: "Prometheus exposition format metrics families and samples preview.",
        attributes: &[
            ("metric=", "Filter by metric family name"),
            ("type=", "Filter by metric type"),
            ("layout=table", "Render metrics table (default)"),
            ("layout=tree", "Render collapsible metrics tree"),
            (
                "source=full",
                "Include collapsible original exposition text",
            ),
        ],
    },
    FenceSpec {
        language: "openmetrics",
        requires_preview: true,
        summary: "OpenMetrics text format families and samples preview.",
        attributes: &[
            ("metric=", "Filter by metric family name"),
            ("type=", "Filter by metric type"),
            ("layout=table", "Render metrics table (default)"),
            ("layout=tree", "Render collapsible metrics tree"),
            (
                "source=full",
                "Include collapsible original exposition text",
            ),
        ],
    },
    FenceSpec {
        language: "json-patch",
        requires_preview: true,
        summary: "RFC 6902 JSON Patch operation list and dry-run simulation preview.",
        attributes: &[
            ("layout=table", "Render patch operations table (default)"),
            ("layout=tree", "Render collapsible operation tree"),
            ("source=full", "Include collapsible original JSON"),
        ],
    },
    FenceSpec {
        language: "json-merge-patch",
        requires_preview: true,
        summary: "RFC 7396 JSON Merge Patch diff simulation preview.",
        attributes: &[
            ("layout=table", "Render merge patch table (default)"),
            ("layout=tree", "Render collapsible tree"),
            ("source=full", "Include collapsible original JSON"),
        ],
    },
    FenceSpec {
        language: "json-schema",
        requires_preview: false,
        summary: "JSON Schema properties, types, constraints, or class diagram.",
        attributes: &[
            ("diagram", "Render as UML class diagram"),
            ("layout=table", "Render schema table"),
            ("layout=tree", "Render collapsible tree"),
            ("source=full", "Include collapsible original JSON"),
        ],
    },
    FenceSpec {
        language: "gherkin",
        requires_preview: false,
        summary: "Gherkin Feature/Scenario specification preview.",
        attributes: &[
            ("layout=table", "Render scenario table"),
            ("layout=tree", "Render collapsible scenario tree"),
            ("source=full", "Include collapsible original Gherkin"),
        ],
    },
    FenceSpec {
        language: "decision-table",
        requires_preview: false,
        summary: "Structured decision table rules and hit policy specification.",
        attributes: &[
            ("layout=table", "Render decision table (default)"),
            ("source=full", "Include collapsible original YAML/JSON"),
        ],
    },
    FenceSpec {
        language: "dmn",
        requires_preview: false,
        summary: "DMN decision table and requirement specification.",
        attributes: &[
            ("layout=table", "Render decision table (default)"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "traceability",
        requires_preview: false,
        summary: "Requirement traceability matrix mapping decisions and verification tests.",
        attributes: &[
            ("status=", "Filter requirements by status"),
            ("layout=table", "Render matrix table (default)"),
            ("layout=tree", "Render collapsible tree"),
            ("title=\"\"", "Custom table caption"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "sql-ddl",
        requires_preview: false,
        summary: "SQL DDL table/column schema summary (`sql-ddl diagram` for ERD).",
        attributes: &[
            ("diagram", "Render entity-relationship diagram"),
            ("layout=table", "Render table summary"),
            ("layout=tree", "Render collapsible tree"),
            ("source=full", "Include collapsible original SQL"),
        ],
    },
    FenceSpec {
        language: "ui-spec",
        requires_preview: false,
        summary: "Screen / UI element specification table.",
        attributes: &[
            ("layout=table", "Render specification table"),
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "screen-spec",
        requires_preview: false,
        summary: "Alias for `ui-spec` screen element specification table.",
        attributes: &[
            ("layout=table", "Render specification table"),
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "rev-history",
        requires_preview: false,
        summary: "Document revision history table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "revision-history",
        requires_preview: false,
        summary: "Alias for `rev-history` document revision history table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "raci",
        requires_preview: false,
        summary: "RACI responsibility assignment matrix.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "slo",
        requires_preview: false,
        summary: "Service level objective (SLO) target and error budget table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "sla",
        requires_preview: false,
        summary: "Alias for `slo` service level agreement / objective table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "stride",
        requires_preview: false,
        summary: "STRIDE threat model risk table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "threat-model",
        requires_preview: false,
        summary: "Alias for `stride` threat model risk table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "adr",
        requires_preview: false,
        summary: "Architecture Decision Record (ADR) summary block.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "roadmap",
        requires_preview: false,
        summary: "Milestone / roadmap schedule specification.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "gantt",
        requires_preview: false,
        summary: "Alias for `roadmap` schedule specification.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "incident",
        requires_preview: false,
        summary: "Incident report timeline and impact summary.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "postmortem",
        requires_preview: false,
        summary: "Alias for `incident` postmortem report summary.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "api",
        requires_preview: false,
        summary: "HTTP endpoint / API contract specification table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "http",
        requires_preview: false,
        summary: "Alias for `api` HTTP endpoint specification table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "arch",
        requires_preview: false,
        summary: "System architecture component inventory specification.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "state-table",
        requires_preview: false,
        summary: "State transition table specification.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "test-vectors",
        requires_preview: false,
        summary: "Normative test vectors input/expected output table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "finding",
        requires_preview: false,
        summary: "Audit/security finding card specification.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "vuln",
        requires_preview: false,
        summary: "Alias for `finding` vulnerability specification card.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "fw-rule",
        requires_preview: false,
        summary: "Firewall / network security requirements matrix.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "network-matrix",
        requires_preview: false,
        summary: "Alias for `fw-rule` network connectivity requirements matrix.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "iam-matrix",
        requires_preview: false,
        summary: "Identity and access control permission matrix.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "terms",
        requires_preview: false,
        summary: "Defined terms and abbreviations catalog.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "glossary",
        requires_preview: false,
        summary: "Alias for `terms` glossary definitions table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "references",
        requires_preview: false,
        summary: "Normative and informative document references table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "normative-refs",
        requires_preview: false,
        summary: "Alias for `references` normative references table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "itu-header",
        requires_preview: false,
        summary: "ITU-style standards document metadata block.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "iana",
        requires_preview: false,
        summary: "IANA registry considerations specification table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "conformance",
        requires_preview: false,
        summary: "Implementation conformance statement (ICS/PICS) matrix.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "ics",
        requires_preview: false,
        summary: "Alias for `conformance` ICS requirements table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "pics",
        requires_preview: false,
        summary: "Alias for `conformance` PICS requirements table.",
        attributes: &[
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    // Data Previews & Core Visual Fences
    FenceSpec {
        language: "tsv",
        requires_preview: false,
        summary: "Structured TSV (tab-separated values) table preview.",
        attributes: &[
            ("layout=table", "Render HTML table (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original TSV"),
            ("title=\"\"", "Custom table caption"),
            ("source=full", "Include collapsible original TSV"),
        ],
    },
    FenceSpec {
        language: "tab",
        requires_preview: false,
        summary: "Alias for `tsv` tab-separated values table preview.",
        attributes: &[
            ("layout=table", "Render HTML table (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original TSV"),
            ("title=\"\"", "Custom table caption"),
            ("source=full", "Include collapsible original TSV"),
        ],
    },
    FenceSpec {
        language: "jsonl",
        requires_preview: true,
        summary: "Structured JSON Lines (NDJSON) preview.",
        attributes: &[
            ("layout=table", "Render records table (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original JSON Lines"),
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original JSONL"),
        ],
    },
    FenceSpec {
        language: "ndjson",
        requires_preview: true,
        summary: "Alias for `jsonl` structured NDJSON preview.",
        attributes: &[
            ("layout=table", "Render records table (default)"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original NDJSON"),
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original NDJSON"),
        ],
    },
    FenceSpec {
        language: "yml",
        requires_preview: true,
        summary: "Alias for `yaml` structured YAML preview.",
        attributes: &[
            ("layout=table", "Render structured preview table"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original YAML"),
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original source"),
        ],
    },
    FenceSpec {
        language: "xml",
        requires_preview: true,
        summary: "Structured XML preview with namespace/attribute tree and table.",
        attributes: &[
            ("layout=table", "Render structured preview table"),
            ("layout=tree", "Render collapsible tree view"),
            ("layout=source", "Show original XML"),
            ("title=\"\"", "Custom title"),
            ("source=full", "Include collapsible original XML"),
        ],
    },
    FenceSpec {
        language: "patch",
        requires_preview: true,
        summary: "Alias for `diff` unified diff preview with side-by-side/inline view.",
        attributes: &[
            ("layout=table", "Render diff table"),
            ("source=full", "Include collapsible original patch"),
        ],
    },
    FenceSpec {
        language: "vtt",
        requires_preview: true,
        summary: "WebVTT subtitle transcript preview with timestamps and speakers.",
        attributes: &[
            ("speaker=", "Filter cues by speaker"),
            ("layout=table", "Render transcript table"),
            ("title=\"\"", "Custom caption"),
            ("source=full", "Include collapsible original WebVTT"),
        ],
    },
    FenceSpec {
        language: "webvtt",
        requires_preview: true,
        summary: "Alias for `vtt` WebVTT transcript preview.",
        attributes: &[
            ("speaker=", "Filter cues by speaker"),
            ("layout=table", "Render transcript table"),
            ("title=\"\"", "Custom caption"),
            ("source=full", "Include collapsible original WebVTT"),
        ],
    },
    FenceSpec {
        language: "srt",
        requires_preview: true,
        summary: "SubRip (.srt) subtitle transcript preview.",
        attributes: &[
            ("speaker=", "Filter cues by speaker"),
            ("layout=table", "Render transcript table"),
            ("title=\"\"", "Custom caption"),
            ("source=full", "Include collapsible original SRT"),
        ],
    },
    FenceSpec {
        language: "typst",
        requires_preview: true,
        summary: "Embedded Typst typesetting SVG/HTML preview (`typst preview`).",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original Typst source"),
        ],
    },
    FenceSpec {
        language: "link",
        requires_preview: false,
        summary: "Rich local/external link preview card.",
        attributes: &[("title=\"\"", "Override card title")],
    },
    FenceSpec {
        language: "url",
        requires_preview: false,
        summary: "Alias for `link` rich link preview card.",
        attributes: &[("title=\"\"", "Override card title")],
    },
    FenceSpec {
        language: "qrcode",
        requires_preview: false,
        summary: "Alias for `qr` inline SVG QR code fence.",
        attributes: &[
            ("size=", "Pixel dimensions (48..=1024)"),
            ("ec=", "Error correction level (L, M, Q, H)"),
            ("caption=\"\"", "Figure caption"),
            ("alt=\"\"", "Accessible alt text"),
        ],
    },
    FenceSpec {
        language: "svg",
        requires_preview: false,
        summary: "Validated, sanitized inline SVG graphic block.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original SVG"),
        ],
    },
    FenceSpec {
        language: "prompt",
        requires_preview: false,
        summary: "Formatted AI prompt specification block.",
        attributes: &[("title=\"\"", "Custom prompt block title")],
    },
    FenceSpec {
        language: "era-timeline",
        requires_preview: false,
        summary: "Chronological multi-era timeline visualization from YAML.",
        attributes: &[
            ("title=\"\"", "Custom timeline title"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "policy-timeline",
        requires_preview: false,
        summary: "Policy milestone chronological timeline (alias of `era-timeline`).",
        attributes: &[
            ("title=\"\"", "Custom timeline title"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "annotated-image",
        requires_preview: false,
        summary: "Interactive callout/numbered-marker annotated image.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
    FenceSpec {
        language: "callout-image",
        requires_preview: false,
        summary: "Alias for `annotated-image` numbered callout image.",
        attributes: &[
            ("title=\"\"", "Custom figure caption"),
            ("alt=\"\"", "Accessible alt text"),
            ("source=full", "Include collapsible original YAML"),
        ],
    },
];

pub(super) fn fence_completions(text: &str, cursor: usize) -> Option<Vec<Value>> {
    let cursor = cursor.min(text.len());
    let line_start = text[..cursor].rfind(['\r', '\n']).map_or(0, |pos| pos + 1);
    if is_inside_open_fence(text, line_start) {
        return None;
    }
    let prefix = &text[line_start..cursor];
    let (_fence_offset, after_marker) = parse_fence_opener(prefix)?;
    let has_whitespace = after_marker.contains(char::is_whitespace);

    if !has_whitespace {
        let needle = after_marker.to_ascii_lowercase();
        let items = FENCE_SPECS
            .iter()
            .filter(|spec| spec.language.starts_with(&needle))
            .map(|spec| {
                let insert = if spec.requires_preview {
                    format!("{} preview", spec.language)
                } else {
                    spec.language.to_owned()
                };
                json!({
                    "label": insert,
                    "kind": 14,
                    "detail": spec.summary,
                    "documentation": {
                        "kind": "markdown",
                        "value": format_spec_markdown(spec)
                    },
                    "insertText": insert
                })
            })
            .collect();
        return Some(items);
    }

    let trimmed = after_marker.trim_start();
    let Some((lang, rest)) = split_first_word(trimmed) else {
        // Typed only whitespace after fence marker; offer all fence languages.
        let items = FENCE_SPECS
            .iter()
            .map(|spec| {
                let insert = if spec.requires_preview {
                    format!("{} preview", spec.language)
                } else {
                    spec.language.to_owned()
                };
                json!({
                    "label": insert,
                    "kind": 14,
                    "detail": spec.summary,
                    "insertText": insert
                })
            })
            .collect();
        return Some(items);
    };

    let lang_base = lang.split('{').next().unwrap_or(lang);
    let trailing = if rest.ends_with(char::is_whitespace) {
        ""
    } else {
        rest.split_whitespace().next_back().unwrap_or("")
    };
    let existing = &rest[..rest.len() - trailing.len()];
    let trailing_lower = trailing.to_ascii_lowercase();

    const CODE_FENCE_ATTRS: &[(&str, &str)] = &[
        ("title=\"\"", "Custom code block header filename or title"),
        (
            "hl=\"\"",
            "Highlighted 1-based line numbers or ranges (e.g. \"2,4-6\")",
        ),
        ("linenos", "Show line numbers beside each code line"),
        (
            "start=",
            "Starting line number when line numbers are enabled (e.g. 10)",
        ),
    ];

    let mut items = Vec::new();
    let Some(spec) = lookup_spec(lang_base) else {
        if lang_base.starts_with('{') {
            return None;
        }
        for &(attr_insert, attr_desc) in CODE_FENCE_ATTRS {
            let key_part = attr_insert.split('=').next().unwrap_or(attr_insert);
            if has_attr_key(existing, key_part)
                || !attr_insert
                    .to_ascii_lowercase()
                    .starts_with(&trailing_lower)
            {
                continue;
            }
            items.push(json!({
                "label": attr_insert,
                "kind": 10,
                "detail": attr_desc,
                "insertText": attr_insert
            }));
        }
        return (!items.is_empty()).then_some(items);
    };

    let has_preview_flag = existing.split_whitespace().any(|tok| tok == "preview");
    if spec.requires_preview && !has_preview_flag && "preview".starts_with(&trailing_lower) {
        items.push(json!({
            "label": "preview",
            "kind": 14,
            "detail": "Enable Sorane preview renderer for this fence",
            "insertText": "preview"
        }));
    }

    for &(attr_insert, attr_desc) in spec.attributes {
        let key_part = attr_insert.split('=').next().unwrap_or(attr_insert);
        if has_attr_key(existing, key_part) {
            continue;
        }
        if !attr_insert
            .to_ascii_lowercase()
            .starts_with(&trailing_lower)
        {
            continue;
        }
        items.push(json!({
            "label": attr_insert,
            "kind": 10,
            "detail": attr_desc,
            "insertText": attr_insert
        }));
    }

    if spec.requires_preview && !has_preview_flag {
        for &(attr_insert, attr_desc) in CODE_FENCE_ATTRS {
            let key_part = attr_insert.split('=').next().unwrap_or(attr_insert);
            if has_attr_key(existing, key_part)
                || spec
                    .attributes
                    .iter()
                    .any(|&(k, _)| k.split('=').next().unwrap_or(k) == key_part)
                || !attr_insert
                    .to_ascii_lowercase()
                    .starts_with(&trailing_lower)
            {
                continue;
            }
            items.push(json!({
                "label": attr_insert,
                "kind": 10,
                "detail": attr_desc,
                "insertText": attr_insert
            }));
        }
    }

    Some(items)
}

pub(super) fn fence_hover(text: &str, cursor: usize, index: &Utf16Index<'_>) -> Option<Value> {
    let cursor = cursor.min(text.len());
    let line_start = text[..cursor].rfind(['\r', '\n']).map_or(0, |pos| pos + 1);
    if is_inside_open_fence(text, line_start) {
        return None;
    }
    let raw_end = text[cursor..]
        .find(['\r', '\n'])
        .map_or(text.len(), |pos| cursor + pos);
    let line = &text[line_start..raw_end];
    let trimmed_len = line.len();
    let (info_rel_start, after_marker) = parse_fence_opener(line)?;
    let after_ws = after_marker.trim_start();
    let (lang, _) = split_first_word(after_ws)?;
    let spec = lookup_spec(lang)?;

    let lang_rel_start = info_rel_start + (after_marker.len() - after_ws.len());
    let span_start = line_start + lang_rel_start;
    let span_end = line_start + trimmed_len;

    Some(json!({
        "contents": {
            "kind": "markdown",
            "value": format_spec_markdown(spec)
        },
        "range": index.span_to_range(span_start, span_end)
    }))
}

fn is_inside_open_fence(text: &str, target_line_start: usize) -> bool {
    let before = &text[..target_line_start.min(text.len())];
    let mut fence: Option<(u8, usize)> = None;
    for seg in before.split('\n') {
        for raw_line in seg.split('\r') {
            if let Some((fc, width)) = fence {
                let bytes = raw_line.as_bytes();
                let mut indent = 0usize;
                while indent < bytes.len() && indent < 3 && bytes[indent] == b' ' {
                    indent += 1;
                }
                let run = bytes[indent..].iter().take_while(|&&b| b == fc).count();
                if run >= width && raw_line[indent + run..].trim().is_empty() {
                    fence = None;
                }
            } else if parse_fence_opener(raw_line).is_some() {
                let trimmed = raw_line.trim_start_matches(' ');
                let fc = trimmed.as_bytes()[0];
                let width = trimmed.bytes().take_while(|&b| b == fc).count();
                fence = Some((fc, width));
            }
        }
    }
    fence.is_some()
}

fn parse_fence_opener(line: &str) -> Option<(usize, &str)> {
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() && i < 3 && bytes[i] == b' ' {
        i += 1;
    }
    let marker = *bytes.get(i)?;
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let marker_start = i;
    while i < bytes.len() && bytes[i] == marker {
        i += 1;
    }
    if i - marker_start < 3 {
        return None;
    }
    let after = &line[i..];
    if marker == b'`' && after.contains('`') {
        return None;
    }
    Some((i, after))
}

fn split_first_word(text: &str) -> Option<(&str, &str)> {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    match trimmed.find(char::is_whitespace) {
        Some(idx) => Some((&trimmed[..idx], trimmed[idx..].trim_start())),
        None => Some((trimmed, "")),
    }
}

fn lookup_spec(lang: &str) -> Option<&'static FenceSpec> {
    FENCE_SPECS
        .iter()
        .find(|spec| spec.language.eq_ignore_ascii_case(lang))
}

fn has_attr_key(existing: &str, key: &str) -> bool {
    existing.split_whitespace().any(|tok| {
        tok.split('=')
            .next()
            .is_some_and(|k| k.eq_ignore_ascii_case(key))
    })
}

fn format_spec_markdown(spec: &FenceSpec) -> String {
    let heading = if spec.requires_preview {
        format!("**`{} preview`**", spec.language)
    } else {
        format!("**`{}`**", spec.language)
    };
    let preview_note = if spec.requires_preview {
        "Requires explicit `preview` flag (bare fences remain ordinary code blocks)."
    } else {
        "Renders directly without a `preview` flag."
    };
    let mut md = format!("{heading}\n\n{}\n\n{preview_note}", spec.summary);
    if !spec.attributes.is_empty() {
        md.push_str("\n\n**Options:**");
        for &(attr, desc) in spec.attributes {
            md.push_str(&format!("\n- `{attr}`: {desc}"));
        }
    }
    md
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_and_asyncapi_do_not_require_preview_and_new_specs_exist() {
        let csv_items = fence_completions("```cs", 5).expect("csv completion");
        let csv_labels: Vec<&str> = csv_items
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        assert!(csv_labels.contains(&"csv"), "{csv_labels:?}");
        assert!(!csv_labels.contains(&"csv preview"), "{csv_labels:?}");

        let async_items = fence_completions("```async", 8).expect("asyncapi completion");
        let async_labels: Vec<&str> = async_items
            .iter()
            .filter_map(|item| item["label"].as_str())
            .collect();
        assert!(async_labels.contains(&"asyncapi"), "{async_labels:?}");
        assert!(
            !async_labels.contains(&"asyncapi preview"),
            "{async_labels:?}"
        );

        for (lang, expect_preview) in [
            ("adr", false),
            ("dbml", false),
            ("browser", false),
            ("tsv", false),
            ("icalendar", true),
            ("typst", true),
            ("ttl", true),
            ("http-exchange", true),
        ] {
            let spec = lookup_spec(lang).unwrap_or_else(|| panic!("missing FenceSpec for {lang}"));
            assert_eq!(
                spec.requires_preview, expect_preview,
                "wrong preview flag for {lang}"
            );
        }
    }

    #[test]
    fn ignores_completion_and_hover_on_closing_fence_line() {
        let doc = "# Heading\n\n```rust\nfn main() {}\n```";
        let closing_end = doc.len();
        assert_eq!(fence_completions(doc, closing_end), None);
        assert_eq!(fence_hover(doc, doc.len() - 1, &Utf16Index::new(doc)), None);

        let nested_like = "````markdown\n```csv\n````";
        let inner_line_end = "````markdown\n```csv".len();
        assert_eq!(fence_completions(nested_like, inner_line_end), None);
        assert_eq!(
            fence_hover(
                nested_like,
                inner_line_end - 2,
                &Utf16Index::new(nested_like)
            ),
            None
        );
    }
}
