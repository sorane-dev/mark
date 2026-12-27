// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use crate::{fence::attribute, inline::escape};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layout {
    Tree,
    Table,
    Source,
}

pub(crate) fn parse_layout(
    attrs: &str,
    default: Layout,
    json_alias: bool,
) -> Result<Layout, String> {
    match attribute(attrs, "layout").as_deref() {
        None => Ok(default),
        Some("tree") => Ok(Layout::Tree),
        Some("table") => Ok(Layout::Table),
        Some("source") => Ok(Layout::Source),
        Some("json") if json_alias => Ok(Layout::Source),
        Some(_) => Err(if json_alias {
            "expected layout=tree, table, or json"
        } else {
            "expected layout=tree, table, or source"
        }
        .into()),
    }
}

#[cfg(any(feature = "canvases", feature = "diagrams"))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SvgLayout {
    Svg,
    Tree,
    Table,
    Source,
}

#[cfg(any(feature = "canvases", feature = "diagrams"))]
pub(crate) fn parse_svg_layout(attrs: &str) -> Result<SvgLayout, String> {
    match attribute(attrs, "layout").as_deref() {
        None | Some("svg") => Ok(SvgLayout::Svg),
        Some("tree") => Ok(SvgLayout::Tree),
        Some("table") => Ok(SvgLayout::Table),
        Some("source") => Ok(SvgLayout::Source),
        Some(_) => Err("expected layout=svg, tree, table, or source".into()),
    }
}

pub(crate) fn parse_include_source(attrs: &str) -> Result<bool, String> {
    match attribute(attrs, "source").as_deref() {
        None => Ok(false),
        Some("full") => Ok(true),
        Some(_) => Err("expected source=full".into()),
    }
}

pub(crate) struct Entry {
    pub(crate) name: String,
    pub(crate) cells: Vec<Cell>,
}

pub(crate) enum Cell {
    Text(String),
    Fields {
        values: Vec<(String, String)>,
        #[allow(dead_code)]
        table_labels: bool,
    },
}

impl Cell {
    #[allow(dead_code)]
    pub(crate) fn table_text(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Fields {
                values,
                table_labels,
            } => values
                .iter()
                .map(|(key, value)| {
                    if *table_labels {
                        format!("{key}: {value}")
                    } else {
                        value.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" · "),
        }
    }
}

pub(crate) struct Section {
    pub(crate) title: String,
    pub(crate) columns: Vec<String>,
    pub(crate) entries: Vec<Entry>,
    pub(crate) id: Option<String>,
    pub(crate) entry_ids: Vec<Option<String>>,
}

#[cfg(feature = "spec-core")]
impl Section {
    pub(crate) fn new(title: impl Into<String>, columns: &[&str], entries: Vec<Entry>) -> Self {
        Self {
            title: title.into(),
            columns: columns.iter().map(|&col| col.to_owned()).collect(),
            entries,
            id: None,
            entry_ids: Vec::new(),
        }
    }

    pub(crate) fn with_id(mut self, id: impl Into<String>) -> Self {
        let id = id.into();
        if !id.trim().is_empty() {
            self.id = Some(id);
        }
        self
    }

    pub(crate) fn with_entry_ids(mut self, entry_ids: Vec<Option<String>>) -> Self {
        self.entry_ids = entry_ids;
        self
    }
}

pub(crate) struct RenderConfig<'a> {
    pub(crate) prefix: &'a str,
    pub(crate) title: &'a str,
    pub(crate) source: &'a str,
    pub(crate) source_lang: &'a str,
    pub(crate) source_label: &'a str,
    pub(crate) include_source: bool,
}

