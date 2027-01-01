---
title: Diagrams, Charts, and Specification Fences
description: Mermaid, PlantUML, charts, maps, grammars, compliance (OSCAL/CSAF/SLSA), Akoma Ntoso/CSVW/JSON-LD, Arazzo, OpenSLO, CloudEvents, A2A, MCP, AI BOM, and previews.
lang: en
section: Reference
---

# Diagrams, Charts, and Specification Fences

Back to [README](../README.md) · [soraneMark 記法完全ガイド (日本語)](sorane-mark-guide.md).

## Diagrams and specification fences

Put a diagram or specification directly inside a Markdown code fence.
`alt="..."` sets the accessible name of a rendered image.

````markdown
```mermaid alt="申請から受付までの流れ"
flowchart LR
  A["申請"] --> B["受付"]
```

```plantuml alt="受付のやりとり"
@startuml
actor Applicant
participant "窓口" as Desk
Applicant -> Desk: 申請
Desk --> Applicant: 受付番号
@enduml
```
````

| Fences | Output |
| --- | --- |
| `mermaid`, `plantuml` / `puml`, `dot` / `graphviz`, `d2`, `c4` | Static theme-styled diagrams (Mermaid, DOT, D2, C4; PlantUML via supported subset) supporting `caption=` and `source=full`. |
| `bpmn`, `bpmn-yaml`, `structurizr` | BPMN 2.0 XML uses the first DI view (events, gateways, subprocesses, call activities, data/annotations, sequence/message/association flows). `bpmn-yaml` and `structurizr` JSON/DSL arrange workflows and C4 landscape, context, container, component, deployment, and dynamic views with theme colors, technology badges, containment boundaries, `caption=`, and `source=full`. |
| `chart`, `wavedrom`, `dbml`, `protobuf` / `proto`, `graphql`, `cargo-metadata`, `go-mod-graph`, `package-lock`, `markdown-outline`, `json-mindmap` | Theme-styled charts, waveform diagrams, schema diagrams, and dependency/outline graphs supporting `caption=` and `source=full`. Add `diagram` to `sql-ddl`, `openapi`, `json-schema`, `json`, or `markdown` / `md` to render ER/class/mindmap SVGs instead of HTML or plain code. YAML and CSV `chart` fences support column, bar, line, area, pie, doughnut, radar, scatter, histogram, heatmap, box plots, `waterfall`, `funnel`, `sankey`, `treemap`, `sunburst`, `gauge`, `bullet`, `candlestick` / `ohlc`, `gantt`, `timeline`, `calendar`, `stat` / `kpi`, `chord`, `tree`, `graph`, `polar` / `radial-bar`, `parallel`, `theme-river` / `streamgraph`, and `wordcloud`, `null`/empty gaps, plus `type=`, `title=`, `subtitle=`, `x_title=`, `y_title=`, `unit=`, `legend=`, `smooth=`, and `values=`. |
| `otel-trace preview`, `trace-waterfall` | Theme-colored OpenTelemetry distributed trace waterfall from OTLP JSON or compact YAML/JSON spans (`service=`, `width=`, `layout=svg \| tree \| table \| source`, `source=full`). |
| `geojson`, `topojson` | Static Web Mercator maps of points, lines, and polygons with holes, `simplestyle-spec` feature properties, theme palettes, background geometry, readable labels, legend, `scale=true`, `north=true`, `attribution=` / `caption=`, and `source=full`. |
| `gpx preview` | Route and track maps with waypoints (`labels=false`, `legend=true`, `scale=true`, `north=true`, `attribution=` / `caption=`, `source=full`), plus a themed elevation profile showing midpoint gridlines, ascent/descent gain/loss totals, and area shading. |
| `icalendar preview` | Event tables for an explicit date range and display timezone, plus `layout=tree \| table \| source` and `source=full` with `STATUS` and `DESCRIPTION`. |
| `jsoncanvas` | Theme-styled static SVG with text, groups, labeled references, colored arrowheads, self-loops, and label-fitted bounds, or `layout=svg \| tree \| table \| source`, `caption=`, and `source=full`. |
| `turtle preview` / `ttl preview`, `ntriples preview` | RDF triple tables or a SKOS vocabulary (`altLabel`, `notation`, symmetric `related`, schemes, `narrower`), with `layout=tree \| table \| source` and `source=full`. |
| `turtle preview view=shacl` | SHACL node shapes, property paths, cardinality, and constraints. |
| `abnf preview`, `ebnf preview`, `regex preview` | Theme-styled railroad SVGs (`rule=RuleA,RuleB` for ABNF and ISO/W3C EBNF; `/pattern/flags`, named groups, and character classes for `regex preview`), with `layout=diagram \| source` and `source=full \| none`. |
| `cddl preview` | RFC 8610 CDDL schema rules table, undefined/unused/duplicate rule audits, and themed rule-dependency SVG diagrams via `layout=diagram` (`rule=`, `alt=`, `caption=`, `source=full`). |
| `amendment`, `law-diff` | New/old comparison tables (新旧対照表) with grapheme-level `<ins>` / `<del>` diffs (`order=after-first \| before-first`, `diff=false`, `layout=table \| tree \| source`, `source=full`). |
| `egov-law preview`, `law-provision preview` | DTD-safe e-Gov Law XML and structured YAML/JSON legal provisions with hanging-indent typography (`article=`, `layout=provision \| table \| tree \| source`, `source=full`). |
| `akoma-ntoso preview` / `akn preview`, `csvw preview`, `json-ld preview` / `jsonld preview` | DTD-safe OASIS Akoma Ntoso 3.0 legislative trees (including FRBR metadata and UK `section`/`subsection` hierarchies; `article=`), W3C CSVW `TableGroup`/`Table` column/key schemas (`table=`), and W3C JSON-LD 1.1 `@context`/`@graph`/`@reverse` tables (`type=`, `id=`) with static structural audits. |
| `asyncapi preview`, `arazzo preview`, `openapi-overlay preview`, `openrpc preview` | AsyncAPI 3.x operations/channels/payloads (`operation=`, `channel=`, `tag=`), OpenAPI Arazzo 1.x multi-step API workflows (`workflow=`, SVG via `layout=diagram`), OpenAPI Overlay 1.0 JSONPath actions, and OpenRPC 1.x JSON-RPC methods (`method=`). |
| `table-schema preview` | A data dictionary for tabular files with fields, missing values, and keys. |
| `incident` / `postmortem` | Chronological incident tables and SVG timelines by system from YAML/JSON, CSV, or JSONL with `format=events\|csv\|jsonl`, `system=`, and `lang=ja`. |
| `stix preview` | STIX 2.1 JSON bundle tables and disclosure trees for reports, indicators, observed data, sightings, and local references (`report=`). |
| `cyclonedx preview`, `spdx preview`, `vex preview`, `osv preview`, `sarif preview`, `sigma preview` | Software/cryptographic SBOMs (`cyclonedx`, incl. CBOM 1.6/1.7 PQC readiness metadata such as `nistQuantumSecurityLevel`/`classicalSecurityLevel`/`curve`/`mode`/`padding`; `spdx`), OpenVEX advisories (`vex`), OSV Schema advisories with CVSS scoring (`osv`; `ecosystem=`, `package=`), SARIF 2.1.0 static findings (`sarif`), and Sigma detection rules with MITRE ATT&CK extraction (`sigma`). |
| `oscal preview`, `csaf preview` / `csaf-vex preview`, `slsa preview` / `in-toto preview` / `intoto preview` | NIST OSCAL 1.x (Catalog, Profile, Component Definition, SSP, Assessment Results, POA&M; `kind=`, `status=`), OASIS CSAF 2.0 VEX with recursive `product_tree` and CVSS (`status=`, `product=`), and in-toto/DSSE/SLSA Provenance & VSA (`subject=`) with compliance and provenance audits. |
| `openslo preview`, `cloudevents preview` / `cloudevent preview`, `a2a-card preview` / `agent-card preview`, `mcp-tools preview` / `mcp preview`, `aibom preview` / `ml-bom preview` | Cloud-native OpenSLO v1 multi-doc SLO bundles (`kind=`, `service=`), CNCF CloudEvents 1.0 envelopes (`type=`, `subject=`), A2A Agent Cards (`skill=`), MCP server tools/resources/prompts (`tool=`), and CycloneDX ML-BOM / SPDX 3.0 AI / Model Cards (`kind=`) with static governance and safety audits. |
| `har preview`, `http-exchange preview` | HAR 1.2 recordings, structured YAML/JSON HTTP exchanges, and raw HTTP/1.1 transcripts with automatic secret masking (`method=`, `status=200 \| 2xx`, `headers=false`, `mask=false` to unmask, `layout=tree \| table \| source`, `source=full`). |
| `ansi preview`, `asciicast preview` | A selectable, styled terminal snapshot (including dim text), optional `meta=true` summary, and `source=full`. |
| `bibtex preview`, `csl-json preview` | A numbered bibliography with links from inline citations. |
| `typst preview` | Static SVG of a Typst document fragment with the optional native compiler. |
| `ascii-art`, `aasvg`, `ditaa`, `rfc-diagram`, `svgbob`, `tree` / `filetree`, `packet`, `bitfield` | Static diagrams from text using the ASCII renderer (`caption=`, `source=full`; `svgbob` uses theme colors), plus themed bit-ruler, YAML/JSON, or compact bit-range `packet` / `bitfield` SVGs (`bits=`, `msb=`). |
| `jwt preview`, `jwks preview`, `sd-jwt preview`, `cose preview` / `cwt preview`, `did preview` / `did-doc preview`, `vc preview` / `verifiable-credential preview`, `x509 preview` / `pem preview` / `csr preview` | Unverified static inspection of JWTs, JWKS, RFC 9901 SD-JWTs (SHA-256 disclosure matching and KB-JWT `sd_hash` checks), RFC 9052/8392 CBOR COSE/CWT messages, W3C DID Core 1.0 Documents (`method=`), Verifiable Credentials 1.1/2.0, and pure-Rust X.509 certificates / PKCS#10 CSRs with FIPS 203/204/205 PQC OID recognition and automatic private-key PEM redaction (`mask=`, `redact=`, `kid=`, `kty=`, `use=`). |
| `cron preview`, `crontab preview` | Crontab / YAML schedule validation, English summaries, and deterministic next UTC run timestamps (`from=`, `count=1..10`, `seconds=true`). |
| `dotenv preview` / `env preview`, `ini preview`, `properties preview` | Configuration tables with automatic secret masking (`mask=false` to unmask, `prefix=`, `section=`). |
| `prometheus preview`, `openmetrics preview`, `prom-rules preview` / `prometheus-rules preview`, `otel-collector preview` | Prometheus/OpenMetrics samples (`metric=`, `type=`), Prometheus alerting/recording rules (`group=`, `severity=`), and OpenTelemetry Collector pipelines (`pipeline=`, SVG via `layout=diagram`). |
| `json-patch preview`, `json-merge-patch preview` | RFC 6902 / RFC 7396 operation validation and in-memory target simulation (`op=`, `layout=tree \| table \| source \| json`). |
| `github-actions preview`, `gitlab-ci preview`, `docker-compose preview` | CI workflow jobs/steps (`github-actions`, `gitlab-ci`; SHA pinning & secret masking) and Compose services, ports, volumes, and masked environments (`job=`, `stage=`, `service=`, `mask=`), all supporting themed SVG DAG/service diagrams via `layout=diagram`. |
| `tfplan preview`, `terraform-plan preview` | Terraform plan JSON/YAML summary with action counts, attribute diffs, `replace_paths`, `(known after apply)`, and sensitive value masking (`action=`, `noop=true`, `mask=`, `layout=table \| tree \| source \| json`, `source=full`). |
| `k8s preview`, `kubernetes preview`, `aws-iam preview` / `iam-policy preview` | Multi-document Kubernetes YAML/JSON and `List` previews (`kind=`, `namespace=`, `mask=`, SVG topology via `layout=diagram`) and AWS IAM / S3 / SCP policy statement tables with least-privilege wildcard audits (`effect=`, `action=`, `layout=table \| tree \| source`, `source=full`). |
| `csp preview` | Content Security Policy directive breakdown and static security findings including `Report-Only`, duplicate directives, unquoted keywords, `'unsafe-inline'`, and missing `object-src`/`base-uri` (`directive=`, `layout=table \| tree \| source`, `source=full`). |
| `dns preview`, `zonefile preview`, `wireguard preview` / `wg preview`, `ssh-config preview` | RFC 1035 / BIND master zones (`type=`, `name=`), WireGuard configs with automatic `PrivateKey`/`PresharedKey` redaction and SVG peer topology (`layout=diagram`), and OpenSSH client configs with hardening audits (`host=`). |
| `dockerfile preview`, `containerfile preview` | Multi-stage Dockerfile / Containerfile preview with BuildKit heredoc skipping, `ENV`/`ARG` secret masking, unpinned base image warnings, final-stage root checks, remote `ADD`, and `HEALTHCHECK` checks (`stage=`, `mask=`, `layout=table \| tree \| source`, `source=full`). |
| `systemd preview`, `systemd-unit preview` | systemd unit directive parser with `Environment=` masking and `[Service]` hardening audits (`User=`, `NoNewPrivileges=`, `ProtectSystem=`, `PrivateTmp=`, `ExecStart=`, `section=`, `mask=`, `layout=table \| tree \| source`, `source=full`). |
| `nginx preview` | Nginx configuration block preview (`server`, `location`, `upstream`) with static audits for `autoindex on`, legacy `ssl_protocols`, `server_tokens`, `alias` path traversal traps, `add_header` overrides, and plaintext `proxy_pass` (`server=`, `layout=table \| tree \| source`, `source=full`). |
| `robots preview`, `robots-txt preview`, `security-txt preview` / `security.txt preview` | RFC 9309 `robots.txt` agent rule grouping (`agent=`) and RFC 9116 `security.txt` field/OpenPGP clearsign/HTTPS/Expires compliance audits (`layout=table \| tree \| source`, `source=full`). |
| `sitemap preview` | DTD-safe XML `urlset` / `sitemapindex` preview with HTTPS, duplicate `<loc>`, multi-host, `<priority>`, and `<changefreq>` audits (`limit=1..500`, `host=`, `layout=table \| tree \| source`, `source=full`). |
| `vpat`, `acr` | Accessibility Conformance Reports (WCAG 2.1/2.2 and JIS X 8341-3) with compliance rate summaries and non-conformance/remarks audits (`level=`, `status=`, `layout=table \| tree \| source`, `source=full`). |
| `graphql preview` | Pure-Rust GraphQL schema SDL and executable operation preview (`type=`, `kind=`; bare `graphql` keeps rendering a class diagram). |
| `rss preview`, `atom preview` | DTD-safe RSS 2.0 / 1.0 and Atom 1.0 feed tables with stripped HTML summaries (`limit=1..200`, `category=`). |
| `browser html` / `window html`, `browser` / `window` | An HTML/CSS or text mockup rasterized as PNG with a transparent default canvas (`width` and `height` control the viewport, `annotate=true` overlays `[data-spec-id]` badges, plus `caption=`). |
| `svg`, `qr` / `qrcode`, `link` / `url` | SVG image (`caption=`, `source=full`), QR code image (`size=64..1024`, `ec=L\|M\|Q\|H`, `transparent=none\|light\|white\|dark\|black`, `caption=`, `source=full`), a plain link, or a link card. |
| `policy`, `policy-list`, `policy-refs`, `sheet` / `overview-sheet` / `policy-sheet`, `era-timeline` / `policy-timeline`, `annotated-image` / `callout-image` | Single-source requirement/policy catalogs cross-referenced via `@policy:ID`, 2D executive sheets with embedded comparisons/charts, milestone timelines, and pinned callout images. |
| `openapi`, `json-schema`, `gherkin`, `decision-table`, `dmn`, `traceability`, `sql-ddl`, `csv`, `tsv` | HTML previews. Select operations, scenarios, decisions, requirements and SQL tables with `operation=`, `tag=`, `decision=`, `status=` and `table=`. Use `layout=tree`, `layout=table` (default) or `layout=source`, plus `source=full` and `title=`. |
| `ui-spec`, `raci`, `slo`, `adr`, `network-matrix`, `iam-matrix`, `terms`, `conformance` and related aliases | HTML rows, tables, and disclosure views for structured YAML or JSON, supporting `title=`, `layout=tree \| table \| source`, and `source=full`. |

