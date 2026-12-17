// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    render_source_only, source_label_for_lang,
};

use super::{
    MAX_SPEC_ROWS, Rendered, attribute, entries as obj_entries, items, nonempty_attr,
    render_disclosure_view, repr, text, value_with_lang,
};

const MAX_DISPLAY_HEADERS: usize = 64;
const MAX_BODY_CHARS: usize = 512;

struct HttpExchange {
    method: String,
    url: String,
    status: Option<u16>,
    status_text: String,
    time_ms: Option<f64>,
    req_headers: Vec<(String, String)>,
    req_body: String,
    res_headers: Vec<(String, String)>,
    res_body: String,
}

pub(super) fn render(source: &str, attrs: &str, allow_exchange: bool) -> Rendered {
    let method_filter = attribute(attrs, "method").map(|m| m.trim().to_ascii_uppercase());
    let status_filter = match attribute(attrs, "status") {
        Some(raw) => Some(parse_status_filter(&raw)?),
        None => None,
    };
    let show_headers = match attribute(attrs, "headers").as_deref() {
        None | Some("true") => true,
        Some("false") => false,
        Some(_) => return Err("expected headers=true or false".into()),
    };
    let mask = super::config::parse_mask_attr(attrs)?;
    let layout = parse_layout(attrs, Layout::Tree, !allow_exchange)?;
    let include_source = parse_include_source(attrs)?;

    let (creator, exchanges, default_title, source_lang) = if allow_exchange {
        parse_http_exchange_or_har(source)?
    } else {
        let root: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
        let (creator, list) = parse_har_root(&root)?;
        (creator, list, "HAR".to_owned(), "json")
    };

    let title = nonempty_attr(attrs, "title").unwrap_or(default_title);
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang,
        source_label: source_label_for_lang(source_lang),
        include_source,
    };
    if layout == Layout::Source {
        return Ok(render_source_only(&config));
    }

    let mut status_buckets: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut total_time = 0.0_f64;
    let mut has_timing = false;
    let mut section_entries = Vec::new();

    for ex in &exchanges {
        if let Some(code) = ex.status {
            let bucket = match code {
                100..=199 => "1xx",
                200..=299 => "2xx",
                300..=399 => "3xx",
                400..=499 => "4xx",
                500..=599 => "5xx",
                _ => "other",
            };
            *status_buckets.entry(bucket).or_insert(0) += 1;
        }
        if let Some(ms) = ex.time_ms
            && ms.is_finite()
            && ms >= 0.0
        {
            has_timing = true;
            total_time += ms;
        }
        if method_filter
            .as_deref()
            .is_some_and(|wanted| !ex.method.eq_ignore_ascii_case(wanted))
        {
            continue;
        }
        if let Some(filter) = status_filter
            && !ex.status.is_some_and(|code| filter.matches(code))
        {
            continue;
        }

        let display_url = if mask {
            redact_har_url(&ex.url)
        } else {
            ex.url.clone()
        };
        let summary_name = format!("{} {}", ex.method, display_url);
        let status_label = match (ex.status, ex.status_text.is_empty()) {
            (Some(code), false) => format!("{code} {}", ex.status_text),
            (Some(code), true) => code.to_string(),
            (None, _) => String::new(),
        };
        let time_label = ex.time_ms.map(format_duration).unwrap_or_default();
        let req_headers_str = format_headers(&ex.req_headers, mask);
        let res_headers_str = format_headers(&ex.res_headers, mask);
        let mut cells = vec![Cell::Text(status_label), Cell::Text(time_label)];
        if show_headers {
            cells.push(Cell::Text(req_headers_str));
        }
        cells.push(Cell::Text(truncate_body(&ex.req_body)));
        if show_headers {
            cells.push(Cell::Text(res_headers_str));
        }
        cells.push(Cell::Text(truncate_body(&ex.res_body)));
        section_entries.push(Entry {
            name: summary_name,
            cells,
        });
    }

    let columns: Vec<String> = if show_headers {
        [
            "Request",
            "Status",
            "Time",
            "Request headers",
            "Request body",
            "Response headers",
            "Response body",
        ]
        .into_iter()
        .map(str::to_owned)
        .collect()
    } else {
        ["Request", "Status", "Time", "Request body", "Response body"]
            .into_iter()
            .map(str::to_owned)
            .collect()
    };

    let sections = if section_entries.is_empty() {
        Vec::new()
    } else {
        vec![Section {
            title: "Exchanges".into(),
            columns,
            entries: section_entries,
        }]
    };

    let exchange_count = exchanges.len().to_string();
    let statuses_summary = status_buckets
        .into_iter()
        .map(|(bucket, count)| format!("{bucket}: {count}"))
        .collect::<Vec<_>>()
        .join(", ");
    let total_time_str = if has_timing {
        format_duration(total_time)
    } else {
        String::new()
    };

    let format_upper = source_lang.to_ascii_uppercase();
    let overview = [
        ("Format", format_upper.as_str()),
        ("Creator", creator.as_str()),
        ("Exchanges", exchange_count.as_str()),
        ("Statuses", statuses_summary.as_str()),
        ("Total time", total_time_str.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

#[derive(Clone, Copy)]
enum StatusFilter {
    Exact(u16),
    Class(u16),
}

impl StatusFilter {
    fn matches(self, code: u16) -> bool {
        match self {
            Self::Exact(target) => code == target,
            Self::Class(hundreds) => code / 100 == hundreds,
        }
    }
}

fn parse_status_filter(raw: &str) -> Result<StatusFilter, String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if let Some(prefix) = trimmed.strip_suffix("xx")
        && prefix.len() == 1
        && matches!(prefix.as_bytes()[0], b'1'..=b'5')
    {
        return Ok(StatusFilter::Class(u16::from(prefix.as_bytes()[0] - b'0')));
    }
    if trimmed.len() == 3
        && trimmed.bytes().all(|b| b.is_ascii_digit())
        && let Ok(code) = trimmed.parse::<u16>()
        && (100..=599).contains(&code)
    {
        return Ok(StatusFilter::Exact(code));
    }
    Err("expected status filter like 200 or 2xx".into())
}

fn parse_har_root(root: &Value) -> Result<(String, Vec<HttpExchange>), String> {
    let log = &root["log"];
    let entries = log["entries"]
        .as_array()
        .ok_or("expected a HAR 1.2 document with log.entries")?;
    if entries.len() > MAX_SPEC_ROWS {
        return Err("HAR preview exceeds 1024 entries".into());
    }
    let creator_name = text(&log["creator"]["name"]);
    let creator_ver = text(&log["creator"]["version"]);
    let creator = match (creator_name.is_empty(), creator_ver.is_empty()) {
        (false, false) => format!("{creator_name} {creator_ver}"),
        (false, true) => creator_name.to_owned(),
        _ => String::new(),
    };
    let mut exchanges = Vec::with_capacity(entries.len());
    for entry in entries {
        let req = &entry["request"];
        let res = &entry["response"];
        let method = text(&req["method"]).trim().to_ascii_uppercase();
        let url = text(&req["url"]).trim().to_owned();
        if method.is_empty() || url.is_empty() {
            return Err("HAR entries require request.method and request.url".into());
        }
        let status = res["status"].as_u64().and_then(|v| u16::try_from(v).ok());
        let status_text = text(&res["statusText"]).trim().to_owned();
        let time_ms = entry["time"]
            .as_f64()
            .filter(|t| t.is_finite() && *t >= 0.0);
        let req_headers = collect_har_headers(&req["headers"]);
        let res_headers = collect_har_headers(&res["headers"]);
        let req_body = text(&req["postData"]["text"]).to_owned();
        let res_body = text(&res["content"]["text"]).to_owned();
        exchanges.push(HttpExchange {
            method,
            url,
            status,
            status_text,
            time_ms,
            req_headers,
            req_body,
            res_headers,
            res_body,
        });
    }
    Ok((creator, exchanges))
}

fn collect_har_headers(value: &Value) -> Vec<(String, String)> {
    items(value)
        .take(MAX_DISPLAY_HEADERS)
        .filter_map(|item| {
            let name = text(&item["name"]).trim();
            if name.is_empty() {
                return None;
            }
            Some((name.to_owned(), repr(&item["value"])))
        })
        .collect()
}

fn parse_http_exchange_or_har(
    source: &str,
) -> Result<(String, Vec<HttpExchange>, String, &'static str), String> {
    let trimmed = source.trim_start();
    if let Some(first_line) = trimmed.lines().find(|line| !line.trim().is_empty())
        && !trimmed.starts_with(['{', '['])
        && is_raw_http_request_line(first_line.trim())
    {
        let exchange = parse_raw_http(source)?;
        return Ok((
            String::new(),
            vec![exchange],
            "HTTP exchange".into(),
            "http",
        ));
    }

    let (root, source_lang) = value_with_lang(source)?;
    if root.get("log").is_some_and(|log| log["entries"].is_array()) {
        let (creator, list) = parse_har_root(&root)?;
        return Ok((creator, list, "HAR".into(), source_lang));
    }
    let items_slice: Vec<&Value> = if let Some(arr) = root["exchanges"].as_array() {
        arr.iter().collect()
    } else if let Some(arr) = root.as_array() {
        arr.iter().collect()
    } else if root.is_object() && root.get("request").is_some() {
        vec![&root]
    } else {
        return Err("expected HAR JSON, YAML/JSON HTTP exchange, or raw HTTP/1.1 exchange".into());
    };
    if items_slice.is_empty() || items_slice.len() > MAX_SPEC_ROWS {
        return Err("expected 1–1024 HTTP exchanges".into());
    }
    let mut exchanges = Vec::with_capacity(items_slice.len());
    for item in items_slice {
        let req = &item["request"];
        let res = &item["response"];
        let method = text(&req["method"]).trim().to_ascii_uppercase();
        let url = req["url"]
            .as_str()
            .or_else(|| req["path"].as_str())
            .or_else(|| req["target"].as_str())
            .map(str::trim)
            .unwrap_or_default()
            .to_owned();
        if method.is_empty() || url.is_empty() {
            return Err("HTTP exchange request requires method and url/path".into());
        }
        let status = res["status"].as_u64().and_then(|v| u16::try_from(v).ok());
        let status_text = repr(&res["status_text"]);
        let time_ms = item["duration_ms"]
            .as_f64()
            .or_else(|| item["time_ms"].as_f64())
            .or_else(|| item["time"].as_f64())
            .filter(|t| t.is_finite() && *t >= 0.0);
        exchanges.push(HttpExchange {
            method,
            url,
            status,
            status_text,
            time_ms,
            req_headers: collect_flexible_headers(&req["headers"]),
            req_body: repr(&req["body"]),
            res_headers: collect_flexible_headers(&res["headers"]),
            res_body: repr(&res["body"]),
        });
    }
    let default_title = root["title"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("HTTP exchange")
        .to_owned();
    Ok((String::new(), exchanges, default_title, source_lang))
}

fn collect_flexible_headers(value: &Value) -> Vec<(String, String)> {
    if value.is_array() {
        return collect_har_headers(value);
    }
    obj_entries(value)
        .take(MAX_DISPLAY_HEADERS)
        .map(|(k, v)| (k.to_owned(), repr(v)))
        .collect()
}

fn is_raw_http_request_line(line: &str) -> bool {
    let mut parts = line.split_whitespace();
    let Some(method) = parts.next() else {
        return false;
    };
    let Some(target) = parts.next() else {
        return false;
    };
    let version = parts.next();
    if parts.next().is_some() {
        return false;
    }
    !method.is_empty()
        && method
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_uppercase())
        && !method.ends_with('-')
        && method.bytes().all(|b| b.is_ascii_uppercase() || b == b'-')
        && !target.is_empty()
        && version.is_none_or(|v| v.starts_with("HTTP/"))
}

fn is_http_response_line(line: &str) -> bool {
    let mut parts = line.split_whitespace();
    let Some(ver) = parts.next() else {
        return false;
    };
    let Some(code) = parts.next() else {
        return false;
    };
    ver.starts_with("HTTP/") && code.len() == 3 && code.bytes().all(|b| b.is_ascii_digit())
}

fn parse_raw_http(source: &str) -> Result<HttpExchange, String> {
    let normalized = source.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let start = lines
        .iter()
        .position(|line| !line.trim().is_empty())
        .ok_or("empty HTTP exchange")?;
    let mut req_parts = lines[start].split_whitespace();
    let method = req_parts
        .next()
        .ok_or("missing HTTP request method")?
        .to_owned();
    let url = req_parts
        .next()
        .ok_or("missing HTTP request target")?
        .to_owned();

    let mut idx = start + 1;
    let mut req_headers = Vec::new();
    while idx < lines.len() {
        let line = lines[idx];
        if line.trim().is_empty() {
            idx += 1;
            break;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| format!("malformed HTTP header line: {line}"))?;
        if req_headers.len() < MAX_DISPLAY_HEADERS {
            req_headers.push((name.trim().to_owned(), value.trim().to_owned()));
        }
        idx += 1;
    }

    let response_start = (idx..lines.len()).find(|&pos| {
        let trimmed = lines[pos].trim();
        is_http_response_line(trimmed) && (pos == idx || lines[pos - 1].trim().is_empty())
    });

    let req_body = match response_start {
        Some(res_idx) => lines[idx..res_idx].join("\n").trim().to_owned(),
        None => lines[idx..].join("\n").trim().to_owned(),
    };

    let (status, status_text, res_headers, res_body) = if let Some(res_idx) = response_start {
        let line_trimmed = lines[res_idx].trim();
        let (_, after_ver) = line_trimmed
            .split_once(char::is_whitespace)
            .unwrap_or((line_trimmed, ""));
        let after_ver = after_ver.trim_start();
        let (code_str, reason_raw) = after_ver
            .split_once(char::is_whitespace)
            .unwrap_or((after_ver, ""));
        let code = code_str
            .parse::<u16>()
            .map_err(|_| format!("invalid HTTP status code {code_str}"))?;
        let reason = reason_raw.trim().to_owned();
        let mut r_idx = res_idx + 1;
        let mut headers = Vec::new();
        while r_idx < lines.len() {
            let line = lines[r_idx];
            if line.trim().is_empty() {
                r_idx += 1;
                break;
            }
            let (name, value) = line
                .split_once(':')
                .ok_or_else(|| format!("malformed HTTP response header: {line}"))?;
            if headers.len() < MAX_DISPLAY_HEADERS {
                headers.push((name.trim().to_owned(), value.trim().to_owned()));
            }
            r_idx += 1;
        }
        let body = lines[r_idx..].join("\n").trim().to_owned();
        (Some(code), reason, headers, body)
    } else {
        (None, String::new(), Vec::new(), String::new())
    };

    Ok(HttpExchange {
        method,
        url,
        status,
        status_text,
        time_ms: None,
        req_headers,
        req_body,
        res_headers,
        res_body,
    })
}

fn is_sensitive_har_header(name: &str, value: &str) -> bool {
    if value.trim().is_empty() {
        return false;
    }
    let lower = name.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "x-api-key"
            | "api-key"
            | "x-auth-token"
            | "x-access-token"
            | "x-csrf-token"
            | "x-xsrf-token"
            | "x-secret-key"
            | "proxy-authenticate"
            | "www-authenticate"
    ) || super::config::mask_secret_if_sensitive(name, value, true).1
}

