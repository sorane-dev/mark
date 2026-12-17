// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, HashSet};

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::{MAX_SPEC_ROWS, Rendered, attribute, nonempty_attr, render_disclosure_view};

#[derive(Default)]
struct FamilyMeta {
    kind: String,
    help: String,
    unit: String,
    sample_count: usize,
}

struct MetricSample {
    name: String,
    family: String,
    labels: String,
    value: String,
    timestamp: String,
    exemplar: String,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Prometheus / OpenMetrics".into());
    let filter_metric = attribute(attrs, "metric").or_else(|| attribute(attrs, "name"));
    let filter_type = attribute(attrs, "type");

    let mut families: BTreeMap<String, FamilyMeta> = BTreeMap::new();
    let mut samples = Vec::new();
    let mut labels_seen = HashSet::new();

    for (idx, raw_line) in source.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line == "# EOF" {
            continue;
        }
        if let Some(comment) = line.strip_prefix('#') {
            let body = comment.trim_start();
            if let Some(rest) = body.strip_prefix("HELP ") {
                let (name, text) = split_meta_pair(rest, idx + 1, true)?;
                families.entry(name).or_default().help = text.to_owned();
            } else if let Some(rest) = body.strip_prefix("TYPE ") {
                let (name, ty) = split_meta_pair(rest, idx + 1, false)?;
                let kind = ty.trim().to_ascii_lowercase();
                if !matches!(
                    kind.as_str(),
                    "counter"
                        | "gauge"
                        | "histogram"
                        | "summary"
                        | "info"
                        | "stateset"
                        | "gaugehistogram"
                        | "unknown"
                        | "untyped"
                ) {
                    return Err(format!(
                        "unsupported metric TYPE '{ty}' on line {}",
                        idx + 1
                    ));
                }
                families.entry(name).or_default().kind = kind;
            } else if let Some(rest) = body.strip_prefix("UNIT ") {
                let (name, unit) = split_meta_pair(rest, idx + 1, true)?;
                families.entry(name).or_default().unit = unit.trim().to_owned();
            }
            continue;
        }

