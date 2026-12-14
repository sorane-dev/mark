// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
};

use serde_json::Value;

use crate::{
    disclosure::{
        self, Cell, Entry, RenderConfig, Section, append_source_disclosure, parse_include_source,
        render_source_only, render_tree,
    },
    fence::{DiagramImage, attribute, nonempty_attr, render_image, table, uint_attr},
    inline::escape,
    metadata::parse_yaml,
};

const MAX_SPANS: usize = 256;
const MAX_ATTRS: usize = 16;
const DEFAULT_PALETTE: &[&str] = &[
    "#2563eb", "#0d9488", "#d97706", "#7c3aed", "#0284c7", "#059669", "#ea580c", "#4f46e5",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum TraceLayout {
    Svg,
    Tree,
    Table,
    Source,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpanStatus {
    Unset,
    Ok,
    Error,
}

impl SpanStatus {
    fn label(self) -> &'static str {
        match self {
            Self::Unset => "unset",
            Self::Ok => "ok",
            Self::Error => "error",
        }
    }
}

struct TraceSpan {
    id: String,
    parent_id: Option<String>,
    service: String,
    name: String,
    kind: String,
    start_ms: f64,
    duration_ms: f64,
    status: SpanStatus,
    status_message: String,
    attributes: Vec<(String, String)>,
}

struct ParsedTrace {
    title: Option<String>,
    trace_id: Option<String>,
    source_lang: &'static str,
    spans: Vec<TraceSpan>,
}

pub(crate) fn render(
    source: &str,
    language: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    let prepared = prepare_trace(source, attrs)?;
    let config = RenderConfig {
        prefix: "spec",
        title: &prepared.title,
        source,
        source_lang: prepared.source_lang,
        source_label: disclosure::source_label_for_lang(prepared.source_lang),
        include_source: prepared.include_source,
    };

    match prepared.layout {
        TraceLayout::Source => Ok(render_source_only(&config)),
        TraceLayout::Svg => {
            let filtered: Vec<(&TraceSpan, usize)> = prepared
                .filtered
                .iter()
                .map(|&(idx, depth)| (&prepared.spans[idx], depth))
                .collect();
            let svg = render_svg(
                &prepared.title,
                prepared.trace_id.as_deref(),
                &filtered,
                prepared.width,
                theme,
            );
            let mut html = render_image(source, language, attrs, DiagramImage::Svg(svg))?;
            if prepared.include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        TraceLayout::Tree | TraceLayout::Table => {
            let filtered: Vec<(&TraceSpan, usize)> = prepared
                .filtered
                .iter()
                .map(|&(idx, depth)| (&prepared.spans[idx], depth))
                .collect();
            render_structured(
                &config,
                prepared.trace_id.as_deref(),
                &filtered,
                prepared.layout,
            )
        }
    }
}

pub(crate) fn render_svg_only(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<Option<String>, String> {
    let prepared = prepare_trace(source, attrs)?;
    if prepared.layout != TraceLayout::Svg {
        return Ok(None);
    }
    let filtered: Vec<(&TraceSpan, usize)> = prepared
        .filtered
        .iter()
        .map(|&(idx, depth)| (&prepared.spans[idx], depth))
        .collect();
    Ok(Some(render_svg(
        &prepared.title,
        prepared.trace_id.as_deref(),
        &filtered,
        prepared.width,
        theme,
    )))
}

struct PreparedTrace {
    layout: TraceLayout,
    include_source: bool,
    width: u32,
    title: String,
    trace_id: Option<String>,
    source_lang: &'static str,
    spans: Vec<TraceSpan>,
    filtered: Vec<(usize, usize)>,
}

fn prepare_trace(source: &str, attrs: &str) -> Result<PreparedTrace, String> {
    let layout = parse_trace_layout(attrs)?;
    let include_source = parse_include_source(attrs)?;
    let service_filter = nonempty_attr(attrs, "service");
    let width = uint_attr(attrs, "width", 840, 480, 1_600, || {
        "expected width between 480 and 1600".into()
    })?;

    let trace = parse_trace(source)?;
    let ordered = validate_and_order(&trace.spans)?;

    let filtered: Vec<(usize, usize)> = ordered
        .into_iter()
        .filter(|&(idx, _)| {
            service_filter
                .as_deref()
                .is_none_or(|wanted| trace.spans[idx].service == wanted)
        })
        .collect();

    if service_filter.is_some() && filtered.is_empty() {
        return Err(format!(
            "no spans matched service={}",
            service_filter.as_deref().unwrap_or_default()
        ));
    }

    let root_name = filtered
        .first()
        .map(|&(idx, _)| trace.spans[idx].name.clone())
        .unwrap_or_else(|| "Trace waterfall".into());
    let title = nonempty_attr(attrs, "title")
        .or(trace.title)
        .unwrap_or(root_name);

    Ok(PreparedTrace {
        layout,
        include_source,
        width,
        title,
        trace_id: trace.trace_id,
        source_lang: trace.source_lang,
        spans: trace.spans,
        filtered,
    })
}

fn parse_trace_layout(attrs: &str) -> Result<TraceLayout, String> {
    match attribute(attrs, "layout").as_deref() {
        None | Some("svg") => Ok(TraceLayout::Svg),
        Some("tree") => Ok(TraceLayout::Tree),
        Some("table") => Ok(TraceLayout::Table),
        Some("source") => Ok(TraceLayout::Source),
        Some(_) => Err("expected layout=svg, tree, table, or source".into()),
    }
}

fn parse_trace_value(source: &str) -> Result<(Value, &'static str), String> {
    if source.trim_start().starts_with('{')
        && let Ok(parsed) = serde_json::from_str::<Value>(source)
    {
        return Ok((parsed, "json"));
    }
    parse_yaml(source)
        .map(|parsed| (parsed, "yaml"))
        .map_err(|error| error.to_string())
}

fn parse_trace(source: &str) -> Result<ParsedTrace, String> {
    let (root, source_lang) = parse_trace_value(source)?;
    if let Some(resource_spans) = root["resourceSpans"].as_array() {
        return parse_otlp(resource_spans, source_lang);
    }
    if let Some(spans) = root["spans"].as_array() {
        let title = root["title"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let trace_id = root["trace_id"]
            .as_str()
            .or_else(|| root["traceId"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        return parse_compact(spans, title, trace_id, source_lang);
    }
    Err("expected OTLP JSON resourceSpans or a trace spans array".into())
}

struct RawOtlpSpan {
    id: String,
    parent_id: Option<String>,
    service: String,
    name: String,
    kind: String,
    start_ns: u128,
    end_ns: u128,
    status: SpanStatus,
    status_message: String,
    attributes: Vec<(String, String)>,
}

fn parse_otlp(resource_spans: &[Value], source_lang: &'static str) -> Result<ParsedTrace, String> {
    let mut raw_spans = Vec::new();
    let mut trace_id: Option<String> = None;

    for rs in resource_spans {
        let service = otlp_resource_service(&rs["resource"]["attributes"]);
        let scope_lists = rs["scopeSpans"].as_array().into_iter().flatten().chain(
            rs["instrumentationLibrarySpans"]
                .as_array()
                .into_iter()
                .flatten(),
        );

        for scope in scope_lists {
            let Some(spans) = scope["spans"].as_array() else {
                continue;
            };
            for span in spans {
                if raw_spans.len() >= MAX_SPANS {
                    return Err("trace preview supports at most 256 spans".into());
                }
                let id = span["spanId"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("OTLP spans require non-empty spanId")?
                    .to_owned();
                let parent_id = span["parentSpanId"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                if trace_id.is_none() {
                    trace_id = span["traceId"]
                        .as_str()
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                }
                let name = span["name"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or("OTLP spans require non-empty name")?
                    .to_owned();
                let start_ns = parse_unix_nano(&span["startTimeUnixNano"], "startTimeUnixNano")?;
                let end_ns = parse_unix_nano(&span["endTimeUnixNano"], "endTimeUnixNano")?;
                if end_ns < start_ns {
                    return Err(format!(
                        "span {name} has endTimeUnixNano before startTimeUnixNano"
                    ));
                }
                let (status, status_message) = parse_otlp_status(&span["status"]);
                let kind = parse_span_kind(&span["kind"]);
                let attributes = parse_otlp_attributes(&span["attributes"]);
                raw_spans.push(RawOtlpSpan {
                    id,
                    parent_id,
                    service: service.clone(),
                    name,
                    kind,
                    start_ns,
                    end_ns,
                    status,
                    status_message,
                    attributes,
                });
            }
        }
    }

    if raw_spans.is_empty() {
        return Err("expected at least one OTLP span".into());
    }

    let min_start = raw_spans.iter().map(|s| s.start_ns).min().unwrap_or(0);
    let spans = raw_spans
        .into_iter()
        .map(|s| TraceSpan {
            id: s.id,
            parent_id: s.parent_id,
            service: s.service,
            name: s.name,
            kind: s.kind,
            start_ms: (s.start_ns - min_start) as f64 / 1_000_000.0,
            duration_ms: (s.end_ns - s.start_ns) as f64 / 1_000_000.0,
            status: s.status,
            status_message: s.status_message,
            attributes: s.attributes,
        })
        .collect();

    Ok(ParsedTrace {
        title: None,
        trace_id,
        source_lang,
        spans,
    })
}

fn otlp_resource_service(attrs: &Value) -> String {
    attrs
        .as_array()
        .into_iter()
        .flatten()
        .find(|attr| attr["key"].as_str() == Some("service.name"))
        .map(|attr| otlp_any_value(&attr["value"]))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "unknown".into())
}

fn otlp_any_value(value: &Value) -> String {
    if let Some(s) = value["stringValue"].as_str() {
        s.to_owned()
    } else if let Some(s) = value["intValue"].as_str() {
        s.to_owned()
    } else if let Some(n) = value["intValue"].as_i64() {
        n.to_string()
    } else if let Some(n) = value["doubleValue"].as_f64() {
        n.to_string()
    } else if let Some(b) = value["boolValue"].as_bool() {
        b.to_string()
    } else if let Some(s) = value.as_str() {
        s.to_owned()
    } else if value.is_null() {
        String::new()
    } else {
        value.to_string()
    }
}

fn parse_otlp_attributes(attrs: &Value) -> Vec<(String, String)> {
    attrs
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_ATTRS)
        .filter_map(|attr| {
            let key = attr["key"].as_str()?.trim();
            if key.is_empty() {
                return None;
            }
            Some((key.to_owned(), otlp_any_value(&attr["value"])))
        })
        .collect()
}

fn parse_unix_nano(value: &Value, field: &str) -> Result<u128, String> {
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("invalid {field} timestamp {s}"));
        }
        return trimmed
            .parse::<u128>()
            .map_err(|_| format!("invalid {field} timestamp {s}"));
    }
    if let Some(n) = value.as_u64() {
        return Ok(u128::from(n));
    }
    Err(format!("OTLP span requires integer or string {field}"))
}

fn parse_otlp_status(status: &Value) -> (SpanStatus, String) {
    let code = match status["code"].as_u64() {
        Some(2) => SpanStatus::Error,
        Some(1) => SpanStatus::Ok,
        Some(_) => SpanStatus::Unset,
        None => match status["code"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_uppercase()
            .as_str()
        {
            "STATUS_CODE_ERROR" | "ERROR" => SpanStatus::Error,
            "STATUS_CODE_OK" | "OK" => SpanStatus::Ok,
            _ => SpanStatus::Unset,
        },
    };
    let message = status["message"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_owned();
    (code, message)
}

fn parse_span_kind(kind: &Value) -> String {
    if let Some(n) = kind.as_u64() {
        return match n {
            1 => "internal",
            2 => "server",
            3 => "client",
            4 => "producer",
            5 => "consumer",
            _ => "",
        }
        .to_owned();
    }
    let raw = kind.as_str().unwrap_or_default().trim();
    match raw.to_ascii_uppercase().as_str() {
        "" | "0" | "SPAN_KIND_UNSPECIFIED" => String::new(),
        "SPAN_KIND_INTERNAL" | "INTERNAL" => "internal".into(),
        "SPAN_KIND_SERVER" | "SERVER" => "server".into(),
        "SPAN_KIND_CLIENT" | "CLIENT" => "client".into(),
        "SPAN_KIND_PRODUCER" | "PRODUCER" => "producer".into(),
        "SPAN_KIND_CONSUMER" | "CONSUMER" => "consumer".into(),
        _ => raw.to_owned(),
    }
}

fn parse_compact(
    items: &[Value],
    title: Option<String>,
    trace_id: Option<String>,
    source_lang: &'static str,
) -> Result<ParsedTrace, String> {
    if items.is_empty() || items.len() > MAX_SPANS {
        return Err("trace preview requires 1–256 spans".into());
    }
    let mut spans = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        let name = item["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("trace spans require non-empty name")?
            .to_owned();
        let id = item["id"]
            .as_str()
            .or_else(|| item["span_id"].as_str())
            .or_else(|| item["spanId"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("span-{}", idx + 1));
        let parent_id = item["parent"]
            .as_str()
            .or_else(|| item["parent_id"].as_str())
            .or_else(|| item["parentSpanId"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let service = item["service"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("default")
            .to_owned();

        let start_ms = item["start_ms"]
            .as_f64()
            .or_else(|| item["start"].as_f64())
            .ok_or_else(|| format!("span {name} requires numeric start_ms"))?;
        if !(0.0..=1e12).contains(&start_ms) {
            return Err(format!(
                "span {name} start_ms must be finite and nonnegative"
            ));
        }
        let duration_ms = if let Some(dur) = item["duration_ms"]
            .as_f64()
            .or_else(|| item["duration"].as_f64())
        {
            if !(0.0..=1e12).contains(&dur) {
                return Err(format!(
                    "span {name} duration_ms must be finite and nonnegative"
                ));
            }
            dur
        } else if let Some(end) = item["end_ms"].as_f64().or_else(|| item["end"].as_f64()) {
            if !(start_ms..=1e12).contains(&end) {
                return Err(format!("span {name} end_ms must be finite and >= start_ms"));
            }
            end - start_ms
        } else {
            return Err(format!("span {name} requires duration_ms or end_ms"));
        };

        let mut status = match item["status"].as_str().map(str::trim) {
            None | Some("") => SpanStatus::Unset,
            Some(s) => match s.to_ascii_lowercase().as_str() {
                "ok" => SpanStatus::Ok,
                "unset" => SpanStatus::Unset,
                "error" | "err" => SpanStatus::Error,
                _ => return Err(format!("unsupported span status {s}")),
            },
        };
        let mut status_message = item["status_message"]
            .as_str()
            .or_else(|| item["message"].as_str())
            .unwrap_or_default()
            .trim()
            .to_owned();
        if let Some(err_str) = item["error"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            status = SpanStatus::Error;
            if status_message.is_empty() {
                status_message = err_str.to_owned();
            }
        } else if item["error"].as_bool() == Some(true) {
            status = SpanStatus::Error;
        }

        let attributes = if item["attributes"].is_array() {
            parse_otlp_attributes(&item["attributes"])
        } else {
            item["attributes"]
                .as_object()
                .into_iter()
                .flatten()
                .take(MAX_ATTRS)
                .map(|(k, v)| {
                    let val = match v {
                        Value::String(s) => s.clone(),
                        Value::Null => String::new(),
                        _ => v.to_string(),
                    };
                    (k.clone(), val)
                })
                .collect()
        };

        spans.push(TraceSpan {
            id,
            parent_id,
            service,
            name,
            kind: parse_span_kind(&item["kind"]),
            start_ms,
            duration_ms,
            status,
            status_message,
            attributes,
        });
    }
    Ok(ParsedTrace {
        title,
        trace_id,
        source_lang,
        spans,
    })
}

fn validate_and_order(spans: &[TraceSpan]) -> Result<Vec<(usize, usize)>, String> {
    let mut id_to_idx: HashMap<&str, usize> = HashMap::with_capacity(spans.len());
    for (idx, span) in spans.iter().enumerate() {
        if id_to_idx.insert(span.id.as_str(), idx).is_some() {
            return Err(format!("duplicate span id {}", span.id));
        }
    }

    let mut parent_indices: Vec<Option<usize>> = Vec::with_capacity(spans.len());
    for (idx, span) in spans.iter().enumerate() {
        let parent_idx = span
            .parent_id
            .as_deref()
            .and_then(|pid| id_to_idx.get(pid).copied());
        if parent_idx == Some(idx) {
            return Err(format!("span {} cannot be its own parent", span.id));
        }
        parent_indices.push(parent_idx);
    }

    // Cycle check across parent chains.
    for start in 0..spans.len() {
        let mut cursor = parent_indices[start];
        let mut seen = HashSet::new();
        seen.insert(start);
        while let Some(parent) = cursor {
            if !seen.insert(parent) {
                return Err("trace parent links contain a cycle".into());
            }
            cursor = parent_indices[parent];
        }
    }

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); spans.len()];
    let mut roots = Vec::new();
    for (idx, parent_idx) in parent_indices.iter().enumerate() {
        match parent_idx {
            Some(parent) => children[*parent].push(idx),
            None => roots.push(idx),
        }
    }

    let cmp_spans = |&a: &usize, &b: &usize| {
        spans[a]
            .start_ms
            .total_cmp(&spans[b].start_ms)
            .then_with(|| a.cmp(&b))
    };
    roots.sort_by(cmp_spans);
    for group in &mut children {
        group.sort_by(cmp_spans);
    }

    let mut ordered = Vec::with_capacity(spans.len());
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for root in roots.into_iter().rev() {
        stack.push((root, 0));
    }
    while let Some((idx, depth)) = stack.pop() {
        ordered.push((idx, depth.min(16)));
        for &child in children[idx].iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    Ok(ordered)
}

fn render_svg(
    title: &str,
    trace_id: Option<&str>,
    spans: &[(&TraceSpan, usize)],
    width: u32,
    theme: Option<&crate::Theme>,
) -> String {
    let palette: Vec<String> = match theme {
        Some(t) if !t.chart_colors().is_empty() => t.chart_colors().to_vec(),
        _ => DEFAULT_PALETTE.iter().map(|s| (*s).to_owned()).collect(),
    };
    let ink = theme.and_then(|t| t.color("text")).unwrap_or("#1f2937");
    let primary = theme.and_then(|t| t.color("primary")).unwrap_or("#2563eb");
    let stripe = theme
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#94a3b8");
    let error_color = "#dc2626";

    let mut services: Vec<&str> = Vec::new();
    let mut service_colors: HashMap<&str, &str> = HashMap::new();
    let mut error_count = 0usize;
    let mut min_start = f64::INFINITY;
    let mut max_end = 0.0_f64;

    for &(span, _) in spans {
        if span.status == SpanStatus::Error {
            error_count += 1;
        }
        min_start = min_start.min(span.start_ms);
        max_end = max_end.max(span.start_ms + span.duration_ms);
        if !service_colors.contains_key(span.service.as_str()) {
            let color = palette[services.len() % palette.len()].as_str();
            services.push(span.service.as_str());
            service_colors.insert(span.service.as_str(), color);
        }
    }
    if !min_start.is_finite() {
        min_start = 0.0;
    }
    let total_span = (max_end - min_start).max(0.001);

    let pad_x = 16.0_f64;
    let total_w = f64::from(width);
    let inner_w = total_w - pad_x * 2.0;

    // Layout service legend across wrapped rows so chips never collide at width=480.
    let legend_start_y = 52.0_f64;
    let mut legend_items: Vec<(f64, f64, &str, &str)> = Vec::new();
    let mut lx = pad_x;
    let mut ly = legend_start_y;
    for &svc in &services {
        let label = truncate_chars(svc, 24);
        let item_w = 18.0 + (label.chars().count() as f64) * 6.5 + 14.0;
        if lx > pad_x && lx + item_w > total_w - pad_x {
            lx = pad_x;
            ly += 18.0;
        }
        legend_items.push((lx, ly, svc, service_colors[svc]));
        lx += item_w;
    }
    let legend_bottom = if legend_items.is_empty() {
        legend_start_y
    } else {
        ly + 18.0
    };

    let axis_y = legend_bottom + 14.0;
    let rows_top = axis_y + 10.0;
    let row_h = 26.0_f64;
    let total_h = (rows_top + spans.len() as f64 * row_h + 16.0).ceil() as u32;

    let label_pane_w = (total_w * 0.36).clamp(180.0, 320.0);
    let bar_x = pad_x + label_pane_w + 12.0;
    let bar_area_w = (total_w - pad_x - bar_x - 58.0).max(96.0);

    let mut summary_parts = vec![
        format!(
            "{} {}",
            spans.len(),
            if spans.len() == 1 { "span" } else { "spans" }
        ),
        format!(
            "{} {}",
            services.len(),
            if services.len() == 1 {
                "service"
            } else {
                "services"
            }
        ),
        format_ms(total_span),
    ];
    if error_count > 0 {
        summary_parts.push(format!(
            "{error_count} error{}",
            if error_count == 1 { "" } else { "s" }
        ));
    }
    if let Some(tid) = trace_id {
        summary_parts.push(format!("trace {}", truncate_chars(tid, 16)));
    }
    let summary = summary_parts.join(" · ");

    let mut svg = String::with_capacity(4_096);
    writeln!(
        svg,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {total_h}\" width=\"{width}\" height=\"{total_h}\" role=\"img\" aria-label=\"{}\">",
        escape(title)
    )
    .unwrap();
    writeln!(
        svg,
        "<style>text{{font-family:system-ui,-apple-system,sans-serif;fill:{ink}}}.tw-title{{font-size:15px;font-weight:700}}.tw-sub{{font-size:11.5px;opacity:.76}}.tw-tick{{font-size:10.5px;opacity:.7;font-variant-numeric:tabular-nums}}.tw-label{{font-size:12px}}.tw-dur{{font-size:11px;font-variant-numeric:tabular-nums;opacity:.85}}</style>"
    )
    .unwrap();

    // Accent header indicator and title/summary.
    writeln!(
        svg,
        "<rect x=\"{pad_x}\" y=\"13\" width=\"4\" height=\"26\" rx=\"2\" fill=\"{primary}\"/>"
    )
    .unwrap();
    writeln!(
        svg,
        "<text class=\"tw-title\" x=\"{:.1}\" y=\"24\">{}</text>",
        pad_x + 11.0,
        escape(&truncate_chars(title, ((inner_w - 16.0) / 8.0) as usize))
    )
    .unwrap();
    writeln!(
        svg,
        "<text class=\"tw-sub\" x=\"{:.1}\" y=\"39\">{}</text>",
        pad_x + 11.0,
        escape(&truncate_chars(&summary, ((inner_w - 16.0) / 6.2) as usize))
    )
    .unwrap();

    // Service legend.
    for (x, y, svc, color) in legend_items {
        let label = truncate_chars(svc, 24);
        writeln!(
            svg,
            "<rect x=\"{x:.1}\" y=\"{:.1}\" width=\"9\" height=\"9\" rx=\"2\" fill=\"{color}\"/>",
            y - 8.0
        )
        .unwrap();
        writeln!(
            svg,
            "<text class=\"tw-sub\" x=\"{:.1}\" y=\"{y:.1}\">{}</text>",
            x + 13.0,
            escape(&label)
        )
        .unwrap();
    }

    // Time axis & gridlines.
    let grid_bottom = rows_top + spans.len() as f64 * row_h;
    writeln!(
        svg,
        "<line x1=\"{bar_x:.1}\" y1=\"{axis_y:.1}\" x2=\"{:.1}\" y2=\"{axis_y:.1}\" stroke=\"{ink}\" stroke-opacity=\"0.25\" stroke-width=\"1\"/>",
        bar_x + bar_area_w
    )
    .unwrap();
    for step in 0..=4 {
        let frac = f64::from(step) / 4.0;
        let x = bar_x + frac * bar_area_w;
        let anchor = match step {
            0 => "start",
            4 => "end",
            _ => "middle",
        };
        let tick_label = format_ms(frac * total_span);
        writeln!(
            svg,
            "<line x1=\"{x:.1}\" y1=\"{axis_y:.1}\" x2=\"{x:.1}\" y2=\"{grid_bottom:.1}\" stroke=\"{ink}\" stroke-opacity=\"0.12\" stroke-width=\"1\"/>"
        )
        .unwrap();
        writeln!(
            svg,
            "<text class=\"tw-tick\" x=\"{x:.1}\" y=\"{:.1}\" text-anchor=\"{anchor}\">{}</text>",
            axis_y - 4.0,
            escape(&tick_label)
        )
        .unwrap();
    }

    // Span rows.
    for (row_idx, &(span, depth)) in spans.iter().enumerate() {
        let y = rows_top + row_idx as f64 * row_h;
        if row_idx % 2 == 0 {
            writeln!(
                svg,
                "<rect x=\"{pad_x:.1}\" y=\"{y:.1}\" width=\"{inner_w:.1}\" height=\"{row_h:.1}\" rx=\"3\" fill=\"{stripe}\" fill-opacity=\"0.16\"/>"
            )
            .unwrap();
        }
        let indent = f64::from((depth.min(10) * 12) as u32);
        let dot_x = pad_x + 6.0 + indent;
        let mid_y = y + row_h / 2.0;
        let svc_color = service_colors[span.service.as_str()];
        let is_err = span.status == SpanStatus::Error;
        let dot_fill = if is_err { error_color } else { svc_color };

        writeln!(
            svg,
            "<circle cx=\"{dot_x:.1}\" cy=\"{mid_y:.1}\" r=\"3.5\" fill=\"{dot_fill}\"/>"
        )
        .unwrap();

        let text_x = dot_x + 8.0;
        let max_label_px = (bar_x - 8.0 - text_x).max(40.0);
        let max_chars = ((max_label_px / 6.6) as usize).max(6);
        let raw_label = if is_err {
            format!("[ERR] {}", span.name)
        } else {
            span.name.clone()
        };
        let label = truncate_chars(&raw_label, max_chars);
        let label_style = if is_err {
            format!(" style=\"fill:{error_color};font-weight:600\"")
        } else {
            String::new()
        };
        writeln!(
            svg,
            "<text class=\"tw-label\" x=\"{text_x:.1}\" y=\"{:.1}\"{label_style}>{}</text>",
            mid_y + 4.0,
            escape(&label)
        )
        .unwrap();

        // Span duration bar.
        let rel_start = (span.start_ms - min_start).max(0.0);
        let bx = bar_x + (rel_start / total_span) * bar_area_w;
        let raw_bw = (span.duration_ms / total_span) * bar_area_w;
        let bw = raw_bw.max(3.0).min((bar_x + bar_area_w - bx).max(3.0));
        let bar_y = y + 6.0;
        let bar_h = row_h - 12.0;
        let bar_fill = if is_err { error_color } else { svc_color };
        writeln!(
            svg,
            "<rect x=\"{bx:.1}\" y=\"{bar_y:.1}\" width=\"{bw:.1}\" height=\"{bar_h:.1}\" rx=\"3\" fill=\"{bar_fill}\"/>"
        )
        .unwrap();

        let dur_label = format_ms(span.duration_ms);
        writeln!(
            svg,
            "<text class=\"tw-dur\" x=\"{:.1}\" y=\"{:.1}\">{}</text>",
            bx + bw + 6.0,
            mid_y + 3.5,
            escape(&dur_label)
        )
        .unwrap();
    }

    svg.push_str("</svg>");
    svg
}

fn render_structured(
    config: &RenderConfig<'_>,
    trace_id: Option<&str>,
    spans: &[(&TraceSpan, usize)],
    layout: TraceLayout,
) -> Result<String, String> {
    let mut services = HashSet::new();
    let mut errors = 0usize;
    let mut min_start = f64::INFINITY;
    let mut max_end = 0.0_f64;
    for &(span, _) in spans {
        services.insert(span.service.as_str());
        if span.status == SpanStatus::Error {
            errors += 1;
        }
        min_start = min_start.min(span.start_ms);
        max_end = max_end.max(span.start_ms + span.duration_ms);
    }
    if !min_start.is_finite() {
        min_start = 0.0;
    }
    let total_span = (max_end - min_start).max(0.0);

    let entries: Vec<Entry> = spans
        .iter()
        .map(|&(span, depth)| {
            let indent = "  ".repeat(depth);
            let status_text = if span.status_message.is_empty() {
                span.status.label().to_owned()
            } else {
                format!("{}: {}", span.status.label(), span.status_message)
            };
            let attr_cell = if layout == TraceLayout::Tree {
                Cell::Fields {
                    values: span.attributes.clone(),
                    table_labels: true,
                }
            } else {
                Cell::Text(
                    span.attributes
                        .iter()
                        .map(|(k, v)| format!("{k}={v}"))
                        .collect::<Vec<_>>()
                        .join(", "),
                )
            };
            Entry {
                name: format!("{indent}{}", span.name),
                cells: vec![
                    Cell::Text(span.service.clone()),
                    Cell::Text(format_ms(span.start_ms)),
                    Cell::Text(format_ms(span.duration_ms)),
                    Cell::Text(status_text),
                    Cell::Text(span.kind.clone()),
                    attr_cell,
                ],
            }
        })
        .collect();

    let columns: Vec<String> = [
        "Span",
        "Service",
        "Start",
        "Duration",
        "Status",
        "Kind",
        "Attributes",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();

    let span_count = spans.len().to_string();
    let svc_count = services.len().to_string();
    let err_count = errors.to_string();
    let total_dur = format_ms(total_span);

    if layout == TraceLayout::Table {
        let mut html = table(
            config.title,
            &["Trace ID", "Spans", "Services", "Errors", "Duration"],
            [vec![
                trace_id.unwrap_or_default().to_owned(),
                span_count,
                svc_count,
                err_count,
                total_dur,
            ]],
        );
        let col_refs: Vec<&str> = columns.iter().map(String::as_str).collect();
        let rows = entries.iter().map(|entry| {
            std::iter::once(entry.name.clone())
                .chain(entry.cells.iter().map(Cell::table_text))
                .collect()
        });
        html.push_str(&table("Spans", &col_refs, rows));
        if config.include_source {
            append_source_disclosure(&mut html, config);
        }
        return Ok(html);
    }

    let sections = [Section {
        title: "Spans".into(),
        columns,
        entries,
    }];
    let mut overview: Vec<(&str, &str)> = Vec::new();
    if let Some(tid) = trace_id {
        overview.push(("Trace ID", tid));
    }
    overview.extend([
        ("Spans", span_count.as_str()),
        ("Services", svc_count.as_str()),
        ("Errors", err_count.as_str()),
        ("Duration", total_dur.as_str()),
    ]);
    Ok(render_tree(config, &overview, &sections))
}

fn format_ms(ms: f64) -> String {
    if ms >= 1_000.0 {
        format!("{:.2} s", ms / 1_000.0)
    } else if ms >= 10.0 {
        format!("{ms:.1} ms")
    } else if ms >= 0.1 || ms == 0.0 {
        format!("{ms:.2} ms")
    } else {
        format!("{:.0} µs", ms * 1_000.0)
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in text.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}