fn format_headers(headers: &[(String, String)], mask: bool) -> String {
    headers
        .iter()
        .map(|(name, value)| {
            if mask && is_sensitive_har_header(name, value) {
                format!("{name}: ********")
            } else {
                format!("{name}: {value}")
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn redact_har_url(url: &str) -> String {
    let redacted_auth = super::config::redact_url_password(url);
    let working = redacted_auth.as_deref().unwrap_or(url);
    let (before_frag, frag) = match working.split_once('#') {
        Some((head, tail)) => (head, Some(tail)),
        None => (working, None),
    };
    let Some((base, query)) = before_frag.split_once('?') else {
        return working.to_owned();
    };
    let mut masked_any = false;
    let masked_pairs: Vec<String> = query
        .split('&')
        .map(|pair| {
            let Some((k, v)) = pair.split_once('=') else {
                return pair.to_owned();
            };
            let norm: String = k
                .trim()
                .chars()
                .map(|c| match c {
                    '-' | '.' => '_',
                    _ => c.to_ascii_lowercase(),
                })
                .collect();
            let is_sensitive_param = matches!(
                norm.as_str(),
                "token"
                    | "api_key"
                    | "apikey"
                    | "access_token"
                    | "refresh_token"
                    | "id_token"
                    | "secret"
                    | "client_secret"
                    | "password"
                    | "passwd"
                    | "auth"
                    | "sig"
                    | "signature"
                    | "session"
                    | "sessionid"
                    | "code"
                    | "key"
            ) || super::config::mask_secret_if_sensitive(k, v, true).1;
            if !v.is_empty() && is_sensitive_param {
                masked_any = true;
                format!("{k}=********")
            } else {
                pair.to_owned()
            }
        })
        .collect();
    if !masked_any {
        return working.to_owned();
    }
    let mut out = format!("{base}?{}", masked_pairs.join("&"));
    if let Some(f) = frag {
        out.push('#');
        out.push_str(f);
    }
    out
}

fn truncate_body(body: &str) -> String {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        String::new()
    } else {
        crate::util::truncate_chars(trimmed, MAX_BODY_CHARS)
    }
}

fn format_duration(ms: f64) -> String {
    if ms >= 1_000.0 {
        format!("{:.2} s", ms / 1_000.0)
    } else if ms >= 10.0 {
        format!("{ms:.0} ms")
    } else {
        format!("{ms:.1} ms")
    }
}
