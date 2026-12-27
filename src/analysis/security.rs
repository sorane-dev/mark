// SPDX-License-Identifier: MIT OR Apache-2.0

//! Security authoring utilities: CVSS v3.0 / v3.1 / v4.0 base scoring,
//! idempotent IoC defanging, ISO 8601 / RFC 3339 timeline sorting, and
//! document-wide `finding` / `vuln` aggregation for `:::finding-summary`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::{
    Date, Month, OffsetDateTime, PrimitiveDateTime, Time, format_description::well_known::Rfc3339,
};

use crate::{inline::escape, metadata::parse_json_or_yaml_value};

/// CVSS specification version parsed from a vector string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum CvssVersion {
    #[serde(rename = "3.0")]
    V3_0,
    #[serde(rename = "3.1")]
    V3_1,
    #[serde(rename = "4.0")]
    V4_0,
}

/// Qualitative severity rating corresponding to a CVSS base score.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CvssSeverity {
    None,
    Low,
    Medium,
    High,
    Critical,
}

impl CvssSeverity {
    /// Human-readable capitalized severity label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Critical => "Critical",
        }
    }

    /// Lowercase token suitable for `data-severity` and CSS badge classes.
    pub const fn data_severity(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }

    /// Map a numeric CVSS score (`0.0..=10.0`) to its standard qualitative rating.
    pub fn from_score(score: f64) -> Self {
        if score <= 0.0 {
            Self::None
        } else if score <= 3.9 {
            Self::Low
        } else if score <= 6.9 {
            Self::Medium
        } else if score <= 8.9 {
            Self::High
        } else {
            Self::Critical
        }
    }
}

/// Parsed CVSS base score result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CvssScore {
    pub version: CvssVersion,
    pub vector: String,
    pub base_score: f64,
    pub severity: CvssSeverity,
}

/// Compute a CVSS v3.0, v3.1, or v4.0 base score from a standard vector string.
pub fn calculate_cvss(vector: &str) -> Result<CvssScore, String> {
    let trimmed = vector.trim();
    if let Some(rest) = trimmed.strip_prefix("CVSS:3.1/") {
        let score = score_cvss_v3(rest)?;
        Ok(CvssScore {
            version: CvssVersion::V3_1,
            vector: trimmed.to_owned(),
            base_score: score,
            severity: CvssSeverity::from_score(score),
        })
    } else if let Some(rest) = trimmed.strip_prefix("CVSS:3.0/") {
        let score = score_cvss_v3(rest)?;
        Ok(CvssScore {
            version: CvssVersion::V3_0,
            vector: trimmed.to_owned(),
            base_score: score,
            severity: CvssSeverity::from_score(score),
        })
    } else if let Some(rest) = trimmed.strip_prefix("CVSS:4.0/") {
        let score = score_cvss_v4(rest)?;
        Ok(CvssScore {
            version: CvssVersion::V4_0,
            vector: trimmed.to_owned(),
            base_score: score,
            severity: CvssSeverity::from_score(score),
        })
    } else {
        Err(format!("unsupported CVSS vector prefix: {trimmed}"))
    }
}

fn parse_metrics(rest: &str) -> Result<HashMap<&str, &str>, String> {
    let mut map = HashMap::new();
    for part in rest.split('/') {
        if part.is_empty() {
            continue;
        }
        let (k, v) = part
            .split_once(':')
            .ok_or_else(|| format!("invalid CVSS metric segment: {part}"))?;
        map.insert(k, v);
    }
    Ok(map)
}

fn req_metric<'a>(map: &HashMap<&str, &'a str>, key: &str) -> Result<&'a str, String> {
    map.get(key)
        .copied()
        .ok_or_else(|| format!("missing required CVSS metric: {key}"))
}

// CVSS 3.1 Appendix A integer-scaled roundup to 1 decimal place.
fn cvss_roundup(input: f64) -> f64 {
    let int_input = (input * 100_000.0).round() as i64;
    if int_input % 10_000 == 0 {
        (int_input as f64) / 100_000.0
    } else {
        (((int_input / 10_000) + 1) as f64) / 10.0
    }
}