pub(crate) fn source_label_for_lang(lang: &str) -> &'static str {
    match lang {
        "json" | "json-mindmap" => "Original JSON",
        "jsonl" => "Original JSONL",
        "yaml" => "Original YAML",
        "toml" => "Original TOML",
        "csv" => "Original CSV",
        "tsv" => "Original TSV",
        "sql" => "Original SQL",
        "xml" => "Original XML",
        "turtle" => "Original Turtle",
        "ntriples" => "Original N-Triples",
        "ics" | "icalendar" => "Original iCalendar",
        "gherkin" => "Original Gherkin",
        "diff" | "patch" => "Original diff",
        "vtt" | "webvtt" => "Original WebVTT",
        "srt" => "Original SRT",
        "ansi" => "Original ANSI",
        "asciicast" => "Original asciicast",
        "abnf" => "Original ABNF",
        "ebnf" => "Original EBNF",
        "cddl" => "Original CDDL",
        "regex" => "Original regex",
        "x509" | "pem" | "csr" => "Original PEM / X.509",
        "sd-jwt" => "Original SD-JWT",
        "did" | "did-doc" => "Original DID Document",
        "vc" | "verifiable-credential" => "Original Verifiable Credential",
        "security-txt" | "security.txt" => "Original security.txt",
        "osv" => "Original OSV advisory",
        "sigma" => "Original Sigma rule",
        "aws-iam" | "iam-policy" => "Original AWS IAM policy",
        "gitlab-ci" => "Original GitLab CI configuration",
        "wireguard" | "wg" => "Original WireGuard configuration",
        "ssh-config" => "Original SSH configuration",
        "otel-collector" => "Original OpenTelemetry Collector configuration",
        "prom-rules" | "prometheus-rules" => "Original Prometheus rules",
        "openapi-overlay" => "Original OpenAPI Overlay",
        "openrpc" => "Original OpenRPC specification",
        "cose" | "cwt" => "Original COSE / CWT payload",
        "vpat" | "acr" => "Original VPAT / ACR data",
        "amendment" | "law-diff" => "Original amendment data",
        "egov-law" | "law-provision" => "Original legal provision",
        "akoma-ntoso" | "akn" => "Original Akoma Ntoso XML",
        "csvw" => "Original CSVW metadata",
        "json-ld" | "jsonld" => "Original JSON-LD",
        "arazzo" => "Original Arazzo workflow",
        "openslo" => "Original OpenSLO manifest",
        "cloudevents" | "cloudevent" => "Original CloudEvents",
        "a2a-card" | "agent-card" => "Original A2A Agent Card",
        "mcp-tools" | "mcp" => "Original MCP manifest",
        "aibom" | "ml-bom" => "Original AI BOM",
        "tfplan" | "terraform-plan" => "Original Terraform plan",
        "k8s" | "kubernetes" => "Original Kubernetes manifest",
        "csp" => "Original CSP header",
        "dns" | "zonefile" => "Original DNS zone",
        "dockerfile" | "containerfile" => "Original Dockerfile",
        "systemd" | "systemd-unit" => "Original systemd unit",
        "nginx" => "Original Nginx configuration",
        "robots" | "robots-txt" => "Original robots.txt",
        "sitemap" => "Original XML sitemap",
        "rego" | "opa" => "Original Rego policy",
        "cedar" => "Original Cedar policy",
        "form-spec" | "application-form" => "Original form specification",
        "dcat" | "dcat-ap" => "Original DCAT metadata",
        "dpia" | "pia" => "Original DPIA record",
        "ocds" | "open-contracting" => "Original OCDS data",
        "bilingual" | "parallel-text" => "Original bilingual text",
        "http" => "Original HTTP",
        "mermaid" => "Original Mermaid",
        "plantuml" | "puml" => "Original PlantUML",
        "dot" | "graphviz" => "Original DOT",
        "d2" => "Original D2",
        "dbml" => "Original DBML",
        "wavedrom" => "Original WaveDrom",
        "c4" => "Original C4",
        "chart" => "Original chart",
        "bpmn" | "bpmn-yaml" => "Original BPMN",
        "structurizr" => "Original Structurizr",
        "geojson" => "Original GeoJSON",
        "topojson" => "Original TopoJSON",
        "gpx" => "Original GPX",
        "jsoncanvas" => "Original JSON Canvas",
        "svg" => "Original SVG",
        "protobuf" | "proto" => "Original Protobuf",
        "graphql" => "Original GraphQL",
        "sql-ddl" => "Original SQL DDL",
        "openapi" => "Original OpenAPI",
        "json-schema" => "Original JSON Schema",
        "cargo-metadata" => "Original Cargo metadata",
        "go-mod-graph" => "Original Go module graph",
        "package-lock" => "Original package-lock.json",
        "markdown-outline" => "Original Markdown outline",
        "markdown" | "md" => "Original Markdown",
        "jwt" => "Original JWT",
        "jwks" => "Original JWKS",
        "cron" | "crontab" => "Original crontab",
        "dotenv" | "env" => "Original .env",
        "ini" => "Original INI",
        "properties" => "Original properties",
        "prometheus" | "openmetrics" => "Original metrics",
        "json-patch" => "Original JSON Patch",
        "json-merge-patch" => "Original JSON Merge Patch",
        "github-actions" => "Original GitHub Actions workflow",
        "docker-compose" => "Original Docker Compose",
        "rss" => "Original RSS",
        "atom" => "Original Atom",
        "packet" => "Original packet",
        "bitfield" => "Original bitfield",
        "qr" | "qrcode" => "Original QR data",
        _ => "Original source",
    }
}