Generated diagrams, charts, maps, document previews, and unauthored browser/window
mockup backgrounds use transparent canvases by default. Source-defined colors
such as DOT's `bgcolor`, Typst's `page(fill: ...)`, and explicit CSS `body`
backgrounds paint the canvas. QR symbols keep an opaque white quiet zone by
default (`transparent=none`), or support `transparent=light` (`white`) to make
light modules and the quiet zone transparent on bright surfaces and
`transparent=dark` (`black`) to punch out dark modules transparently over dark
surfaces. Raw `svg` fences keep their supplied fills.

### Checking requirement references

A `:::requirement` definition owns the public `#req-…` link even if a
`traceability` matrix appears earlier in the same chapter. If the chapter
has no definition, the first visible table row or disclosure entry keeps
that link. Subsequent rows receive distinct local IDs. Use `[[req:PUB-01]]`
or `#req-PUB-01` when linking to a requirement.

Use `check_traceability` in Rust, `check_traceability_json` in Wasm, or
`checkTraceabilityJson` with the split loader. Supply the body of a
`traceability` fence and a map from the path in each reference to its source text.
For example, `adr/intake.md#ADR_014` checks an explicit heading ID in the
selected Markdown, and `acceptance.feature#REQ_014` checks a tag on a Gherkin
scenario or on its enclosing rule or feature. An empty `tests` array in
the result identifies a requirement with no declared test.