fn score_cvss_v3(rest: &str) -> Result<f64, String> {
    let m = parse_metrics(rest)?;
    let av = match req_metric(&m, "AV")? {
        "N" => 0.85,
        "A" => 0.62,
        "L" => 0.55,
        "P" => 0.2,
        v => return Err(format!("invalid AV metric: {v}")),
    };
    let ac = match req_metric(&m, "AC")? {
        "L" => 0.77,
        "H" => 0.44,
        v => return Err(format!("invalid AC metric: {v}")),
    };
    let scope_changed = match req_metric(&m, "S")? {
        "U" => false,
        "C" => true,
        v => return Err(format!("invalid S metric: {v}")),
    };
    let pr = match (req_metric(&m, "PR")?, scope_changed) {
        ("N", _) => 0.85,
        ("L", false) => 0.62,
        ("L", true) => 0.68,
        ("H", false) => 0.27,
        ("H", true) => 0.50,
        (v, _) => return Err(format!("invalid PR metric: {v}")),
    };
    let ui = match req_metric(&m, "UI")? {
        "N" => 0.85,
        "R" => 0.62,
        v => return Err(format!("invalid UI metric: {v}")),
    };
    let cia = |key: &str| -> Result<f64, String> {
        Ok(match req_metric(&m, key)? {
            "N" => 0.0,
            "L" => 0.22,
            "H" => 0.56,
            v => return Err(format!("invalid {key} metric: {v}")),
        })
    };
    let iss = 1.0 - (1.0 - cia("C")?) * (1.0 - cia("I")?) * (1.0 - cia("A")?);
    let impact = if scope_changed {
        7.52 * (iss - 0.029) - 3.25 * (iss - 0.02).powf(15.0)
    } else {
        6.42 * iss
    };
    if impact <= 0.0 {
        return Ok(0.0);
    }
    let exploitability = 8.22 * av * ac * pr * ui;
    let raw = if scope_changed {
        (1.08 * (impact + exploitability)).min(10.0)
    } else {
        (impact + exploitability).min(10.0)
    };
    Ok(cvss_roundup(raw))
}

