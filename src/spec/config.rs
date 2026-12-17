// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::{MAX_SPEC_ROWS, Rendered, attribute, nonempty_attr, render_disclosure_view};

const SENSITIVE_KEY_TOKENS: &[&str] = &[
    "SECRET",
    "TOKEN",
    "PASSWORD",
    "PASSWD",
    "API_KEY",
    "APIKEY",
    "PRIVATE_KEY",
    "CREDENTIAL",
    "BEARER",
    "SIGNING_KEY",
    "ACCESS_KEY",
    "CLIENT_SECRET",
    "AUTH_KEY",
    "ENCRYPTION_KEY",
    "MASTER_KEY",
];

pub(super) fn parse_mask_attr(attrs: &str) -> Result<bool, String> {
    match attribute(attrs, "mask").as_deref() {
        None | Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(_) => Err("expected mask=true or false".into()),
    }
}

pub(super) fn mask_secret_if_sensitive(key: &str, value: &str, mask: bool) -> (String, bool) {
    if !mask {
        return (value.to_owned(), false);
    }
    let upper: String = key
        .chars()
        .map(|c| match c {
            '-' | '.' => '_',
            _ => c.to_ascii_uppercase(),
        })
        .collect();
    if !value.is_empty() && SENSITIVE_KEY_TOKENS.iter().any(|tok| upper.contains(tok)) {
        return ("********".into(), true);
    }
    if let Some(masked_dsn) = redact_url_password(value) {
        return (masked_dsn, true);
    }
    (value.to_owned(), false)
}

pub(super) fn redact_url_password(value: &str) -> Option<String> {
    let scheme_end = value.find("://")?;
    let after_scheme = &value[scheme_end + 3..];
    let authority_end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_end];
    let at_pos = authority.rfind('@')?;
    let userinfo = &authority[..at_pos];
    let colon_pos = userinfo.find(':')?;
    if colon_pos + 1 >= userinfo.len() {
        return None;
    }
    let user = &userinfo[..colon_pos];
    let host_and_rest = &after_scheme[at_pos..];
    Some(format!(
        "{}://{user}:********{host_and_rest}",
        &value[..scheme_end]
    ))
}