```sh
sorane-render --check-traceability targets.json requirements.yaml
```

`targets.json` contains Markdown and Gherkin strings keyed by their exact
paths. A path absent from the map reports `unchecked`. A supplied target
can report `found`, `missing_fragment`, or `invalid_target`. Malformed
references report `invalid_reference`. The checker uses only the supplied
sources. The usual document renderer continues to display the declared
references in the publication.

### Link cards and standards lists

A single URL in a `link` or `url` fence renders as a plain link. To show a
card, supply a YAML mapping with `url` and optional `title` and `description`.
The fence attribute `title=` takes precedence. Mark shows the destination
and generates a QR code locally for absolute HTTP and HTTPS URLs that fit
in a QR symbol. It never fetches the page.

~~~markdown
```link
url: https://example.org/guide
title: Application guide
description: How to apply and check the status of a request
```

```terms
- id: T-1
  term: Receipt
  definition: Confirmation that the application was received
```
~~~

`terms` / `glossary` and `references` / `normative-refs` also accept a
nonempty YAML or JSON list of records. Each field becomes a column in order
of first appearance. Missing fields leave empty cells. Use `layout=tree` for
expandable entries or `source=full` to include the original data.

### Statistical, financial, hierarchy, and schedule charts

Keep the existing `chart` fence and choose the data shape with `type`.