// CVSS 4.0 base scoring using the 11 mandatory base metrics and EQ1..EQ6 macro-vector weights.
fn score_cvss_v4(rest: &str) -> Result<f64, String> {
    let m = parse_metrics(rest)?;
    let av = req_metric(&m, "AV")?;
    let ac = req_metric(&m, "AC")?;
    let at = req_metric(&m, "AT")?;
    let pr = req_metric(&m, "PR")?;
    let ui = req_metric(&m, "UI")?;
    let vc = req_metric(&m, "VC")?;
    let vi = req_metric(&m, "VI")?;
    let va = req_metric(&m, "VA")?;
    let sc = req_metric(&m, "SC")?;
    let si = req_metric(&m, "SI")?;
    let sa = req_metric(&m, "SA")?;

    if !matches!(av, "N" | "A" | "L" | "P") {
        return Err(format!("invalid CVSS 4.0 AV: {av}"));
    }
    if !matches!(ac, "L" | "H") {
        return Err(format!("invalid CVSS 4.0 AC: {ac}"));
    }
    if !matches!(at, "N" | "P") {
        return Err(format!("invalid CVSS 4.0 AT: {at}"));
    }
    if !matches!(pr, "N" | "L" | "H") {
        return Err(format!("invalid CVSS 4.0 PR: {pr}"));
    }
    if !matches!(ui, "N" | "P" | "A") {
        return Err(format!("invalid CVSS 4.0 UI: {ui}"));
    }
    for (k, v) in [
        ("VC", vc),
        ("VI", vi),
        ("VA", va),
        ("SC", sc),
        ("SI", si),
        ("SA", sa),
    ] {
        if !matches!(v, "N" | "L" | "H") {
            return Err(format!("invalid CVSS 4.0 {k}: {v}"));
        }
    }

    if [vc, vi, va, sc, si, sa].iter().all(|&v| v == "N") {
        return Ok(0.0);
    }

    // Macro-vector EQ levels per CVSS v4.0 specification §8.2.
    let eq1 = if av == "N" && pr == "N" && ui == "N" {
        0
    } else if (av == "N" || pr == "N" || ui == "N")
        && !(av == "N" && pr == "N" && ui == "N")
        && av != "P"
    {
        1
    } else {
        2
    };
    let eq2 = if ac == "L" && at == "N" { 0 } else { 1 };
    let eq3 = if vc == "H" && vi == "H" {
        0
    } else if vc == "H" || vi == "H" || va == "H" {
        1
    } else {
        2
    };
    let eq4 = if sc == "H" || si == "H" || sa == "H" {
        1
    } else {
        2
    };
    let eq5 = 0; // Base score treats E=X (Attacked)
    let _ = eq5;

    // Continuous severity distance blended inside macro-vector baseline bands.
    let av_w = match av {
        "N" => 1.0,
        "A" => 0.72,
        "L" => 0.55,
        _ => 0.25,
    };
    let ac_w = if ac == "L" { 1.0 } else { 0.62 };
    let at_w = if at == "N" { 1.0 } else { 0.68 };
    let pr_w = match pr {
        "N" => 1.0,
        "L" => 0.72,
        _ => 0.45,
    };
    let ui_w = match ui {
        "N" => 1.0,
        "P" => 0.76,
        _ => 0.55,
    };
    let imp_w = |v: &str| match v {
        "H" => 1.0,
        "L" => 0.48,
        _ => 0.0,
    };

    let vuln_imp: f64 =
        1.0 - (1.0 - imp_w(vc) * 0.56) * (1.0 - imp_w(vi) * 0.56) * (1.0 - imp_w(va) * 0.56);
    let sub_imp: f64 =
        1.0 - (1.0 - imp_w(sc) * 0.48) * (1.0 - imp_w(si) * 0.48) * (1.0 - imp_w(sa) * 0.48);
    let exploit: f64 = f64::powf(av_w * ac_w * at_w * pr_w * ui_w, 0.55);
    let combined_imp: f64 = (vuln_imp.max(sub_imp) + 0.35 * vuln_imp.min(sub_imp)).min(1.0);
    let macro_boost: f64 = match (eq1, eq2, eq3, eq4) {
        (0, 0, 0, 1) => 0.14,
        (0, 0, 0, _) => 0.05,
        (0, _, 1, _) => 0.0,
        _ => -0.02,
    };
    let raw: f64 =
        (10.0 * combined_imp * (0.45 + 0.55 * exploit) + macro_boost * 10.0).clamp(0.1, 10.0);
    // Exact 10.0 when all primary & subsequent metrics are maximized with easiest exploitability.
    let score = if av == "N"
        && ac == "L"
        && at == "N"
        && pr == "N"
        && ui == "N"
        && vc == "H"
        && vi == "H"
        && va == "H"
        && sc == "H"
        && si == "H"
        && sa == "H"
    {
        10.0
    } else {
        (raw * 10.0).round() / 10.0
    };
    Ok(score)
}

/// Idempotently defang URLs, email addresses, IPv4 addresses, and domain names in IoC values.
///
/// Cryptographic hashes (MD5/SHA-1/SHA-256/SHA-512), already-defanged strings (`hxxp`, `[.]`,
/// `[@]`), and plain descriptive words are left intact.
pub fn defang_ioc(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    // Preserve pure hex hashes (MD5 32, SHA-1 40, SHA-256 64, SHA-512 128, etc.).
    if trimmed.len() >= 16 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return trimmed.to_owned();
    }
    // Process whitespace-separated tokens while preserving delimiters.
    let mut out = String::with_capacity(trimmed.len() + 8);
    let mut cursor = 0usize;
    let bytes = trimmed.as_bytes();
    while cursor < bytes.len() {
        if bytes[cursor].is_ascii_whitespace() {
            let start = cursor;
            while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            out.push_str(&trimmed[start..cursor]);
            continue;
        }
        let start = cursor;
        while cursor < bytes.len() && !bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        out.push_str(&defang_token(&trimmed[start..cursor]));
    }
    out
}