pub(crate) fn render_source_only(config: &RenderConfig<'_>) -> String {
    record_captured_blocks(|| source_only_to_blocks(config));
    let mut html = preview_open(config);
    append_source_pre(&mut html, config.source, config.source_lang);
    html.push_str("</figure>\n");
    html
}

pub(crate) fn render_tree(
    config: &RenderConfig<'_>,
    overview: &[(&str, &str)],
    sections: &[Section],
) -> String {
    record_captured_blocks(|| tree_to_blocks(config, overview, sections));
    render_tree_mode(config, overview, sections, true)
}

#[cfg(feature = "spec-core")]
pub(crate) fn render_print_tree(
    config: &RenderConfig<'_>,
    overview: &[(&str, &str)],
    sections: &[Section],
) -> String {
    render_tree_mode(config, overview, sections, false)
}

fn append_fields(html: &mut String, prefix: &str, regular: &str, wide: &str) {
    if !regular.is_empty() {
        write!(html, "<dl class=\"{prefix}-fields\">{regular}</dl>").unwrap();
    }
    if !wide.is_empty() {
        write!(
            html,
            "<dl class=\"{prefix}-fields {prefix}-fields-wide\">{wide}</dl>"
        )
        .unwrap();
    }
}

fn tree_field(
    regular: &mut String,
    wide: &mut String,
    label: &str,
    value: &str,
    interactive: bool,
) {
    let output = if !interactive && value.chars().nth(34).is_some() {
        wide
    } else {
        regular
    };
    field(output, label, value);
}

fn render_tree_mode(
    config: &RenderConfig<'_>,
    overview: &[(&str, &str)],
    sections: &[Section],
    interactive: bool,
) -> String {
    let mut html = if interactive {
        preview_open(config)
    } else {
        format!(
            "<section class=\"{}-preview\" aria-label=\"{}\"><p class=\"spec-print-title\">{}</p>\n",
            config.prefix,
            escape(config.title),
            escape(config.title),
        )
    };
    let mut overview_html = String::new();
    let mut wide_overview = String::new();
    for (label, value) in overview {
        tree_field(
            &mut overview_html,
            &mut wide_overview,
            label,
            value,
            interactive,
        );
    }
    if !overview_html.is_empty() || !wide_overview.is_empty() {
        append_fields(&mut html, config.prefix, &overview_html, &wide_overview);
        html.push('\n');
    }
    let show_section = sections.len() == 1;
    for section in sections {
        append_section(&mut html, config.prefix, section, show_section, interactive);
    }
    if sections.is_empty() {
        html.push_str("<p>No entries in this view.</p>\n");
    }
    if interactive && config.include_source {
        append_source_disclosure(&mut html, config);
    }
    html.push_str(if interactive {
        "</figure>\n"
    } else {
        "</section>\n"
    });
    html
}

pub(crate) fn append_source_disclosure(html: &mut String, config: &RenderConfig<'_>) {
    write!(
        html,
        "<details class=\"{}-source\"><summary>{}</summary>",
        config.prefix,
        escape(config.source_label)
    )
    .unwrap();
    append_source_pre(html, config.source, config.source_lang);
    html.push_str("</details>\n");
}