| Type | Values |
| --- | --- |
| `scatter` | `[x, y]` pairs in each series |
| `histogram` | Raw numeric samples and optional `bins` from 1 to 100 |
| `heatmap` | Categories across columns and one named series per row |
| `boxplot` | Categories with `[min, q1, median, q3, max]` in each series |
| `waterfall` | `steps: [{ label, value, total }]` (or `categories` + `series` + `totals`) |
| `funnel` | `steps`/`stages: [{ label, value }]` (or `categories` + `series`, optional `sort: ascending`) |
| `sankey` | `links: [{ source, target, value }]` and optional `nodes: [{ name, color }]` |
| `treemap`, `sunburst` | `items`/`tree: [{ name, value, children, color }]` (or `categories` + `series`) |
| `gauge` | Single `value` (or 1–6 scalar series for multi-ring), optional `min`/`max`, `thresholds`, `unit` |
| `bullet` | `bullets: [{ name, value, target, ranges, min, max }]` |
| `candlestick`, `ohlc` | `candles: [{ label, open, high, low, close }]` (or `[open, close, low, high]` series) |
| `gantt` | `tasks: [{ name, start, end, row, category, progress }]` using ISO dates or numbers (inside `chart`) |
| `timeline` | `periods: [{ label, events, section, color }]` with natural automatic height |
| `calendar` | `days: [{ date, value }]` with optional `start_date`, `end_date`, `min`, `max`, `thresholds` |
| `stat`, `kpi` | `items`/`cards: [{ label, value, value_text, unit, delta, delta_label, sparkline }]` with `columns`, `sparkline_type` |
| `chord` | Bidirectional `links: [{ source, target, value }]` and optional `nodes`, `link_gradient`, `link_opacity` |
| `tree` | Nested `items`/`tree: [{ name, value, children, color }]` with `orient`, `layout`, `edge_shape` |
| `graph` | Network `nodes: [{ name, value, category, color }]` and `links`, optional `layout: force \| circular` |
| `polar`, `polar-bar`, `radial-bar` | Categories + series (supports `stacked-*`, `category_axis`, `round_cap`, `start_angle`) |
| `parallel`, `parallel-coordinates` | Dimension names in `categories` and one numeric vector per record in `series` |
| `theme-river`, `streamgraph` | Time steps in `categories` and non-negative flows in `series` |
| `wordcloud`, `word-cloud` | `words: [{ name, value, category, color }]` (or `categories` + `series`) |

- `otel-trace preview` and `trace-waterfall` accept OTLP JSON (`resourceSpans`)
  or compact YAML/JSON (`spans: [{ id, parent, service, name, start_ms, duration_ms, status, attributes }]`).
  They draw a hierarchical, theme-colored SVG waterfall with `service=`
  filtering, `width=480..1600`, and `layout=svg | tree | table | source`.

~~~markdown
```chart alt="Processing time and request count"
type: scatter
title: Processing time and request count
series:
  - Service desk: [[10, 2], [15, 4], [20, 5]]
```
~~~

### GPX, iCalendar, and JSON Canvas

- For `gpx preview`, paste the GPX XML in the fence body. The default
  `view=both` draws the route map and, when available, the elevation profile.
  `view=map` and `view=profile` select one view. The profile uses cumulative
  distance along each route or track segment and shows a break at missing
  elevations or between segments. The map accepts `labels=false`,
  `legend=true`, and `attribution="…"`.
- For `icalendar preview`, use `from=YYYY-MM-DD to=YYYY-MM-DD` with an exclusive
  end up to 366 days later. Set `timezone=Asia/Tokyo` or another time-zone
  identifier to display timed events in that zone. UTC is the default.
  Floating events retain their local clock and all-day events retain their
  calendar dates. Recurrences honor excluded and added dates and event
  overrides. Canceled, private, and confidential events are omitted from the
  table. The fence renders up to 512 occurrences, and secondly or minutely
  rules require an explicit `COUNT` of 512 or fewer.
