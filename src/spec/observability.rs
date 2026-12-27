// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
};

use serde_json::Value;

use crate::{
    Theme,
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{
        Cell, Entry, Layout, RenderConfig, append_source_disclosure, parse_include_source,
        render_disclosure_view, render_source_only, source_label_for_lang,
    },
    fence::{DiagramImage, render_image},
    inline::escape,
    util::truncate_chars,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, attribute, findings_section,
    findings_summary_count, findings_to_extract, nonempty_attr, push_finding, push_section, repr,
    value_with_lang,
};

// ============================================================================
// 1. OpenTelemetry Collector (`otel-collector preview`)
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq)]
enum OtelLayout {
    Table,
    Tree,
    Diagram,
    Source,
}

impl OtelLayout {
    fn parse(attrs: &str) -> Result<Self, String> {
        match attribute(attrs, "layout").as_deref() {
            None | Some("table") => Ok(Self::Table),
            Some("tree") => Ok(Self::Tree),
            Some("diagram" | "svg") => Ok(Self::Diagram),
            Some("source") => Ok(Self::Source),
            Some(_) => Err("expected layout=table, tree, diagram, svg, or source".into()),
        }
    }
}

struct OtelPipeline {
    name: String,
    receivers: Vec<String>,
    processors: Vec<String>,
    exporters: Vec<String>,
}

struct ParsedOtelCollector {
    receivers: Vec<String>,
    processors: Vec<String>,
    exporters: Vec<String>,
    extensions: Vec<String>,
    pipelines: Vec<OtelPipeline>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render_otel_collector(source: &str, attrs: &str, theme: Option<&Theme>) -> Rendered {
    let layout = OtelLayout::parse(attrs)?;
    let include_source = parse_include_source(attrs)?;
    let pipeline_filter = attribute(attrs, "pipeline");
    let title = nonempty_attr(attrs, "title")
        .unwrap_or_else(|| "OpenTelemetry Collector configuration".into());

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_otel_collector(&data)?;
    let filtered: Vec<&OtelPipeline> = parsed
        .pipelines
        .iter()
        .filter(|p| {
            pipeline_filter.as_deref().is_none_or(|f| {
                p.name
                    .to_ascii_lowercase()
                    .contains(&f.to_ascii_lowercase())
            })
        })
        .collect();

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang,
        source_label: source_label_for_lang("otel-collector"),
        include_source,
    };