#[allow(dead_code)]
pub(crate) fn maybe_append_source(
    html: &mut String,
    source: &str,
    lang: &str,
    attrs: &str,
) -> Result<(), String> {
    if parse_include_source(attrs)? {
        append_source_disclosure(
            html,
            &RenderConfig {
                prefix: "spec",
                title: "",
                source,
                source_lang: lang,
                source_label: source_label_for_lang(lang),
                include_source: true,
            },
        );
    }
    Ok(())
}

fn preview_open(config: &RenderConfig<'_>) -> String {
    format!(
        "<figure class=\"{}-preview\"><figcaption>{}</figcaption>\n",
        config.prefix,
        escape(config.title)
    )
}

fn append_source_pre(html: &mut String, source: &str, lang: &str) {
    writeln!(
        html,
        "<pre tabindex=\"0\"><code class=\"language-{}\">{}</code></pre>",
        escape(lang),
        escape(source)
    )
    .unwrap();
}

fn append_section(
    html: &mut String,
    prefix: &str,
    section: &Section,
    show_section: bool,
    interactive: bool,
) {
    let open = if show_section { " open" } else { "" };
    let count = section.entries.len();
    let section_id_attr = section
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| interactive && !s.is_empty())
        .map_or_else(String::new, |id| format!(" id=\"{}\"", escape(id)));
    let (container, heading) = if interactive {
        ("details", "summary")
    } else {
        ("section", "div")
    };
    let open = if interactive { open } else { "" };
    let section_heading_class = if interactive {
        String::new()
    } else {
        format!(" class=\"{prefix}-section-title\"")
    };
    let entry_heading_class = if interactive {
        String::new()
    } else {
        format!(" class=\"{prefix}-entry-title\"")
    };
    writeln!(
        html,
        "<{container} class=\"{prefix}-section\"{section_id_attr}{open}><{heading}{section_heading_class}>{} <span class=\"{prefix}-count\">({count})</span></{heading}>",
        escape(&section.title)
    )
    .unwrap();
    let open_entry = if interactive && count == 1 {
        " open"
    } else {
        ""
    };
    let field_labels = section.columns.get(1..).unwrap_or_default();
    for (idx, entry) in section.entries.iter().enumerate() {
        let entry_id_attr = section
            .entry_ids
            .get(idx)
            .and_then(|opt| opt.as_deref())
            .map(str::trim)
            .filter(|s| interactive && !s.is_empty())
            .map_or_else(String::new, |id| format!(" id=\"{}\"", escape(id)));
        let mut fields_html = String::new();
        let mut wide_fields = String::new();
        for (label, cell) in field_labels.iter().zip(&entry.cells) {
            match cell {
                Cell::Text(value) => tree_field(
                    &mut fields_html,
                    &mut wide_fields,
                    label,
                    value,
                    interactive,
                ),
                Cell::Fields { values, .. } => {
                    for (key, value) in values {
                        tree_field(&mut fields_html, &mut wide_fields, key, value, interactive);
                    }
                }
            }
        }
        let (entry_tag, entry_heading) = if interactive {
            ("details", "summary")
        } else {
            ("div", "div")
        };
        write!(
            html,
            "<{entry_tag} class=\"{prefix}-entry\"{entry_id_attr}{open_entry}><{entry_heading}{entry_heading_class}>{}</{entry_heading}>",
            escape(&entry.name)
        ).unwrap();
        append_fields(html, prefix, &fields_html, &wide_fields);
        writeln!(html, "</{entry_tag}>").unwrap();
    }
    writeln!(html, "</{container}>").unwrap();
}

fn field(html: &mut String, label: &str, value: &str) {
    if !value.trim().is_empty() {
        write!(
            html,
            "<div><dt>{}</dt><dd>{}</dd></div>",
            escape(label),
            escape(value)
        )
        .unwrap();
    }
}

#[cfg(any(feature = "diagrams", feature = "spec-core", feature = "canvases"))]
pub(crate) fn render_section_table(title: &str, section: &Section) -> String {
    let columns: Vec<&str> = section.columns.iter().map(String::as_str).collect();
    let rows = section.entries.iter().map(|entry| {
        std::iter::once(entry.name.clone())
            .chain(entry.cells.iter().map(Cell::table_text))
            .collect()
    });
    crate::fence::table_with_ids(
        title,
        &columns,
        rows,
        section.id.as_deref(),
        &section.entry_ids,
    )
}