- For `jsoncanvas`, paste the JSON Canvas document in the body. The diagram
  keeps the node stacking order and positions, edge sides, arrows, labels, and
  resolved document theme colors. Markdown text nodes show their text and list
  markers. File and link nodes show their reference labels, and group nodes show
  their label and outline. Supports `layout=svg | tree | table | source`,
  `caption="…"`, `source=full`, up to 256 nodes, and up to 512 edges.

See the [shared publication fixture](../tests/fixtures/compatibility/data-publication.md)
for complete examples. Failed previews keep their original fenced source.

### RDF, terminal screens, and references

- Turtle and N-Triples accept up to 512 triples and 512 KiB of expanded
  triples or table markup, plus `layout=tree | table | source`, `source=full`,
  and `title=…`. Use `base=…` to supply a base IRI for relative Turtle
  identifiers. With `view=skos lang=ja`, the table and disclosure views show
  preferred and alternative labels, notations, definitions, broader and
  narrower hierarchy links, symmetric `related` concepts, and concept
  schemes (`inScheme`, `topConceptOf`, `hasTopConcept`). Label selection tries
  an exact language tag, then the primary language, then untagged text, then
  the first available text.
- ANSI accepts real ESC bytes and the written forms `\x1b` and `\u001b`.
  Use `cols=… rows=…` to set the screen size. Asciicast accepts v2 and v3
  recordings, honors resize events, and shows the visible screen after the
  final event or at `at=SECONDS`. It displays up to 160 columns by 80 rows.
  The stylesheet renders a fixed 16-color palette (plus `term-dim` styling),
  with 256-color and RGB values mapped to the nearest palette color. Add
  `meta=true` for a format/dimensions/duration/shell metadata summary and
  `source=full` for a collapsed source copy.
- `diff preview` / `patch preview` display a file/addition/deletion stats
  summary (`stats=false` to hide) and support `layout=table | tree | source`
  plus `source=full`. `vtt preview` / `webvtt preview` / `srt preview` fall back
  to the WebVTT header title and support `speaker=…`, `ids=true` /
  `chapters=true`, `<c.class>` highlight spans, `layout=table | tree | source`,
  and `source=full`.