    match layout {
        OtelLayout::Source => Ok(render_source_only(&config)),
        OtelLayout::Diagram => {
            let svg = render_otel_svg(&filtered, theme)?;
            let mut html = render_image(source, "otel-collector", attrs, DiagramImage::Svg(svg))?;
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        OtelLayout::Table | OtelLayout::Tree => {
            let mut sections = Vec::new();
            let pipe_entries: Vec<Entry> = filtered
                .iter()
                .map(|p| Entry {
                    name: p.name.clone(),
                    cells: vec![
                        Cell::Text(join_or_dash(&p.receivers)),
                        Cell::Text(join_or_dash(&p.processors)),
                        Cell::Text(join_or_dash(&p.exporters)),
                    ],
                })
                .collect();
            push_section(
                &mut sections,
                "Service pipelines",
                &["Pipeline", "Receivers", "Processors", "Exporters"],
                pipe_entries,
            );

            let mut comp_entries = Vec::new();
            for (kind, list) in [
                ("Receivers", &parsed.receivers),
                ("Processors", &parsed.processors),
                ("Exporters", &parsed.exporters),
                ("Extensions", &parsed.extensions),
            ] {
                if !list.is_empty() {
                    comp_entries.push(Entry {
                        name: kind.into(),
                        cells: vec![Cell::Text(list.join(", "))],
                    });
                }
            }
            push_section(
                &mut sections,
                "Declared components",
                &["Kind", "Components"],
                comp_entries,
            );

            if let Some(sec) =
                findings_section("Static pipeline audits", "Component", &parsed.findings)
            {
                sections.push(sec);
            }

            let pipe_count = filtered.len().to_string();
            let finding_summary = findings_summary_count(parsed.findings.len());
            let mut overview = vec![("Pipelines", pipe_count.as_str())];
            if !finding_summary.is_empty() {
                overview.push(("Audits", finding_summary.as_str()));
            }
            let disc = if layout == OtelLayout::Tree {
                Layout::Tree
            } else {
                Layout::Table
            };
            Ok(render_disclosure_view(disc, &config, &overview, &sections))
        }
    }
}

pub(super) fn render_otel_collector_svg(
    source: &str,
    attrs: &str,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    if OtelLayout::parse(attrs)? != OtelLayout::Diagram {
        return Ok(None);
    }
    let (data, _) = value_with_lang(source)?;
    let parsed = parse_otel_collector(&data)?;
    let pipes: Vec<&OtelPipeline> = parsed.pipelines.iter().collect();
    render_otel_svg(&pipes, theme).map(Some)
}

pub(super) fn extract_otel_collector(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_otel_collector(&data) else {
        return SpecBlockExtraction::default();
    };
    let entities = parsed
        .pipelines
        .iter()
        .map(|p| {
            let mut refs = Vec::new();
            refs.extend(p.receivers.iter().cloned());
            refs.extend(p.processors.iter().cloned());
            refs.extend(p.exporters.iter().cloned());
            ExtractedEntity {
                kind: "otel-pipeline".into(),
                id: p.name.clone(),
                anchor: None,
                label: Some(format!(
                    "{} -> {} -> {}",
                    join_or_dash(&p.receivers),
                    join_or_dash(&p.processors),
                    join_or_dash(&p.exporters)
                )),
                references: refs,
            }
        })
        .collect();
    SpecBlockExtraction {
        title: Some("OpenTelemetry Collector".into()),
        entities,
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_otel_collector(data: &Value) -> Result<ParsedOtelCollector, String> {
    let obj = data
        .as_object()
        .ok_or_else(|| "expected an OpenTelemetry Collector YAML/JSON mapping".to_owned())?;
    let mut findings = Vec::new();

    let receivers = map_keys(obj.get("receivers"));
    let processors = map_keys(obj.get("processors"));
    let exporters = map_keys(obj.get("exporters"));
    let extensions = map_keys(obj.get("extensions"));

    let recv_set: HashSet<&str> = receivers.iter().map(String::as_str).collect();
    let proc_set: HashSet<&str> = processors.iter().map(String::as_str).collect();
    let exp_set: HashSet<&str> = exporters.iter().map(String::as_str).collect();

    // Check exporters for insecure TLS or plaintext http:// endpoints
    if let Some(exps) = obj.get("exporters").and_then(Value::as_object) {
        for (name, cfg) in exps {
            if cfg
                .get("tls")
                .and_then(|t| t.get("insecure"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Insecure exporter TLS disabled",
                    name,
                    format!("Exporter '{name}' sets tls.insecure: true"),
                );
            }
            if let Some(ep) = cfg.get("endpoint").and_then(Value::as_str)
                && ep.to_ascii_lowercase().starts_with("http://")
            {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "Plaintext HTTP exporter endpoint",
                    name,
                    format!("Exporter '{name}' sends telemetry over plaintext '{ep}'"),
                );
            }
        }
    }

    let mut pipelines = Vec::new();
    let mut used_recv = HashSet::new();
    let mut used_proc = HashSet::new();
    let mut used_exp = HashSet::new();

    if let Some(pipes) = obj
        .get("service")
        .and_then(|s| s.get("pipelines"))
        .and_then(Value::as_object)
    {
        for (pname, pval) in pipes {
            let Some(pobj) = pval.as_object() else {
                continue;
            };
            let p_recv = str_array(pobj.get("receivers"));
            let p_proc = str_array(pobj.get("processors"));
            let p_exp = str_array(pobj.get("exporters"));

            for r in &p_recv {
                used_recv.insert(r.clone());
                if !recv_set.contains(r.as_str()) {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Undefined receiver in pipeline",
                        pname,
                        format!("Pipeline '{pname}' references undefined receiver '{r}'"),
                    );
                }
            }
            for pr in &p_proc {
                used_proc.insert(pr.clone());
                if !proc_set.contains(pr.as_str()) {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Undefined processor in pipeline",
                        pname,
                        format!("Pipeline '{pname}' references undefined processor '{pr}'"),
                    );
                }
            }
            for e in &p_exp {
                used_exp.insert(e.clone());
                if !exp_set.contains(e.as_str()) {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Undefined exporter in pipeline",
                        pname,
                        format!("Pipeline '{pname}' references undefined exporter '{e}'"),
                    );
                }
            }

            let has_mem_limiter = p_proc.iter().any(|p| p.starts_with("memory_limiter"));
            let has_batch = p_proc.iter().any(|p| p.starts_with("batch"));
            if !has_mem_limiter {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Missing memory_limiter processor",
                    pname,
                    format!(
                        "Pipeline '{pname}' omits 'memory_limiter' (recommended first processor to prevent OOM)"
                    ),
                );
            } else if p_proc
                .first()
                .is_some_and(|first| !first.starts_with("memory_limiter"))
            {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "memory_limiter is not first processor",
                    pname,
                    format!(
                        "Pipeline '{pname}' should place 'memory_limiter' before other processors"
                    ),
                );
            }
            if !has_batch {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "Missing batch processor",
                    pname,
                    format!(
                        "Pipeline '{pname}' omits 'batch' processor for efficient export batching"
                    ),
                );
            }

            pipelines.push(OtelPipeline {
                name: pname.clone(),
                receivers: p_recv,
                processors: p_proc,
                exporters: p_exp,
            });
        }
    }

    if pipelines.is_empty() && receivers.is_empty() && exporters.is_empty() {
        return Err(
            "expected OpenTelemetry Collector 'service.pipelines' or component sections".into(),
        );
    }

    for r in &receivers {
        if !used_recv.contains(r) {
            push_finding(
                &mut findings,
                Severity::Info,
                "Unused receiver",
                r,
                format!("Receiver '{r}' is declared but not wired into any pipeline"),
            );
        }
    }
    for pr in &processors {
        if !used_proc.contains(pr) {
            push_finding(
                &mut findings,
                Severity::Info,
                "Unused processor",
                pr,
                format!("Processor '{pr}' is declared but not wired into any pipeline"),
            );
        }
    }
    for e in &exporters {
        if !used_exp.contains(e) {
            push_finding(
                &mut findings,
                Severity::Info,
                "Unused exporter",
                e,
                format!("Exporter '{e}' is declared but not wired into any pipeline"),
            );
        }
    }

    Ok(ParsedOtelCollector {
        receivers,
        processors,
        exporters,
        extensions,
        pipelines,
        findings,
    })
}