#[cfg(any(feature = "diagrams", feature = "spec-core"))]
pub(crate) fn append_section_tables(html: &mut String, sections: &[Section]) {
    for section in sections {
        html.push_str(&render_section_table(&section.title, section));
    }
}

#[cfg(any(feature = "diagrams", feature = "spec-core"))]
pub(crate) fn render_disclosure_view(
    layout: Layout,
    config: &RenderConfig<'_>,
    overview: &[(&str, &str)],
    sections: &[Section],
) -> String {
    match layout {
        Layout::Source => render_source_only(config),
        Layout::Tree => render_tree(config, overview, sections),
        Layout::Table => {
            record_captured_blocks(|| table_to_blocks(config, overview, sections));
            let mut html = String::new();
            let non_empty: Vec<(&str, &str)> = overview
                .iter()
                .copied()
                .filter(|(_, val)| !val.trim().is_empty())
                .collect();
            if !non_empty.is_empty() {
                let headers: Vec<&str> = non_empty.iter().map(|(key, _)| *key).collect();
                let row: Vec<String> = non_empty.iter().map(|(_, val)| (*val).to_owned()).collect();
                html.push_str(&crate::fence::table(config.title, &headers, [row]));
            }
            append_section_tables(&mut html, sections);
            if non_empty.is_empty() && sections.is_empty() {
                html.push_str(&crate::fence::table(
                    config.title,
                    &["Status"],
                    [vec!["No matching entries.".into()]],
                ));
            }
            if config.include_source {
                append_source_disclosure(&mut html, config);
            }
            html
        }
    }
}

thread_local! {
    static BLOCK_CAPTURE: std::cell::RefCell<Option<Option<Vec<crate::FenceBlock>>>> =
        const { std::cell::RefCell::new(None) };
}

struct CaptureGuard(Option<Option<Vec<crate::FenceBlock>>>);

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        BLOCK_CAPTURE.with(|slot| {
            *slot.borrow_mut() = self.0.take();
        });
    }
}

/// Run `f` while capturing structured [`crate::FenceBlock`]s emitted directly by `disclosure` views.
pub(crate) fn with_block_capture<R>(f: impl FnOnce() -> R) -> (R, Option<Vec<crate::FenceBlock>>) {
    let prev = BLOCK_CAPTURE.with(|slot| slot.borrow_mut().replace(None));
    let _guard = CaptureGuard(prev);
    let result = f();
    let captured = BLOCK_CAPTURE.with(|slot| slot.borrow_mut().take().flatten());
    (result, captured)
}

fn record_captured_blocks(build: impl FnOnce() -> Vec<crate::FenceBlock>) {
    let active = BLOCK_CAPTURE.with(|slot| slot.borrow().is_some());
    if active {
        let blocks = build();
        BLOCK_CAPTURE.with(|slot| {
            if let Some(entry) = slot.borrow_mut().as_mut() {
                *entry = Some(blocks);
            }
        });
    }
}

fn source_only_to_blocks(config: &RenderConfig<'_>) -> Vec<crate::FenceBlock> {
    let mut blocks = Vec::new();
    let title = config.title.trim();
    if !title.is_empty() {
        blocks.push(crate::FenceBlock::Heading {
            level: 3,
            text: title.to_owned(),
        });
    }
    let text = config.source.trim_end_matches(['\r', '\n']);
    if !text.is_empty() {
        let language =
            (!config.source_lang.trim().is_empty()).then(|| config.source_lang.to_owned());
        blocks.push(crate::FenceBlock::Code {
            language,
            text: text.to_owned(),
        });
    }
    blocks
}

fn dl_pairs_to_table(
    pairs: impl IntoIterator<Item = (String, String)>,
) -> Option<crate::FenceBlock> {
    let rows: Vec<Vec<crate::FenceTableCell>> = pairs
        .into_iter()
        .filter(|(_, val)| !val.trim().is_empty())
        .map(|(label, value)| {
            vec![
                crate::FenceTableCell::plain(label, true),
                crate::FenceTableCell::plain(value, false),
            ]
        })
        .collect();
    if rows.is_empty() {
        return None;
    }
    Some(crate::FenceBlock::Table {
        caption: None,
        headers: vec![
            crate::FenceTableCell::plain("Term", true),
            crate::FenceTableCell::plain("Value", true),
        ],
        rows,
    })
}