        let sample = parse_sample_line(line, idx + 1, &mut labels_seen)?;
        if samples.len() >= MAX_SPEC_ROWS {
            return Err("metrics preview exceeds 1024 samples".into());
        }
        samples.push(sample);
    }

    let declared_families: HashSet<String> = families.keys().cloned().collect();
    for sample in &mut samples {
        sample.family = resolve_sample_family(&sample.name, &declared_families);
        families
            .entry(sample.family.clone())
            .or_default()
            .sample_count += 1;
    }

    if samples.is_empty() && families.is_empty() {
        return Err("expected at least one metric family or sample".into());
    }
    if families.len() > MAX_SPEC_ROWS {
        return Err("metrics preview exceeds 1024 metric families".into());
    }

    fn family_kind(meta: &FamilyMeta) -> &str {
        if meta.kind.is_empty() {
            "untyped"
        } else {
            meta.kind.as_str()
        }
    }

    let matching_sample_families: Option<HashSet<&str>> = filter_metric.as_deref().map(|m| {
        samples
            .iter()
            .filter(|s| s.name == m)
            .map(|s| s.family.as_str())
            .collect()
    });
    let family_entries: Vec<Entry> = families
        .iter()
        .filter(|(name, meta)| {
            filter_metric.as_deref().is_none_or(|m| {
                m == name.as_str()
                    || matching_sample_families
                        .as_ref()
                        .is_some_and(|set| set.contains(name.as_str()))
            }) && filter_type
                .as_deref()
                .is_none_or(|t| family_kind(meta).eq_ignore_ascii_case(t))
        })
        .map(|(name, meta)| Entry {
            name: name.clone(),
            cells: vec![
                Cell::Text(family_kind(meta).to_owned()),
                Cell::Text(meta.unit.clone()),
                Cell::Text(meta.sample_count.to_string()),
                Cell::Text(meta.help.clone()),
            ],
        })
        .collect();
    drop(matching_sample_families);

    let sample_count = samples.len().to_string();
    let sample_entries: Vec<Entry> = samples
        .into_iter()
        .filter(|s| {
            let kind = families.get(&s.family).map_or("untyped", family_kind);
            filter_metric
                .as_deref()
                .is_none_or(|m| m == s.name || m == s.family)
                && filter_type
                    .as_deref()
                    .is_none_or(|t| kind.eq_ignore_ascii_case(t))
        })
        .map(|s| Entry {
            name: s.name,
            cells: vec![
                Cell::Text(s.labels),
                Cell::Text(s.value),
                Cell::Text(s.timestamp),
                Cell::Text(s.exemplar),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    if !family_entries.is_empty() {
        sections.push(Section {
            title: "Metric families".into(),
            columns: vec![
                "Metric".into(),
                "Type".into(),
                "Unit".into(),
                "Samples".into(),
                "Help".into(),
            ],
            entries: family_entries,
        });
    }
    if !sample_entries.is_empty() {
        sections.push(Section {
            title: "Samples".into(),
            columns: vec![
                "Metric".into(),
                "Labels".into(),
                "Value".into(),
                "Timestamp".into(),
                "Exemplar".into(),
            ],
            entries: sample_entries,
        });
    }

    let family_count = families.len().to_string();
    let label_count = labels_seen.len().to_string();

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "prometheus",
        source_label: source_label_for_lang("prometheus"),
        include_source,
    };

    let overview = [
        ("Families", family_count.as_str()),
        ("Samples", sample_count.as_str()),
        ("Label keys", label_count.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

fn split_meta_pair(
    rest: &str,
    line_no: usize,
    allow_empty_value: bool,
) -> Result<(String, &str), String> {
    let trimmed = rest.trim_start();
    let Some(split) = trimmed.find(char::is_whitespace) else {
        if allow_empty_value {
            if !is_metric_name(trimmed) {
                return Err(format!("invalid metric name '{trimmed}' on line {line_no}"));
            }
            return Ok((trimmed.to_owned(), ""));
        }
        return Err(format!("expected metric name and value on line {line_no}"));
    };
    let name = &trimmed[..split];
    if !is_metric_name(name) {
        return Err(format!("invalid metric name '{name}' on line {line_no}"));
    }
    Ok((name.to_owned(), trimmed[split..].trim_start()))
}

fn parse_sample_line<'a>(
    line: &'a str,
    line_no: usize,
    labels_seen: &mut HashSet<&'a str>,
) -> Result<MetricSample, String> {
    let (sample_part, exemplar) = split_exemplar(line);
    let trimmed = sample_part.trim();
    let name_end = trimmed
        .find(['{', ' ', '\t'])
        .ok_or_else(|| format!("expected sample value on line {line_no}"))?;
    let name = &trimmed[..name_end];
    if !is_metric_name(name) {
        return Err(format!("invalid metric name '{name}' on line {line_no}"));
    }
    let mut rest = trimmed[name_end..].trim_start();
    let mut labels = String::new();
    if let Some(after_brace) = rest.strip_prefix('{') {
        let (parsed_labels, remainder) = parse_label_block(after_brace, line_no, labels_seen)?;
        labels = parsed_labels;
        rest = remainder.trim_start();
    }

    let mut value_tokens = rest.split_whitespace();
    let val_tok = value_tokens
        .next()
        .ok_or_else(|| format!("missing metric value on line {line_no}"))?;
    if !val_tok.eq_ignore_ascii_case("+inf")
        && !val_tok.eq_ignore_ascii_case("-inf")
        && !val_tok.eq_ignore_ascii_case("inf")
        && !val_tok.eq_ignore_ascii_case("nan")
        && !val_tok.parse::<f64>().is_ok_and(f64::is_finite)
    {
        return Err(format!(
            "invalid metric value '{val_tok}' on line {line_no}"
        ));
    }
    let timestamp = match value_tokens.next() {
        Some(ts) => {
            if !ts.parse::<f64>().is_ok_and(f64::is_finite) {
                return Err(format!("invalid metric timestamp '{ts}' on line {line_no}"));
            }
            ts.to_owned()
        }
        None => String::new(),
    };
    if value_tokens.next().is_some() {
        return Err(format!("unexpected trailing tokens on line {line_no}"));
    }

    Ok(MetricSample {
        name: name.to_owned(),
        family: String::new(),
        labels,
        value: val_tok.to_owned(),
        timestamp,
        exemplar,
    })
}

fn split_exemplar(line: &str) -> (&str, String) {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch == '#' && !in_quotes {
            return (&line[..idx], line[idx + 1..].trim().to_owned());
        }
    }
    (line, String::new())
}

fn parse_label_block<'a>(
    mut rest: &'a str,
    line_no: usize,
    labels_seen: &mut HashSet<&'a str>,
) -> Result<(String, &'a str), String> {
    let mut labels = String::new();
    loop {
        rest = rest.trim_start();
        if let Some(after) = rest.strip_prefix('}') {
            return Ok((labels, after));
        }
        let eq = rest
            .find('=')
            .ok_or_else(|| format!("expected label=value on line {line_no}"))?;
        let key = rest[..eq].trim();
        if key.is_empty()
            || !key
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            || key.chars().next().is_some_and(|ch| ch.is_ascii_digit())
        {
            return Err(format!("invalid label name '{key}' on line {line_no}"));
        }
        rest = rest[eq + 1..].trim_start();
        let after_quote = rest
            .strip_prefix('"')
            .ok_or_else(|| format!("label value must be quoted on line {line_no}"))?;
        if !labels.is_empty() {
            labels.push_str(", ");
        }
        labels.push_str(key);
        labels.push('=');
        let mut end_idx = None;
        let mut chars = after_quote.char_indices();
        while let Some((idx, ch)) = chars.next() {
            match ch {
                '\\' => match chars.next() {
                    Some((_, 'n')) => labels.push('\n'),
                    Some((_, '\\')) => labels.push('\\'),
                    Some((_, '"')) => labels.push('"'),
                    Some((_, other)) => labels.push(other),
                    None => return Err(format!("unterminated escape on line {line_no}")),
                },
                '"' => {
                    end_idx = Some(idx + 1);
                    break;
                }
                other => labels.push(other),
            }
        }
        let consumed = end_idx.ok_or_else(|| format!("unclosed label quote on line {line_no}"))?;
        labels_seen.insert(key);
        rest = after_quote[consumed..].trim_start();
        if let Some(after_comma) = rest.strip_prefix(',') {
            rest = after_comma;
        } else if !rest.starts_with('}') {
            return Err(format!(
                "expected ',' or '}}' in label block on line {line_no}"
            ));
        }
    }
}

fn is_metric_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_' || first == ':')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == ':')
}

fn resolve_sample_family(sample_name: &str, declared: &HashSet<String>) -> String {
    if declared.contains(sample_name) {
        return sample_name.to_owned();
    }
    for suffix in [
        "_bucket", "_sum", "_count", "_total", "_created", "_info", "_gcount", "_gsum",
    ] {
        if let Some(stem) = sample_name.strip_suffix(suffix)
            && declared.contains(stem)
        {
            return stem.to_owned();
        }
    }
    sample_name.to_owned()
}