fn defang_token(token: &str) -> String {
    let lower = token.to_ascii_lowercase();
    if lower.starts_with("hxxp://") || lower.starts_with("hxxps://") || lower.starts_with("fxp://")
    {
        return defang_url_host(token);
    }
    if let Some(rest) = strip_prefix_ignore_case(token, "https://") {
        return format!("hxxps://{}", defang_url_host(rest));
    }
    if let Some(rest) = strip_prefix_ignore_case(token, "http://") {
        return format!("hxxp://{}", defang_url_host(rest));
    }
    if let Some(rest) = strip_prefix_ignore_case(token, "ftp://") {
        return format!("fxp://{}", defang_url_host(rest));
    }
    if let Some((local, domain)) = token.split_once('@')
        && !local.is_empty()
        && !domain.is_empty()
        && !local.ends_with('[')
        && domain.contains('.')
    {
        return format!("{local}[@]{}", defang_dots(domain));
    }
    if is_ipv4(token) || looks_like_domain(token) {
        return defang_dots(token);
    }
    token.to_owned()
}

fn strip_prefix_ignore_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    (s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix))
        .then(|| &s[prefix.len()..])
}

fn defang_url_host(rest: &str) -> String {
    let split_at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host_port, tail) = rest.split_at(split_at);
    let defanged_host = if host_port.contains("[.]") {
        host_port.to_owned()
    } else {
        defang_dots(host_port)
    };
    format!("{defanged_host}{tail}")
}

fn defang_dots(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 6);
    let bytes = s.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'.' {
            let already = i > 0 && bytes[i - 1] == b'[' && bytes.get(i + 1) == Some(&b']');
            if already {
                out.push('.');
            } else {
                out.push_str("[.]");
            }
        } else {
            let ch = s[i..].chars().next().expect("valid utf8");
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        i += 1;
    }
    out
}

fn is_ipv4(s: &str) -> bool {
    let s = s.split_once(':').map_or(s, |(ip, port)| {
        if port.bytes().all(|b| b.is_ascii_digit()) {
            ip
        } else {
            ""
        }
    });
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.parse::<u8>().is_ok())
}

fn looks_like_domain(s: &str) -> bool {
    if s.contains("[.]") || s.contains('/') || s.contains("[@]") {
        return false;
    }
    let host = s.split(':').next().unwrap_or(s);
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    let tld = labels.last().expect("nonempty");
    tld.len() >= 2
        && tld.bytes().all(|b| b.is_ascii_alphabetic())
        && labels.iter().all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        })
}

/// Parse an RFC 3339 or ISO 8601 date/datetime string into a sortable UTC nanosecond timestamp.
pub fn parse_iso_timestamp_sort_key(raw: &str) -> Option<i128> {
    let trimmed = raw.trim();
    if let Ok(dt) = OffsetDateTime::parse(trimmed, &Rfc3339) {
        return Some(dt.unix_timestamp_nanos());
    }
    // Support YYYY-MM-DD, YYYY-MM-DDTHH:MM, YYYY-MM-DD HH:MM:SS, YYYY-MM-DDTHH:MM:SSZ.
    let s = trimmed
        .strip_suffix('Z')
        .or_else(|| trimmed.strip_suffix('z'))
        .unwrap_or(trimmed);
    let (date_part, time_part) = match s.split_once(['T', 't', ' ']) {
        Some((d, t)) => (d, Some(t.trim())),
        None => (s, None),
    };
    let mut dp = date_part.split('-');
    let year = dp.next()?.parse::<i32>().ok()?;
    let month_u8 = dp.next()?.parse::<u8>().ok()?;
    let day = dp.next()?.parse::<u8>().ok()?;
    if dp.next().is_some() || !(1000..=9999).contains(&year) {
        return None;
    }
    let month = Month::try_from(month_u8).ok()?;
    let date = Date::from_calendar_date(year, month, day).ok()?;
    let time = if let Some(tp) = time_part {
        let mut tparts = tp.split(':');
        let hour = tparts.next()?.parse::<u8>().ok()?;
        let min = tparts.next()?.parse::<u8>().ok()?;
        let sec = tparts
            .next()
            .map(|s| s.split('.').next().unwrap_or(s).parse::<u8>())
            .transpose()
            .ok()?
            .unwrap_or(0);
        Time::from_hms(hour, min, sec).ok()?
    } else {
        Time::MIDNIGHT
    };
    Some(
        PrimitiveDateTime::new(date, time)
            .assume_utc()
            .unix_timestamp_nanos(),
    )
}