fn tree_to_blocks(
    config: &RenderConfig<'_>,
    overview: &[(&str, &str)],
    sections: &[Section],
) -> Vec<crate::FenceBlock> {
    let mut blocks = Vec::new();
    let title = config.title.trim();
    if !title.is_empty() {
        blocks.push(crate::FenceBlock::Heading {
            level: 3,
            text: title.to_owned(),
        });
    }
    if let Some(tbl) = dl_pairs_to_table(
        overview
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
    ) {
        blocks.push(tbl);
    }
    for section in sections {
        blocks.push(crate::FenceBlock::Heading {
            level: 4,
            text: format!("{} ({})", section.title, section.entries.len()),
        });
        let field_labels = section.columns.get(1..).unwrap_or_default();
        for entry in &section.entries {
            if !entry.name.trim().is_empty() {
                blocks.push(crate::FenceBlock::Heading {
                    level: 4,
                    text: entry.name.clone(),
                });
            }
            let mut pairs = Vec::new();
            for (label, cell) in field_labels.iter().zip(&entry.cells) {
                match cell {
                    Cell::Text(val) => pairs.push((label.clone(), val.clone())),
                    Cell::Fields { values, .. } => {
                        for (k, v) in values {
                            pairs.push((k.clone(), v.clone()));
                        }
                    }
                }
            }
            if let Some(tbl) = dl_pairs_to_table(pairs) {
                blocks.push(tbl);
            }
        }
    }
    if sections.is_empty() {
        let msg = "No entries in this view.".to_owned();
        blocks.push(crate::FenceBlock::Paragraph {
            inlines: vec![crate::FenceInline::Text { text: msg.clone() }],
            text: msg,
        });
    }
    blocks
}

#[cfg(any(feature = "diagrams", feature = "spec-core"))]
fn table_to_blocks(
    config: &RenderConfig<'_>,
    overview: &[(&str, &str)],
    sections: &[Section],
) -> Vec<crate::FenceBlock> {
    let mut blocks = Vec::new();
    let non_empty: Vec<(&str, &str)> = overview
        .iter()
        .copied()
        .filter(|(_, val)| !val.trim().is_empty())
        .collect();
    if !non_empty.is_empty() {
        let caption = (!config.title.trim().is_empty()).then(|| config.title.to_owned());
        let headers = non_empty
            .iter()
            .map(|(key, _)| crate::FenceTableCell::plain(*key, true))
            .collect();
        let row = non_empty
            .iter()
            .map(|(_, val)| crate::FenceTableCell::plain(*val, false))
            .collect();
        blocks.push(crate::FenceBlock::Table {
            caption,
            headers,
            rows: vec![row],
        });
    }
    for section in sections {
        let caption = (!section.title.trim().is_empty()).then(|| section.title.clone());
        let headers = section
            .columns
            .iter()
            .map(|col| crate::FenceTableCell::plain(col.clone(), true))
            .collect();
        let rows = section
            .entries
            .iter()
            .map(|entry| {
                std::iter::once(crate::FenceTableCell::plain(entry.name.clone(), false))
                    .chain(
                        entry
                            .cells
                            .iter()
                            .map(|cell| crate::FenceTableCell::plain(cell.table_text(), false)),
                    )
                    .collect()
            })
            .collect();
        blocks.push(crate::FenceBlock::Table {
            caption,
            headers,
            rows,
        });
    }
    if non_empty.is_empty() && sections.is_empty() {
        let caption = (!config.title.trim().is_empty()).then(|| config.title.to_owned());
        blocks.push(crate::FenceBlock::Table {
            caption,
            headers: vec![crate::FenceTableCell::plain("Status", true)],
            rows: vec![vec![crate::FenceTableCell::plain(
                "No matching entries.",
                false,
            )]],
        });
    }
    blocks
}
