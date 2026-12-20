// SPDX-License-Identifier: MIT OR Apache-2.0
//! Pure-Rust PlantUML converters for ER, Chronology, and Nwdiag diagrams
//! lowering into Mermaid syntax rendered by `oxmaid`.
//!
//! Ported from the author's original implementation in `sorane-dev/docs`
//! (`plantuml_uml.rs` and `plantuml_non_uml.rs` at `c10a7d67`).

use std::collections::HashMap;
use std::fmt::Write as _;

use super::{
    UmlSkip, advance_skip, contains_crows_foot, safe_id, sanitize_label,
    should_skip_common_directive, split_as_outside_quotes, split_colon_outside_quotes,
    split_trailing_color, strip_block_comments, strip_prefix_ci, strip_quotes, strip_stereotype,
};

fn normalize_directional_arrows(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_quotes = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    const DIRS: &[&str] = &["up", "down", "left", "right", "u", "d", "l", "r"];
    while i < bytes.len() {
        if bytes[i] == b'"' {
            in_quotes = !in_quotes;
            out.push('"');
            i += 1;
            continue;
        }
        if !in_quotes && matches!(bytes[i], b'-' | b'.') {
            let sep = bytes[i] as char;
            let rest = &line[i + 1..];
            let mut matched = None;
            for &dir in DIRS {
                if rest
                    .get(..dir.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(dir))
                    && rest.as_bytes().get(dir.len()) == Some(&(sep as u8))
                {
                    matched = Some(dir.len());
                    break;
                }
            }
            if let Some(dlen) = matched {
                out.push(sep);
                out.push(sep);
                i += 1 + dlen + 1;
                continue;
            }
        }
        let ch = line[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn prepend_frontmatter_title(header: &str, title: Option<&str>, body_lines: &[String]) -> String {
    let mut out = String::new();
    if let Some(t) = title {
        let escaped = t.replace('"', "\\\"");
        let _ = writeln!(out, "---\ntitle: \"{escaped}\"\n---");
    }
    out.push_str(header);
    out.push('\n');
    for line in body_lines {
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn parse_uml_entity_head(raw: &str) -> (String, Option<String>) {
    let (clean, _) = split_trailing_color(raw.trim());
    if let Some((lhs, rhs)) = split_as_outside_quotes(clean) {
        let lhs = lhs.trim();
        let rhs = rhs.trim();
        if lhs.starts_with('"') && lhs.ends_with('"') {
            (safe_id(rhs), Some(sanitize_label(strip_quotes(lhs))))
        } else if rhs.starts_with('"') && rhs.ends_with('"') {
            (safe_id(lhs), Some(sanitize_label(strip_quotes(rhs))))
        } else {
            (safe_id(rhs), Some(sanitize_label(lhs)))
        }
    } else if clean.starts_with('"') && clean.ends_with('"') {
        let lbl = sanitize_label(strip_quotes(clean));
        (safe_id(&lbl), Some(lbl))
    } else {
        let raw_clean = clean.trim();
        let id = safe_id(raw_clean);
        if id != raw_clean {
            (id, Some(sanitize_label(raw_clean)))
        } else {
            (id, None)
        }
    }
}

// ============================================================================
// ER diagram -> Mermaid `erDiagram`
// ============================================================================

pub(super) fn convert_er(source: &str) -> Option<String> {
    let mut lines_out: Vec<String> = Vec::new();
    let mut title: Option<String> = None;
    let mut in_comment = false;
    let mut skip_until: Option<UmlSkip> = None;
    let mut saw_enduml = false;
    let mut in_entity = false;
    let mut has_content = false;

    for raw in source.lines() {
        if saw_enduml {
            continue;
        }
        let cleaned = strip_block_comments(raw, &mut in_comment);
        let trimmed = cleaned.trim();
        if advance_skip(trimmed, &mut skip_until) {
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('\'') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("@start") {
            continue;
        }
        if lower.starts_with("@end") {
            saw_enduml = true;
            continue;
        }
        if should_skip_common_directive(trimmed, &lower, &mut skip_until) {
            continue;
        }
        if in_entity {
            if trimmed == "}" {
                lines_out.push("  }".to_string());
                in_entity = false;
                continue;
            }
            if trimmed.chars().all(|c| matches!(c, '-' | '=' | '.')) {
                continue;
            }
            if let Some(attr) = convert_er_attribute(trimmed) {
                lines_out.push(format!("    {attr}"));
            }
            continue;
        }
        if let Some(rest) = strip_prefix_ci(trimmed, "title ") {
            let t = sanitize_label(rest);
            if !t.is_empty() {
                title = Some(t);
            }
            continue;
        }
        if let Some(rest) = strip_prefix_ci(trimmed, "entity ") {
            let opens = rest.trim_end().ends_with('{');
            let head = rest.trim_end().trim_end_matches('{').trim();
            let (head_clean, _) = split_trailing_color(head);
            let (head_no_st, _) = strip_stereotype(head_clean);
            let (id, label) = parse_uml_entity_head(head_no_st);
            let header = match label {
                Some(lbl) => format!("{id}[\"{lbl}\"]"),
                None => id,
            };
            if opens {
                lines_out.push(format!("  {header} {{"));
                in_entity = true;
            } else {
                lines_out.push(format!("  {header} {{}}"));
            }
            has_content = true;
            continue;
        }
        let norm = normalize_directional_arrows(trimmed);
        if contains_crows_foot(&norm) {
            let (expr, label) = match split_colon_outside_quotes(&norm) {
                Some((e, l)) => (e.trim(), sanitize_label(l)),
                None => (norm.trim(), String::new()),
            };
            let lbl = if label.is_empty() {
                "\"\"".to_string()
            } else {
                format!("\"{}\"", label.replace('"', "'"))
            };
            lines_out.push(format!("  {expr} : {lbl}"));
            has_content = true;
        }
    }

    if in_entity {
        lines_out.push("  }".to_string());
    }
    if !has_content {
        return None;
    }
    Some(prepend_frontmatter_title(
        "erDiagram",
        title.as_deref(),
        &lines_out,
    ))
}

fn convert_er_attribute(line: &str) -> Option<String> {
    let s = line.trim_start_matches(['*', '+', '-', '#', '~']).trim();
    if s.is_empty() {
        return None;
    }
    let (clean, stereo) = strip_stereotype(s);
    let key = stereo
        .map(|st| {
            st.split(',')
                .map(str::trim)
                .filter(|k| matches!(k.to_ascii_uppercase().as_str(), "PK" | "FK" | "UK"))
                .map(str::to_ascii_uppercase)
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();
    let (name, ty) = if let Some((lhs, rhs)) = split_colon_outside_quotes(clean) {
        let n = safe_id(lhs.trim());
        let t = rhs
            .split_whitespace()
            .next()
            .unwrap_or("string")
            .to_string();
        (n, t)
    } else {
        let parts: Vec<&str> = clean.split_whitespace().collect();
        match parts.as_slice() {
            [ty, name, ..] => (safe_id(name), (*ty).to_string()),
            [name] => (safe_id(name), "string".to_string()),
            [] => return None,
        }
    };
    if key.is_empty() {
        Some(format!("{ty} {name}"))
    } else {
        Some(format!("{ty} {name} {key}"))
    }
}

// ============================================================================
// Nwdiag (`@startnwdiag`) -> Mermaid `flowchart TB`
// ============================================================================

struct NwNetwork {
    id: String,
    name: String,
    address: Option<String>,
    members: Vec<(String, Option<String>)>,
}

pub(super) fn convert_nwdiag(source: &str) -> Option<String> {
    let mut title: Option<String> = None;
    let mut networks: Vec<NwNetwork> = Vec::new();
    let mut node_labels: HashMap<String, String> = HashMap::new();
    let mut peer_links: Vec<(String, String)> = Vec::new();
    let mut in_comment = false;
    let mut skip_until: Option<UmlSkip> = None;
    let mut saw_end = false;
    let mut cur_net: Option<usize> = None;
    let mut in_nwdiag = false;
    let mut in_group = false;

    for raw in source.lines() {
        if saw_end {
            continue;
        }
        let cleaned = strip_block_comments(raw, &mut in_comment);
        let trimmed = cleaned.trim();
        if advance_skip(trimmed, &mut skip_until) {
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('\'') || trimmed.starts_with("//") {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("@start") {
            continue;
        }
        if lower.starts_with("@end") {
            saw_end = true;
            continue;
        }
        if should_skip_common_directive(trimmed, &lower, &mut skip_until) {
            continue;
        }
        if let Some(rest) = strip_prefix_ci(trimmed, "title ") {
            let t = sanitize_label(rest);
            if !t.is_empty() {
                title = Some(t);
            }
            continue;
        }
        if lower == "nwdiag {" || lower == "nwdiag{" {
            in_nwdiag = true;
            continue;
        }
        if trimmed == "}" {
            if cur_net.is_some() {
                cur_net = None;
            } else if in_group {
                in_group = false;
            } else if in_nwdiag {
                in_nwdiag = false;
            }
            continue;
        }
        if lower.starts_with("group") && trimmed.ends_with('{') {
            in_group = true;
            continue;
        }
        if let Some(rest) = strip_prefix_ci(trimmed, "network ")
            && trimmed.ends_with('{')
        {
            let name = sanitize_label(strip_quotes(rest.trim_end_matches('{').trim()));
            let id = format!("net_{}_{}", networks.len() + 1, safe_id(&name));
            networks.push(NwNetwork {
                id,
                name,
                address: None,
                members: Vec::new(),
            });
            cur_net = Some(networks.len() - 1);
            continue;
        }
        if let Some(ni) = cur_net {
            let stmt = trimmed.trim_end_matches(';').trim();
            if let Some(rest) = strip_prefix_ci(stmt, "address")
                && let Some((_, val)) = rest.split_once('=')
            {
                networks[ni].address = Some(sanitize_label(strip_quotes(val.trim())));
                continue;
            }
            if lower.starts_with("color") || lower.starts_with("width") {
                continue;
            }
            let (raw_name, attrs) = match stmt.find('[') {
                Some(open) => (
                    stmt[..open].trim(),
                    stmt[open + 1..].trim_end_matches(']').trim(),
                ),
                None => (stmt, ""),
            };
            let node_name = sanitize_label(strip_quotes(raw_name));
            if !node_name.is_empty() {
                let nid = safe_id(&node_name);
                let addr = extract_nw_attr(attrs, "address");
                let desc = extract_nw_attr(attrs, "description");
                node_labels
                    .entry(nid.clone())
                    .or_insert_with(|| desc.unwrap_or(node_name));
                networks[ni].members.push((nid, addr));
            }
            continue;
        }
        let stmt = trimmed.trim_end_matches(';').trim();
        if let Some((a, b)) = stmt.split_once("--") {
            let a_name = sanitize_label(strip_quotes(a.trim()));
            let b_name = sanitize_label(strip_quotes(b.trim()));
            if !a_name.is_empty() && !b_name.is_empty() {
                let aid = safe_id(&a_name);
                let bid = safe_id(&b_name);
                node_labels.entry(aid.clone()).or_insert(a_name);
                node_labels.entry(bid.clone()).or_insert(b_name);
                peer_links.push((aid, bid));
                continue;
            }
        }
        if in_group {
            let name = sanitize_label(strip_quotes(stmt));
            if !name.is_empty() {
                let nid = safe_id(&name);
                node_labels.entry(nid).or_insert(name);
            }
        }
    }

    if networks.is_empty() && peer_links.is_empty() {
        return None;
    }

    let mut lines_out = Vec::new();
    let mut member_counts: HashMap<String, usize> = HashMap::new();
    for net in &networks {
        for (nid, _) in &net.members {
            *member_counts.entry(nid.clone()).or_insert(0) += 1;
        }
    }
    let mut declared: HashMap<String, bool> = HashMap::new();

    for net in &networks {
        let net_title = match &net.address {
            Some(addr) => format!("{} ({addr})", net.name).replace('"', "'"),
            None => net.name.replace('"', "'"),
        };
        lines_out.push(format!("  subgraph {}[\"{net_title}\"]", net.id));
        let bus_id = format!("{}_bus", net.id);
        lines_out.push(format!("    {bus_id}([\"{net_title}\"])"));
        for (nid, _) in &net.members {
            if member_counts.get(nid).copied().unwrap_or(0) == 1 && !declared.contains_key(nid) {
                let lbl = node_labels
                    .get(nid)
                    .map(|s| s.replace('"', "'"))
                    .unwrap_or_else(|| nid.clone());
                lines_out.push(format!("    {nid}[\"{lbl}\"]"));
                declared.insert(nid.clone(), true);
            }
        }
        lines_out.push("  end".to_string());
    }
    for (nid, lbl) in &node_labels {
        if !declared.contains_key(nid) {
            lines_out.push(format!("  {nid}[\"{}\"]", lbl.replace('"', "'")));
            declared.insert(nid.clone(), true);
        }
    }
    for net in &networks {
        let bus_id = format!("{}_bus", net.id);
        for (nid, addr) in &net.members {
            match addr {
                Some(ip) => lines_out.push(format!(
                    "  {bus_id} ---|\"{}\"| {nid}",
                    ip.replace('"', "'").replace('|', "/")
                )),
                None => lines_out.push(format!("  {bus_id} --- {nid}")),
            }
        }
    }
    for (a, b) in peer_links {
        lines_out.push(format!("  {a} --- {b}"));
    }

    Some(prepend_frontmatter_title(
        "flowchart TB",
        title.as_deref(),
        &lines_out,
    ))
}

fn extract_nw_attr(attrs: &str, key: &str) -> Option<String> {
    for part in attrs.split(',') {
        if let Some((k, v)) = part.split_once('=')
            && k.trim().eq_ignore_ascii_case(key)
        {
            let val = sanitize_label(strip_quotes(v.trim()));
            if !val.is_empty() {
                return Some(val);
            }
        }
    }
    None
}

// ============================================================================
// Chronology (`@startchronology`) -> Mermaid `timeline`
// ============================================================================

pub(super) fn convert_chronology(source: &str) -> Option<String> {
    let mut title: Option<String> = None;
    let mut lines_out: Vec<String> = Vec::new();
    let mut current_period: Option<String> = None;
    let mut in_comment = false;
    let mut skip_until: Option<UmlSkip> = None;
    let mut saw_end = false;

    for raw in source.lines() {
        if saw_end {
            continue;
        }
        let cleaned = strip_block_comments(raw, &mut in_comment);
        let trimmed = cleaned.trim();
        if advance_skip(trimmed, &mut skip_until) {
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('\'') {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("@start") {
            continue;
        }
        if lower.starts_with("@end") {
            saw_end = true;
            continue;
        }
        if should_skip_common_directive(trimmed, &lower, &mut skip_until) {
            continue;
        }
        if let Some(rest) = strip_prefix_ci(trimmed, "title ") {
            let t = sanitize_label(rest);
            if !t.is_empty() {
                title = Some(t);
            }
            continue;
        }
        if trimmed.starts_with("--") && trimmed.ends_with("--") && trimmed.len() >= 4 {
            let sec = sanitize_label(trimmed.trim_matches('-').trim());
            if !sec.is_empty() {
                lines_out.push(format!("  section {sec}"));
            }
            continue;
        }
        if let Some(period) = trimmed.strip_prefix('@') {
            let p = sanitize_label(period);
            if !p.is_empty() {
                current_period = Some(p);
            }
            continue;
        }
        if let Some(after_b) = trimmed.strip_prefix('[')
            && let Some(close) = after_b.find(']')
        {
            let head = sanitize_label(&after_b[..close]);
            let rest = after_b[close + 1..].trim();
            if let Some((_, ev)) = split_colon_outside_quotes(rest) {
                lines_out.push(format!("  {head} : {}", sanitize_label(ev)));
                current_period = None;
                continue;
            }
            if let Some(after_h) = strip_prefix_ci(rest, "happens ")
                .or_else(|| strip_prefix_ci(rest, "starts "))
                .or_else(|| strip_prefix_ci(rest, "at "))
            {
                let period = sanitize_label(after_h);
                if !period.is_empty() && !head.is_empty() {
                    lines_out.push(format!("  {period} : {head}"));
                    current_period = None;
                    continue;
                }
            }
        }
        if let Some((lhs, rhs)) = split_colon_outside_quotes(trimmed)
            && !lhs.trim().is_empty()
            && !rhs.trim().is_empty()
        {
            lines_out.push(format!(
                "  {} : {}",
                sanitize_label(lhs),
                sanitize_label(rhs)
            ));
            current_period = None;
            continue;
        }
        if let Some(p) = current_period.take() {
            lines_out.push(format!("  {p} : {}", sanitize_label(trimmed)));
            continue;
        }
        if !lines_out.is_empty() {
            lines_out.push(format!("    : {}", sanitize_label(trimmed)));
        }
    }

    if lines_out.is_empty() {
        return None;
    }
    let mut out = String::from("timeline\n");
    if let Some(t) = title {
        let _ = writeln!(out, "  title {t}");
    }
    for line in lines_out {
        out.push_str(&line);
        out.push('\n');
    }
    Some(out)
}