fn render_otel_svg(pipelines: &[&OtelPipeline], theme: Option<&Theme>) -> Result<String, String> {
    if pipelines.is_empty() {
        return Err("no OpenTelemetry Collector pipelines to diagram".into());
    }
    let text_color = theme.and_then(|t| t.color("text")).unwrap_or("#1f2937");
    let muted = theme.and_then(|t| t.color("muted")).unwrap_or("#6b7280");
    let accent = theme
        .and_then(|t| t.color("primary"))
        .or_else(|| theme.and_then(|t| t.chart_colors().first().map(String::as_str)))
        .unwrap_or("#2563eb");
    let surface = theme
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#f8fafc");
    let border = theme.and_then(|t| t.color("border")).unwrap_or("#cbd5e1");

    let pad = 20usize;
    let col_w = 180usize;
    let col_gap = 56usize;
    let node_h = 34usize;
    let node_gap = 10usize;
    let pipe_gap = 28usize;
    let pipe_head = 24usize;
    let width = pad * 2 + col_w * 3 + col_gap * 2;

    let mut total_h = pad;
    let mut lane_heights = Vec::with_capacity(pipelines.len());
    for p in pipelines {
        let rows = p
            .receivers
            .len()
            .max(p.processors.len())
            .max(p.exporters.len())
            .max(1);
        let h = pipe_head + rows * node_h + rows.saturating_sub(1) * node_gap + 14;
        lane_heights.push(h);
        total_h += h + pipe_gap;
    }
    let height = total_h.saturating_sub(pipe_gap) + pad;

    let mut svg = String::new();
    let _ = writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\" role=\"img\" style=\"background:transparent;font-family:ui-sans-serif,system-ui,sans-serif\">"
    );
    let _ = writeln!(
        svg,
        "<defs><marker id=\"otel-arrow\" viewBox=\"0 0 10 10\" refX=\"9\" refY=\"5\" markerWidth=\"6\" markerHeight=\"6\" orient=\"auto-start-reverse\"><path d=\"M 0 1 L 10 5 L 0 9 z\" fill=\"{accent}\"/></marker></defs>"
    );

    let mut cur_y = pad;
    let x_recv = pad;
    let x_proc = pad + col_w + col_gap;
    let x_exp = pad + (col_w + col_gap) * 2;

    for (p, &lane_h) in pipelines.iter().zip(&lane_heights) {
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"12\" font-weight=\"700\" fill=\"{accent}\">pipeline: {}</text>",
            pad,
            cur_y + 14,
            escape(&p.name)
        );
        let body_y = cur_y + pipe_head;

        let mut draw_col = |x: usize, label: &str, items: &[String]| -> Vec<(usize, usize)> {
            let mut centers = Vec::new();
            if items.is_empty() {
                let y = body_y;
                let _ = writeln!(
                    svg,
                    "<rect x=\"{x}\" y=\"{y}\" width=\"{col_w}\" height=\"{node_h}\" rx=\"6\" fill=\"{surface}\" stroke=\"{border}\" stroke-dasharray=\"4 3\"/>"
                );
                let _ = writeln!(
                    svg,
                    "<text x=\"{}\" y=\"{}\" font-size=\"10.5\" fill=\"{muted}\">(no {label})</text>",
                    x + 10,
                    y + 21
                );
                centers.push((x, y + node_h / 2));
                return centers;
            }
            for (idx, item) in items.iter().enumerate() {
                let y = body_y + idx * (node_h + node_gap);
                let _ = writeln!(
                    svg,
                    "<rect x=\"{x}\" y=\"{y}\" width=\"{col_w}\" height=\"{node_h}\" rx=\"6\" fill=\"{surface}\" stroke=\"{border}\" stroke-width=\"1.4\"/>"
                );
                let _ = writeln!(
                    svg,
                    "<text x=\"{}\" y=\"{}\" font-size=\"11\" font-weight=\"600\" fill=\"{text_color}\">{}</text>",
                    x + 10,
                    y + 21,
                    escape(&truncate_chars(item, 22))
                );
                centers.push((x, y + node_h / 2));
            }
            centers
        };

        let r_pts = draw_col(x_recv, "receivers", &p.receivers);
        let p_pts = draw_col(x_proc, "processors", &p.processors);
        let e_pts = draw_col(x_exp, "exporters", &p.exporters);

        for &(_, ry) in &r_pts {
            if let Some(&(_, py)) = p_pts.first() {
                let x1 = x_recv + col_w;
                let x2 = x_proc;
                let mid = (x1 + x2) / 2;
                let _ = writeln!(
                    svg,
                    "<path d=\"M {x1} {ry} C {mid} {ry}, {mid} {py}, {x2} {py}\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"1.5\" marker-end=\"url(#otel-arrow)\"/>"
                );
            }
        }
        // Chain processors vertically if multiple
        for w in p_pts.windows(2) {
            let cx = x_proc + col_w / 2;
            let y1 = w[0].1 + node_h / 2;
            let y2 = w[1].1 - node_h / 2;
            let _ = writeln!(
                svg,
                "<line x1=\"{cx}\" y1=\"{y1}\" x2=\"{cx}\" y2=\"{y2}\" stroke=\"{accent}\" stroke-width=\"1.5\" marker-end=\"url(#otel-arrow)\"/>"
            );
        }
        if let Some(&(_, py)) = p_pts.last() {
            for &(_, ey) in &e_pts {
                let x1 = x_proc + col_w;
                let x2 = x_exp;
                let mid = (x1 + x2) / 2;
                let _ = writeln!(
                    svg,
                    "<path d=\"M {x1} {py} C {mid} {py}, {mid} {ey}, {x2} {ey}\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"1.5\" marker-end=\"url(#otel-arrow)\"/>"
                );
            }
        }

        cur_y += lane_h + pipe_gap;
    }

    svg.push_str("</svg>");
    Ok(svg)
}