pub(super) fn render_dotenv(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let mask = parse_mask_attr(attrs)?;
    let prefix_filter = attribute(attrs, "prefix");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Environment variables".into());

    let mut entries_list = Vec::new();
    let mut seen = BTreeSet::new();
    let mut duplicates = 0usize;
    let mut masked_count = 0usize;

    for (line_idx, raw_line) in source.lines().enumerate() {
        let mut line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("export")
            && rest.chars().next().is_some_and(char::is_whitespace)
        {
            line = rest.trim_start();
        }
        let (raw_key, raw_val) = line
            .split_once('=')
            .ok_or_else(|| format!("invalid .env entry on line {}", line_idx + 1))?;
        let key = raw_key.trim().to_owned();
        if key.is_empty()
            || !key
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
        {
            return Err(format!("invalid .env key '{key}' on line {}", line_idx + 1));
        }
        let value = parse_env_value(raw_val)?;
        if entries_list.len() >= MAX_SPEC_ROWS {
            return Err(".env preview exceeds 1024 entries".into());
        }
        if !seen.insert(key.clone()) {
            duplicates += 1;
        }
        if let Some(ref prefix) = prefix_filter
            && !key.starts_with(prefix)
        {
            continue;
        }
        let (shown, masked) = mask_secret_if_sensitive(&key, &value, mask);
        if masked {
            masked_count += 1;
        }
        let state = if masked { "Masked" } else { "Plain" };
        entries_list.push(Entry {
            name: key,
            cells: vec![Cell::Text(shown), Cell::Text(state.into())],
        });
    }

    if seen.is_empty() {
        return Err("expected at least one KEY=VALUE entry in .env".into());
    }

    let sections = vec![Section {
        title: "Variables".into(),
        columns: vec!["Key".into(), "Value".into(), "Handling".into()],
        entries: entries_list,
    }];

    let total_str = seen.len().to_string();
    let masked_str = masked_count.to_string();
    let dup_str = if duplicates > 0 {
        duplicates.to_string()
    } else {
        String::new()
    };

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "dotenv",
        source_label: source_label_for_lang("dotenv"),
        include_source,
    };

    let overview = [
        ("Variables", total_str.as_str()),
        ("Masked secrets", masked_str.as_str()),
        ("Duplicate keys", dup_str.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

pub(super) fn render_ini(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let mask = parse_mask_attr(attrs)?;
    let section_filter = attribute(attrs, "section");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "INI configuration".into());

    let mut current_section = "(default)".to_owned();
    let mut section_names = BTreeSet::new();
    let mut rows = Vec::new();
    let mut masked_count = 0usize;

    for (line_idx, raw_line) in source.lines().enumerate() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if let Some(after_open) = trimmed.strip_prefix('[') {
            let end = after_open
                .find(']')
                .ok_or_else(|| format!("unclosed INI section header on line {}", line_idx + 1))?;
            let header = after_open[..end].trim();
            if header.is_empty() {
                return Err(format!("empty INI section header on line {}", line_idx + 1));
            }
            let trailing = strip_ini_comment(after_open[end + 1..].trim());
            if !trailing.is_empty() {
                return Err(format!(
                    "unexpected trailing text after INI section on line {}",
                    line_idx + 1
                ));
            }
            current_section = header.to_owned();
            section_names.insert(current_section.clone());
            continue;
        }

        let Some(eq_or_colon) = trimmed.find(['=', ':']) else {
            return Err(format!("invalid INI property on line {}", line_idx + 1));
        };
        let key = trimmed[..eq_or_colon].trim();
        if key.is_empty() {
            return Err(format!("empty INI key on line {}", line_idx + 1));
        }
        let raw_val = strip_ini_comment(trimmed[eq_or_colon + 1..].trim()).trim();
        let value = unquote_ini(raw_val);

        if rows.len() >= MAX_SPEC_ROWS {
            return Err("INI preview exceeds 1024 entries".into());
        }
        if let Some(ref want) = section_filter
            && !current_section.eq_ignore_ascii_case(want)
        {
            continue;
        }
        let (shown, masked) = mask_secret_if_sensitive(key, &value, mask);
        if masked {
            masked_count += 1;
        }
        rows.push(Entry {
            name: current_section.clone(),
            cells: vec![Cell::Text(key.to_owned()), Cell::Text(shown)],
        });
    }

    if rows.is_empty() && section_names.is_empty() {
        return Err("expected at least one section or key in INI".into());
    }

    let sections = vec![Section {
        title: "Settings".into(),
        columns: vec!["Section".into(), "Key".into(), "Value".into()],
        entries: rows,
    }];

    let sec_str = section_names.len().to_string();
    let masked_str = masked_count.to_string();

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "ini",
        source_label: source_label_for_lang("ini"),
        include_source,
    };

    let overview = [
        ("Sections", sec_str.as_str()),
        ("Masked secrets", masked_str.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

pub(super) fn render_properties(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let mask = parse_mask_attr(attrs)?;
    let prefix_filter = attribute(attrs, "prefix");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Java properties".into());

    let logical_lines = join_property_continuations(source);
    let mut rows = Vec::new();
    let mut total = 0usize;
    let mut masked_count = 0usize;

    for raw in logical_lines {
        let trimmed = raw.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            continue;
        }
        let (key, val) = parse_property_line(trimmed)?;
        total += 1;
        if total > MAX_SPEC_ROWS {
            return Err("properties preview exceeds 1024 entries".into());
        }
        if let Some(ref prefix) = prefix_filter
            && !key.starts_with(prefix)
        {
            continue;
        }
        let (shown, masked) = mask_secret_if_sensitive(&key, &val, mask);
        if masked {
            masked_count += 1;
        }
        rows.push(Entry {
            name: key,
            cells: vec![Cell::Text(shown)],
        });
    }

    if total == 0 {
        return Err("expected at least one key-value entry in properties".into());
    }

    let sections = vec![Section {
        title: "Properties".into(),
        columns: vec!["Key".into(), "Value".into()],
        entries: rows,
    }];

    let total_str = total.to_string();
    let masked_str = masked_count.to_string();

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "properties",
        source_label: source_label_for_lang("properties"),
        include_source,
    };

    let overview = [
        ("Properties", total_str.as_str()),
        ("Masked secrets", masked_str.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

fn parse_env_value(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim_start();
    if let Some(rest) = trimmed.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(ch) = chars.next() {
            match ch {
                '"' => {
                    let after = chars.as_str().trim();
                    if !after.is_empty() && !after.starts_with('#') {
                        return Err("unexpected characters after closing .env double quote".into());
                    }
                    return Ok(out);
                }
                '\\' => match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => out.push(other),
                    None => return Err("unterminated escape in .env double quote".into()),
                },
                other => out.push(other),
            }
        }
        return Err("unterminated double-quoted .env value".into());
    }
    if let Some(rest) = trimmed.strip_prefix('\'') {
        let end = rest
            .find('\'')
            .ok_or("unterminated single-quoted .env value")?;
        let after = rest[end + 1..].trim();
        if !after.is_empty() && !after.starts_with('#') {
            return Err("unexpected characters after closing .env single quote".into());
        }
        return Ok(rest[..end].to_owned());
    }

    let mut cut = trimmed.len();
    let bytes = trimmed.as_bytes();
    for (idx, b) in bytes.iter().enumerate() {
        if *b == b'#' && (idx == 0 || bytes[idx - 1].is_ascii_whitespace()) {
            cut = idx;
            break;
        }
    }
    Ok(trimmed[..cut].trim_end().to_owned())
}

fn strip_ini_comment(raw: &str) -> &str {
    let mut quote: Option<char> = None;
    for (idx, ch) in raw.char_indices() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if (ch == '#' || ch == ';')
            && (idx == 0 || raw.as_bytes()[idx - 1].is_ascii_whitespace())
        {
            return raw[..idx].trim_end();
        }
    }
    raw
}