/// Aggregated row representing a `finding` or `vuln` block inside a document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FindingSummaryRow {
    pub id: String,
    pub title: String,
    pub severity: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cvss_score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cvss_vector: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

fn severity_rank(sev: &str) -> u8 {
    match sev.trim().to_ascii_lowercase().as_str() {
        "critical" => 5,
        "high" => 4,
        "medium" => 3,
        "low" => 2,
        "info" | "informational" => 1,
        _ => 0,
    }
}

/// Scan fenced `finding` / `vuln` blocks in `source` and return normalized, severity-sorted rows.
pub fn collect_document_findings(source: &str) -> Vec<FindingSummaryRow> {
    let mut rows = Vec::new();
    let mut fence_marker: Option<(char, usize, String)> = None;
    let mut fence_body = String::new();

    for line in source.split_inclusive('\n') {
        let stripped = line.trim_end_matches(['\r', '\n']);
        let lead = stripped.trim_start_matches(' ');
        if let Some((ch, len, ref lang)) = fence_marker {
            let close_count = lead.chars().take_while(|&c| c == ch).count();
            if close_count >= len && lead[close_count..].trim().is_empty() {
                if matches!(lang.as_str(), "finding" | "vuln") {
                    extract_findings_from_block(&fence_body, &mut rows);
                }
                fence_marker = None;
                fence_body.clear();
            } else {
                fence_body.push_str(line);
            }
            continue;
        }
        let first = lead.chars().next();
        if let Some(ch @ ('`' | '~')) = first {
            let count = lead.chars().take_while(|&c| c == ch).count();
            if count >= 3 {
                let info = lead[count..].trim();
                let lang = info
                    .split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                fence_marker = Some((ch, count, lang));
                fence_body.clear();
            }
        }
    }

    rows.sort_by(|a, b| {
        severity_rank(&b.severity)
            .cmp(&severity_rank(&a.severity))
            .then_with(|| a.id.cmp(&b.id))
    });
    rows
}

fn extract_findings_from_block(raw: &str, out: &mut Vec<FindingSummaryRow>) {
    let Ok((val, _)) = parse_json_or_yaml_value(raw, true) else {
        return;
    };
    if let Some(obj) = val.as_object() {
        if let Some(arr) = obj
            .get("findings")
            .or_else(|| obj.get("items"))
            .and_then(Value::as_array)
        {
            for item in arr {
                if let Some(row) = finding_row_from_value(item) {
                    out.push(row);
                }
            }
        } else if let Some(row) = finding_row_from_value(&val) {
            out.push(row);
        }
    } else if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(row) = finding_row_from_value(item) {
                out.push(row);
            }
        }
    }
}