// ============================================================================
// 2. Prometheus Alerting / Recording Rules (`prom-rules preview`)
// ============================================================================

struct ParsedPromRules {
    group_count: usize,
    alert_count: usize,
    record_count: usize,
    entries: Vec<Entry>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render_prom_rules(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let group_filter = attribute(attrs, "group");
    let severity_filter = attribute(attrs, "severity");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Prometheus rules".into());

    let (data, source_lang) = value_with_lang(source)?;
    let parsed = parse_prom_rules(&data, group_filter.as_deref(), severity_filter.as_deref())?;
    let view = spec_layout.view(&title, source, source_lang, "prom-rules");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let mut sections = Vec::new();
    push_section(
        &mut sections,
        "Rules",
        &[
            "Rule",
            "Group",
            "Kind",
            "For",
            "Severity",
            "Expression",
            "Summary",
        ],
        parsed.entries,
    );
    if let Some(sec) = findings_section("Static rule audits", "Rule", &parsed.findings) {
        sections.push(sec);
    }

    let groups_str = parsed.group_count.to_string();
    let counts = format!(
        "{} alert / {} record",
        parsed.alert_count, parsed.record_count
    );
    let finding_summary = findings_summary_count(parsed.findings.len());
    let mut overview = vec![("Groups", groups_str.as_str()), ("Rules", counts.as_str())];
    if !finding_summary.is_empty() {
        overview.push(("Audits", finding_summary.as_str()));
    }
    Ok(view.render(&overview, &sections))
}

pub(super) fn extract_prom_rules(source: &str) -> SpecBlockExtraction {
    let Ok((data, _)) = value_with_lang(source) else {
        return SpecBlockExtraction::default();
    };
    let Ok(parsed) = parse_prom_rules(&data, None, None) else {
        return SpecBlockExtraction::default();
    };
    let entities = parsed
        .entries
        .iter()
        .map(|e| ExtractedEntity {
            kind: "prom-rule".into(),
            id: e.name.clone(),
            anchor: None,
            label: Some(e.name.clone()),
            references: Vec::new(),
        })
        .collect();
    SpecBlockExtraction {
        title: Some("Prometheus rules".into()),
        entities,
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn parse_prom_rules(
    data: &Value,
    group_filter: Option<&str>,
    severity_filter: Option<&str>,
) -> Result<ParsedPromRules, String> {
    let groups = data
        .get("groups")
        .and_then(Value::as_array)
        .ok_or_else(|| "expected a 'groups' array in Prometheus rules YAML/JSON".to_owned())?;
    if groups.is_empty() {
        return Err("Prometheus rules 'groups' array is empty".into());
    }

    let mut entries = Vec::new();
    let mut findings = Vec::new();
    let mut seen_alerts: HashMap<String, usize> = HashMap::new();
    let mut alert_count = 0usize;
    let mut record_count = 0usize;

    for group in groups {
        let Some(g_obj) = group.as_object() else {
            continue;
        };
        let g_name = g_obj
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("(unnamed)")
            .to_owned();
        if let Some(gf) = group_filter
            && !g_name
                .to_ascii_lowercase()
                .contains(&gf.to_ascii_lowercase())
        {
            continue;
        }
        let Some(rules) = g_obj.get("rules").and_then(Value::as_array) else {
            continue;
        };
        for rule in rules {
            if entries.len() >= MAX_SPEC_ROWS {
                return Err("Prometheus rules exceed 1024 entries".into());
            }
            let Some(r_obj) = rule.as_object() else {
                continue;
            };
            let alert = r_obj.get("alert").and_then(Value::as_str);
            let record = r_obj.get("record").and_then(Value::as_str);
            let (kind, name) = match (alert, record) {
                (Some(a), _) => {
                    alert_count += 1;
                    *seen_alerts.entry(a.to_owned()).or_insert(0) += 1;
                    ("Alert", a.to_owned())
                }
                (_, Some(r)) => {
                    record_count += 1;
                    ("Record", r.to_owned())
                }
                _ => {
                    push_finding(
                        &mut findings,
                        Severity::High,
                        "Rule missing alert/record name",
                        &g_name,
                        "Rule must define either 'alert' or 'record'",
                    );
                    continue;
                }
            };
            let expr = r_obj.get("expr").map(repr).unwrap_or_default();
            if expr.trim().is_empty() {
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Empty PromQL expression",
                    &name,
                    format!("Rule '{name}' has an empty 'expr'"),
                );
            }
            let for_dur = r_obj
                .get("for")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let sev_label = r_obj
                .get("labels")
                .and_then(|l| l.get("severity"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let summary = r_obj
                .get("annotations")
                .and_then(|a| a.get("summary").or_else(|| a.get("description")))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();

            if kind == "Alert" {
                if for_dur.is_empty() {
                    push_finding(
                        &mut findings,
                        Severity::Info,
                        "Alert missing 'for' duration",
                        &name,
                        format!("Alert '{name}' has no 'for:' stabilization window and may flap"),
                    );
                }
                if sev_label.is_empty() {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Alert missing severity label",
                        &name,
                        format!("Alert '{name}' does not set labels.severity"),
                    );
                }
                if summary.is_empty() {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Alert missing summary/description annotation",
                        &name,
                        format!(
                            "Alert '{name}' has no annotations.summary or annotations.description"
                        ),
                    );
                }
            }

            if let Some(sf) = severity_filter
                && !sev_label.eq_ignore_ascii_case(sf)
            {
                continue;
            }

            entries.push(Entry {
                name,
                cells: vec![
                    Cell::Text(g_name.clone()),
                    Cell::Text(kind.into()),
                    Cell::Text(if for_dur.is_empty() {
                        "—".into()
                    } else {
                        for_dur
                    }),
                    Cell::Text(if sev_label.is_empty() {
                        "—".into()
                    } else {
                        sev_label
                    }),
                    Cell::Text(truncate_chars(&expr, 100)),
                    Cell::Text(if summary.is_empty() {
                        "—".into()
                    } else {
                        summary
                    }),
                ],
            });
        }
    }

    for (name, count) in seen_alerts {
        if count > 1 {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Duplicate alert name",
                &name,
                format!("Alert '{name}' is defined {count} times"),
            );
        }
    }

    Ok(ParsedPromRules {
        group_count: groups.len(),
        alert_count,
        record_count,
        entries,
        findings,
    })
}

fn map_keys(val: Option<&Value>) -> Vec<String> {
    val.and_then(Value::as_object)
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default()
}

fn str_array(val: Option<&Value>) -> Vec<String> {
    val.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn join_or_dash(items: &[String]) -> String {
    if items.is_empty() {
        "—".into()
    } else {
        items.join(", ")
    }
}