- Use `bibtex preview` or `csl-json preview` in the first block after front
  matter for a complete list. The Sorane numeric style shows up to 128 entries in input
  order. Use `{{cite:Guide#12; Survey}}` for citation links and
  `::: bibliography` to place the list. The list otherwise appears at the
  end of the document, including uncited entries. Later bibliography
  fences stay as source examples in this mode. See [Figure numbers and citations](editions-and-publication.md#figure-numbers-and-citations)
  for first-use numbering and external sources.

See [RDF, BibTeX and terminal examples](../tests/fixtures/compatibility/linked-data-and-references.md)
and the [CSL-JSON example](../tests/fixtures/compatibility/csl-publication.md).

### Grammars and machine-readable specifications

- `abnf preview` renders RFC 5234 rules and RFC 7405 string literals as
  a theme-styled railroad diagram. It joins incremental `=/` alternatives using
  case-insensitive rule names and labels the repetition bounds. Use
  `rule=RuleA,RuleB` to select one or more rules, `alt=…` to name the
  diagram, `layout=diagram | source`, and `source=full | none` (the original
  fence disclosure is shown by default). Groups and options are limited to
  32 levels, and the diagram to 1,024 grammar nodes.
- `asyncapi preview` reads AsyncAPI 3.0 or 3.1 in YAML or JSON. It shows
  operation direction, channel address, message content type, payload and header
  fields (including nested objects, arrays of objects, `allOf` composition,
  constraints, and `format`), and examples. Select by `operation=…` or
  `channel=…`, using the channel identifier or address. Local JSON Pointers
  are expanded and unresolved references appear as text. The plain
  `asyncapi` fence continues to render a generic specification table.
- `table-schema preview` reads a Frictionless Table Schema descriptor.
  It displays fields in declared order, including types, descriptions,
  required status, field or table missing-value markers, and key mappings.
- `cyclonedx preview` reads CycloneDX 1.6 or 1.7 JSON. Its default disclosure
  view shows the BOM overview and expandable software, cryptography, and
  dependency sections. A section with one record opens the record by default
  when it is the only section. Use `view=components`, `view=crypto`, or
  `view=dependencies` to filter the structured preview. In the disclosure view,
  `source=full` adds a collapsed copy of the entire input JSON. `layout=json`
  shows the input as code. Use `layout=table` for the tabular output. For
  CBOM entries carrying `nistQuantumSecurityLevel`, the preview also displays
  extended algorithm/material metadata and summarizes quantum-safe vs.
  quantum-vulnerable assets. Inputs
  may contain up to 256 KiB and 6,000 lines. Structured previews support
  512 components and 2,048 displayed dependency edges.
- `turtle preview view=shacl` displays SHACL Core shapes and paths as
  tables. It groups properties by their owners and shows target declarations,
  cardinality, selected constraints, and descriptions. Use `lang=…` to
  select names and descriptions as in the SKOS table. Paths can include
  sequences, alternatives, inverse links, and repetition. The tables
  document the constraints in the fence for readers.
- `openapi`, `json-schema`, `gherkin`, `decision-table`, `dmn`, `traceability`,
  `sql-ddl`, `asyncapi preview`, `table-schema preview`,
  `turtle preview view=shacl`, and structured YAML/JSON specification blocks
  default to `layout=table` and also accept `layout=tree` (responsive
  disclosure view), `layout=source` (source code preview), and `source=full`
  (appending a collapsed original source disclosure). `decision-table` supports
  rule `annotation` / `note` and `description`; `traceability` supports
  `status`, `owner`, `notes`, and `status=` filtering; `openapi` and
  `json-schema` also expand formats, nullable/array types,
  `oneOf`/`anyOf`/`allOf` combinators, nested objects, and schema constraints.
- `sarif preview` reads SARIF 2.1.0 JSON logs up to 256 KiB and 6,000 lines.
  It summarizes tool drivers and severity counts and shows findings and rule
  metadata (`view=findings | rules | all`, `level=`, `rule=`, `layout=tree | table | source | json`,
  `source=full`).
- `spdx preview` reads SPDX 2.x JSON SBOMs up to 256 KiB and 6,000 lines,
  showing document metadata, packages with PURLs, files, and ID-resolved
  relationships (`view=all | packages | files | relationships`, `layout=tree | table | source | json`,
  `source=full`).
- `vex preview` reads OpenVEX JSON advisories (`affected`, `fixed`,
  `not_affected`, `under_investigation`), with `status=` filtering, product
  subcomponents, justifications, and `layout=tree | table | source | json`.
- `har preview` and `http-exchange preview` show HTTP requests, statuses,
  timings, headers (`headers=false` to omit), and body previews (`method=`,
  `status=200 | 2xx`, `layout=tree | table | source`, `source=full`).
  `http-exchange preview` accepts HAR 1.2 JSON, structured YAML/JSON
  exchanges, or raw HTTP/1.1 transcripts.

See the [shared specification fixture](../tests/fixtures/compatibility/semantic-publication.md).

### Legal, regex, infrastructure, security, and operations previews

Domain-specific specification and diagram previews render deterministically in pure Rust (with bounded inputs and DTD processing disabled on XML) and keep bare code blocks untouched unless explicitly opted in:

- **Legal & Amendment (`amendment` / `law-diff`, `egov-law preview` / `law-provision preview`)**:
  - `amendment` / `law-diff` accept YAML or JSON comparison lists (`article`, `before`, `after`, optional `note`) and bilingual aliases, emitting grapheme-level `<ins>` / `<del>` diffs. Japanese prose defaults to `order=after-first` (改正案先頭) while English defaults to `order=before-first` (`diff=false` disables inline diff tags; `layout=table | tree | source`, `source=full`).
  - `egov-law preview` and `law-provision preview` format DTD-safe e-Gov Law XML and structured YAML/JSON provisions with hanging-indent typography, `article=` selection (`1`, `2-4`), and `layout=provision | table | tree | source`.
- **Regular expressions (`regex preview`)**: Parses bounded regular expressions (including `/pattern/flags`, named groups `(?P<name>...)` / `(?<name>...)`, lookarounds, backreferences, and character classes) into themed railroad SVGs (`render_fence_svg` supported, `layout=diagram | source`, `source=full | none`).
- **Infrastructure & Security (`tfplan preview`, `k8s preview`, `csp preview`, `dns preview`)**:
  - `tfplan preview` / `terraform-plan preview` summarize Terraform plan JSON/YAML (`resource_changes`, `output_changes`), attribute diffs, `replace_paths`, `(known after apply)`, and automatically mask sensitive values unless `mask=false` (`action=`, `noop=true`, `layout=table | tree | source | json`).
  - `k8s preview` / `kubernetes preview` flatten multi-document YAML/JSON and `List` manifests, inspect container images/ports/resource limits/RBAC/Secrets, mask sensitive values by default (`mask=false` to unmask), and report warnings such as `:latest`/untagged images, `privileged`, `runAsUser=0`, missing resource limits, and wildcard RBAC (`kind=`, `namespace=`).
  - `csp preview` inspects `Content-Security-Policy:` and `Content-Security-Policy-Report-Only:` policies, classifying directives and flagging duplicates, unquoted keywords (`self`, `unsafe-inline`), `'unsafe-inline'` with/without nonce/hash/strict-dynamic, `'unsafe-eval'`, permissive sources (`*`, `http:`, `data:`), `frame-ancestors` ignored in Report-Only headers, and missing `default-src` / `object-src` / `base-uri` / `frame-ancestors` (`directive=`).
  - `dns preview` / `zonefile preview` parse RFC 1035 / BIND master zones (`$ORIGIN`, `$TTL`, multiline `( ... )`, quoted chunks, inherited owners; rejecting `$INCLUDE`), decode `SOA`, validate `A`/`AAAA`/`MX`/`SRV`/`CAA`, and audit SPF > 10 DNS lookup limits, `+all`, `DMARC`/`DKIM` tags, and `CNAME` apex/coexistence conflicts (`type=`, `name=`).
- **Servers, Containers & Web Crawl (`dockerfile preview`, `systemd preview`, `nginx preview`, `robots preview`, `sitemap preview`)**:
  - `dockerfile preview` / `containerfile preview` handle `# escape=`, continuations, and BuildKit heredocs, mask `ENV`/`ARG` secrets (`mask=false` to unmask), and flag unpinned base images, final-stage root execution, remote `ADD`, `curl|sh` pipelines, deprecated `MAINTAINER`, and missing `HEALTHCHECK` (`stage=`).
  - `systemd preview` / `systemd-unit preview` parse `[Section]` units with repeated keys and continuations, mask sensitive `Environment=` assignments (`mask=false` to unmask), and audit `[Service]` hardening (`User=`, `DynamicUser=`, `NoNewPrivileges=`, `ProtectSystem=`, `PrivateTmp=`, `ExecStart=` absolute paths, `Restart=`; `section=`).
  - `nginx preview` parse nested `http`/`server`/`location`/`upstream` blocks and flag `autoindex on`, legacy `ssl_protocols`, `server_tokens`, prefix `location` + trailing-slash `alias` path traversal hazards, child `add_header` overrides, and plaintext external `proxy_pass` (`server=`).
  - `robots preview` / `robots-txt preview` group consecutive RFC 9309 `User-agent:` blocks, extract sitemaps, and audit full-site `Disallow: /`, duplicate agent groups, orphan rules, `Crawl-delay`, and non-absolute Sitemap URLs (`agent=`).
  - `sitemap preview` validate DTD-safe XML `<urlset>` / `<sitemapindex>` documents and audit plaintext `http://` URLs, duplicate `<loc>`, multiple hosts, invalid `<priority>`, and invalid `<changefreq>` (`limit=1..500`, `host=`).

See [examples/domain-fences.md](../examples/domain-fences.md) and the [domain compatibility fixture](../tests/fixtures/compatibility/domain-fences.md).

### Compliance, open data, reliability, and AI agent fences

Machine-readable compliance, legislative, workflow, observability, and AI ecosystem previews follow the same opt-in `preview` convention, `layout=table | tree | source`, and `source=full` disclosure model:

- **Compliance & supply chain (`oscal preview`, `csaf preview` / `csaf-vex preview`, `slsa preview` / `in-toto preview` / `intoto preview`)**: Inspect NIST OSCAL catalogs/SSPs/POAMs (`kind=`, `status=`), OASIS CSAF 2.0 VEX product trees and CVSS scores (`status=`, `product=`), and in-toto/DSSE/SLSA provenance attestations (`subject=`).
- **Legislation, open data & API workflows (`akoma-ntoso preview` / `akn preview`, `csvw preview`, `json-ld preview` / `jsonld preview`, `arazzo preview`)**: Render DTD-safe Akoma Ntoso legislative hierarchies (`article=`), W3C CSVW schemas (`table=`), JSON-LD 1.1 entities (`type=`, `id=`), and Arazzo 1.x API workflows (`workflow=`). `arazzo preview layout=diagram` emits a themed pure-Rust SVG flow diagram (`alt=`, `caption=`) across both native builds and split-Wasm `themed_fence_html`.
- **Reliability & AI agents (`openslo preview`, `cloudevents preview` / `cloudevent preview`, `a2a-card preview` / `agent-card preview`, `mcp-tools preview` / `mcp preview`, `aibom preview` / `ml-bom preview`)**: Visualize multi-document OpenSLO bundles (`kind=`, `service=`), CloudEvents 1.0 envelopes (`type=`, `subject=`), A2A Agent Cards (`skill=`), MCP tool/resource/prompt catalogs (`tool=`), and CycloneDX ML-BOM / SPDX 3.0 AI / Model Cards (`kind=`) with static governance and credential audits.

See [examples/v05-machine-readable.md](../examples/v05-machine-readable.md) and the complete catalog in [soraneMark 記法完全ガイド (日本語)](sorane-mark-guide.md).

### Native Typst

Build the CLI with `--features typst-preview`. Use `typst preview` for
self-contained fragments, with optional `width=480` in points, `alt=…`,
and `caption=…`. The compiler reads the fence and the approved fonts without
network or source file access.
`SORANE_TYPST_FONTS` adds build-host font files using the platform path
separator, for example a CJK family used by `#set text(font: "…")`. The
renderer accepts up to four pages sized at most 2400 × 2400 pt, within the
shared 1 MiB image budget. The SVG embeds glyph outlines for the reader.
Typst evaluates scripting expressions without a CPU or memory step limit, so
hosts rendering untrusted `typst preview` blocks should isolate or time-bound
compilation.

Diagram fences are self-contained. Invalid input falls back to code and emits
an `invalid_fence` diagnostic. The supported diagram syntax does not cover
every Mermaid or PlantUML construct. PlantUML preprocessor directives and
external `src=` inputs are rejected. The browser mockup is a static raster
preview. Font availability can affect glyphs and line breaks.

For Mermaid diagrams, Mark renders with the Mermaid 13 engine (`oxmaid 0.9`),
covering all 34 Mermaid 13 diagram types—including `json` / `yaml` data diagrams,
`c4-beta`, `swimlane`, `layout: grid`, embedded diagrams (`mermaid id { ... }` inside
`flowchart` / `stateDiagram`), and `$$...$$` math labels—and resolves CSS custom
properties and CSS Color 5 expressions into static SVG attributes for browser-free
PDF/EPUB engines. Mark first parses the original source; if that fails, it can quote
bare `x-axis` categories in `xychart` and `xychart-beta`, or bare `id` and `text`
values in `requirementDiagram`, and falls back to ASCII placeholders for non-ASCII
`sankey` CSV if needed. The fence inventory and `source=full` retain the original
spelling.

The Wasm diagram renderer reads the JavaScript clock for Mermaid Gantt
charts. For reproducible output, use fixed task dates and `todayMarker off`.
Flowchart symbols that normally omit text keep a visible label when the
label differs from the node ID. Mark uses a circle for start, stop and
junction symbols and a rectangle for fork, hourglass and bolt symbols in
that case.

The default CLI and monolithic Wasm builds include the standard renderer
modules and browser mockups. Use
`--no-default-features --features standard-fences` for the compact CLI and
`--no-default-features --features wasm,standard-fences` for compact Wasm.
The `standard-fences` feature enables all renderer modules except
`browser-mockups`. Use `--no-default-features` alone for a core-only native
build, or add individual feature names from the module table. A fence whose
renderer is unavailable falls back to escaped source with an
`invalid_fence` diagnostic.
For further size reduction, Binaryen's `wasm-opt -Oz --strip-debug` can
optimize the `*_bg.wasm` file emitted by `wasm-bindgen`.

For static maps, use GeoJSON or TopoJSON longitude and latitude in degrees.
The viewport fits the supplied geometry. Web Mercator clamps latitudes to
±85.05112878°, and the largest gap between longitudes determines the map
seam. Include a feature with `"properties":{"role":"basemap"}` to draw
muted background geometry from the same fence. `properties.name` or
`properties.title` supplies labels, and `simplestyle-spec` properties
(`fill`, `fill-opacity`, `stroke`, `stroke-width`, `stroke-opacity`,
`marker-color`, `marker-size`) style individual features on top of theme
palettes. `labels=false` hides the visible labels, `legend=true` adds a
geometry legend, `scale=true` draws a geodesic scale bar, `north=true` adds a
north arrow, `attribution="…"` (or `caption="…"`) adds a caption below the image,
and `source=full` appends a collapsed copy of the source. Map sources
are limited to 2 MiB and 20,000 positions, counting both decoded and expanded
TopoJSON arcs.

With `operation=…`, OpenAPI shows the selected operation's parameters,
request content and response content. OpenAPI and JSON Schema follow
local JSON Pointer references up to 16 hops. Unresolved and external
references remain visible as text.

The Rust `render_fence(source, info)` API and Wasm `fence_html(source, info)`
export take the same fence contents and info string. `sorane-render --fences-json`
accepts an array of `{ "source": "...", "info": "..." }` objects and returns, in
order, an `html` result, an `error`, or null fields for an unknown fence.

To use the Rust fences in the Sites static build, install `sorane-render` from
this crate or set `SORANE_MARKUP_BIN` to the built binary. In `sorane.yaml`:

```yaml
build:
  diagrams:
    enabled: true
    native: true
```

`mermaid.mode: off` still disables Mermaid. With native fences enabled, diagrams
are embedded as images during the build and pages need no diagram script.


## Incident reports

See the [Japanese sample](../examples/security-incident.md) for chronology,
evidence, an impact diagram, and a sequence diagram.

- `incident format=events` accepts a YAML/JSON event array or an object with
  `events`, optional `title`, and optional `impact`. Use `format=csv` for
  a header row and `format=jsonl` for one event per line. The original
  `incident` / `postmortem` catalog table remains available without a format
  or diagram layout.
- Each event requires `time` (RFC 3339 with a UTC offset) and `summary`.
  Optional strings are `id`, `system`, `phase`, `certainty`, `precision`,
  and `evidence`. Timesketch-style `datetime`, `message`, and
  `timestamp_desc` are aliases for `time`, `summary`, and `phase`. Events
  are sorted by instant with stable ordering for ties. Their original
  offsets are displayed. `system=` selects one system by exact name.
- Use `layout=table` (default) or `layout=tree` for detail
  and `[[event:auth-01|Detection]]` to link to an event whose ID is
  `auth-01`. Use unique IDs across the document when it contains several
  timeline tables.
  `layout=diagram` draws an SVG with a lane per system and one row per
  event. Row spacing shows sequence. Add `table=true` to render the full
  event table with linkable rows below the diagram from the same data.
  Diagrams support up to 4 lanes and 16 events.
  Table and tree views accept up to 256 events within the fence size limit.
- `stix preview` accepts a STIX 2.1 JSON Bundle. The view uses the latest
  version per object ID in the bundle. `report=report--…` starts at that
  report and follows supported local references. References outside the
  bundle are listed. Long reference lists are abbreviated in the view.
  The preview separates observables, indicators, and
  sightings. Values and patterns render as text. This is a structural
  preview and source viewer. Inspect sharing markings before disclosure,
  particularly when using `layout=source` or `source=full`, which include
  the original bundle. The renderer does not resolve external references or
  interpret STIX indicator patterns.
  In `layout=tree`, the print stylesheet expands object fields and gives
  long values such as patterns and object IDs the full width of the entry.
  The HTML screen view retains its disclosure controls. Use `layout=table` for
  exporters that do not apply the stylesheet.

## Structured data previews

`preview(source, PreviewFormat)` returns an HTML table and its format.
The CLI takes `--format json|jsonl|yaml|toml|csv|tsv|xml`. The aliases
`ndjson`, `yml`, and `tab` are also accepted. With `--json` it serializes
the same result as the `preview_json(source, format)` Wasm export.

Use a format name followed by `preview` to embed one of these tables in Markdown.
An invalid preview falls back to escaped code and produces an
`invalid_structured_preview` diagnostic. The usual language-only fence
still renders as code.

````markdown
```json preview
{"id": 9007199254740993, "label": "窓口"}
```
````

- JSON preserves member order and number spelling. Paths start at `$` and use
  JSON Pointer escaping. JSONL skips blank lines and prefixes each path with
  the original one-based line number.
- YAML uses the same parsing profile as front matter and accepts single
  sequences and scalar roots. TOML follows the front matter value model.
- CSV and TSV use the first record as the header and show the original text
  values in each cell. Record widths must match the header.
- XML displays elements, text, and attributes, with expanded namespace names
  and sibling positions. DTD processing is disabled. XML names and values are
  displayed as text.
- Markdown structured preview fences also accept `title="…"`, `layout=table`
  (default), `layout=tree` (collapsible disclosure view), `layout=source`
  (source code view), and `source=full` (appending a collapsed copy of the
  original input).

The previews accept UTF-8 with an optional BOM. Each source is limited to
1 MiB, the rendered HTML to 2 MiB, the tree to 32 levels, and the table to 1,000
fields. CSV and TSV count each header and data cell toward that limit.

For specialized Japanese official XML formats (e-Gov, e-Tax, eLTAX, NTA deduction
certificates, MOJ registration, MynaPortal/FHIR, JP PINT, ISO 20022/ZEDI, JMA/L-Alert,
e-Gov Law XML, JPO, and CALS/EC), pure-Rust XSLT 1.0 form rendering, and ZIP package
support, opt in to the companion crate `sorane-xml` via
[Japanese Official XML and XSLT 1.0 Guide](https://github.com/sorane-dev/xml/blob/main/docs/gov-xml-guide.md).