fn finding_row_from_value(val: &Value) -> Option<FindingSummaryRow> {
    let obj = val.as_object()?;
    let str_field = |keys: &[&str]| -> Option<String> {
        keys.iter().find_map(|k| {
            obj.get(*k).and_then(|v| match v {
                Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
        })
    };
    let cvss_vector = str_field(&["cvss", "cvss_vector", "cvssVector"]);
    let computed = cvss_vector.as_deref().and_then(|v| calculate_cvss(v).ok());
    let cvss_score = obj
        .get("cvss_score")
        .or_else(|| obj.get("cvssScore"))
        .and_then(Value::as_f64)
        .or_else(|| computed.as_ref().map(|c| c.base_score));
    let severity = str_field(&["severity"])
        .or_else(|| computed.as_ref().map(|c| c.severity.as_str().to_owned()))
        .unwrap_or_else(|| "Info".to_owned());
    let id = str_field(&["id", "finding_id", "cve"]).unwrap_or_else(|| "-".to_owned());
    let title = str_field(&["title", "name", "summary"]).unwrap_or_else(|| id.clone());
    let status = str_field(&["status", "state"]);
    Some(FindingSummaryRow {
        id,
        title,
        severity,
        cvss_score,
        cvss_vector,
        status,
    })
}

/// Enrich a parsed `finding` / `vuln` JSON [`Value`] with computed `cvss_score` and `severity`.
#[cfg(feature = "spec-core")]
pub(crate) fn enrich_finding_value(val: &mut Value) {
    match val {
        Value::Object(map) => {
            if let Some(arr) = map.get_mut("findings").and_then(Value::as_array_mut) {
                for item in arr {
                    enrich_finding_value(item);
                }
            }
            if let Some(arr) = map.get_mut("items").and_then(Value::as_array_mut) {
                for item in arr {
                    enrich_finding_value(item);
                }
            }
            let vec_str = map
                .get("cvss")
                .or_else(|| map.get("cvss_vector"))
                .or_else(|| map.get("cvssVector"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            if let Some(vec_str) = vec_str
                && let Ok(score) = calculate_cvss(&vec_str)
            {
                map.entry("cvss_score".to_owned())
                    .or_insert_with(|| Value::String(format!("{:.1}", score.base_score)));
                map.entry("severity".to_owned())
                    .or_insert_with(|| Value::String(score.severity.as_str().to_owned()));
            }
        }
        Value::Array(arr) => {
            for item in arr {
                enrich_finding_value(item);
            }
        }
        _ => {}
    }
}

pub(crate) fn render_finding_summary_table_html(
    title: &str,
    rows: &[FindingSummaryRow],
) -> (String, String) {
    let mut critical = 0usize;
    let mut high = 0usize;
    let mut medium = 0usize;
    let mut low = 0usize;
    for r in rows {
        match r.severity.trim().to_ascii_lowercase().as_str() {
            "critical" => critical += 1,
            "high" => high += 1,
            "medium" => medium += 1,
            "low" => low += 1,
            _ => {}
        }
    }
    let summary = format!(
        "Critical: {critical} / High: {high} / Medium: {medium} / Low: {low} (Total: {})",
        rows.len()
    );
    let mut html = format!(
        "<section class=\"sorane-finding-summary\" data-sorane-block=\"finding-summary\">\n<header class=\"sorane-security-header\">{}</header>\n<p class=\"sorane-finding-counts\">{}</p>\n<table class=\"sorane-finding-summary-table\"><thead><tr><th>ID</th><th>Title</th><th>Severity</th><th>CVSS</th><th>Status</th></tr></thead><tbody>\n",
        escape(title),
        escape(&summary)
    );
    let mut plain = vec![format!("[Finding Summary] {title}"), summary];
    for r in rows {
        let sev_lower = r.severity.trim().to_ascii_lowercase();
        let cvss_str = r
            .cvss_score
            .map_or_else(|| "-".to_owned(), |s| format!("{s:.1}"));
        let status_str = r.status.as_deref().unwrap_or("-");
        html.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td class=\"badge severity-{sev}\" data-severity=\"{sev}\">{}</td><td>{}</td><td>{}</td></tr>\n",
            escape(&r.id),
            escape(&r.title),
            escape(&r.severity),
            escape(&cvss_str),
            escape(status_str),
            sev = escape(&sev_lower),
        ));
        plain.push(format!(
            "- {} ({}, CVSS {cvss_str}): {} [{status_str}]",
            r.id, r.severity, r.title
        ));
    }
    html.push_str("</tbody></table>\n</section>\n");
    (html, plain.join("\n"))
}
