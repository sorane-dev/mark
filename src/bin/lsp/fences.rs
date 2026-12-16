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
        requires_preview: true,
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
        requires_preview: true,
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
];

pub(super) fn fence_completions(prefix: &str) -> Option<Vec<Value>> {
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
    let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
    let raw_end = text[cursor..]
        .find('\n')
        .map_or(text.len(), |pos| cursor + pos);
    let line = text[line_start..raw_end]
        .strip_suffix('\r')
        .unwrap_or(&text[line_start..raw_end]);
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