fn unquote_ini(raw: &str) -> String {
    if raw.len() >= 2
        && ((raw.starts_with('"') && raw.ends_with('"'))
            || (raw.starts_with('\'') && raw.ends_with('\'')))
    {
        raw[1..raw.len() - 1].to_owned()
    } else {
        raw.to_owned()
    }
}

fn join_property_continuations(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut acc = String::new();
    let mut continuing = false;

    for raw in source.lines() {
        let content = if continuing { raw.trim_start() } else { raw };
        let trailing_slashes = content.bytes().rev().take_while(|&b| b == b'\\').count();
        if !continuing
            && (content.trim_start().starts_with('#') || content.trim_start().starts_with('!'))
        {
            continue;
        }
        if trailing_slashes % 2 == 1 {
            acc.push_str(&content[..content.len() - 1]);
            continuing = true;
        } else {
            acc.push_str(content);
            out.push(std::mem::take(&mut acc));
            continuing = false;
        }
    }
    if continuing {
        out.push(acc);
    }
    out
}

fn parse_property_line(line: &str) -> Result<(String, String), String> {
    let mut key = String::new();
    let mut chars = line.char_indices().peekable();
    let mut sep_idx = line.len();

    while let Some((idx, ch)) = chars.next() {
        match ch {
            '\\' => {
                if let Some((_, escaped)) = chars.next() {
                    key.push(unescape_prop_char(escaped, &mut chars));
                }
            }
            '=' | ':' => {
                sep_idx = idx + ch.len_utf8();
                break;
            }
            c if c.is_ascii_whitespace() => {
                while let Some(&(_, next_ch)) = chars.peek() {
                    if next_ch.is_ascii_whitespace() {
                        chars.next();
                    } else if next_ch == '=' || next_ch == ':' {
                        chars.next();
                        break;
                    } else {
                        break;
                    }
                }
                sep_idx = chars.peek().map_or(line.len(), |&(next_i, _)| next_i);
                break;
            }
            other => key.push(other),
        }
    }

    if key.is_empty() {
        return Err("empty key in Java properties".into());
    }

    let raw_val = line[sep_idx..].trim_start();
    let val = unescape_prop_str(raw_val);
    Ok((key, val))
}

fn unescape_prop_char<I: Iterator<Item = (usize, char)>>(ch: char, chars: &mut I) -> char {
    match ch {
        'n' => '\n',
        'r' => '\r',
        't' => '\t',
        'f' => '\u{0c}',
        'u' => {
            let mut hex = String::with_capacity(4);
            for _ in 0..4 {
                if let Some((_, digit)) = chars.next() {
                    hex.push(digit);
                }
            }
            u32::from_str_radix(&hex, 16)
                .ok()
                .and_then(char::from_u32)
                .unwrap_or('?')
        }
        other => other,
    }
}

fn unescape_prop_str(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.char_indices();
    while let Some((_, ch)) = chars.next() {
        if ch == '\\' {
            if let Some((_, next_ch)) = chars.next() {
                out.push(unescape_prop_char(next_ch, &mut chars));
            }
        } else {
            out.push(ch);
        }
    }
    out
}
