// SPDX-License-Identifier: MIT OR Apache-2.0

use super::ENTITY_REF_PREFIXES;

const MAX_POLICY_STATEMENTS: usize = 1024;

#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "specifications"), allow(dead_code))]
pub(crate) struct ParsedRegoRule {
    pub(crate) name: String,
    pub(crate) entity_id: String,
    pub(crate) kind: &'static str,
    pub(crate) head: String,
    pub(crate) condition_summary: String,
    pub(crate) unconditional_true: bool,
    pub(crate) references: Vec<String>,
}

#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "specifications"), allow(dead_code))]
pub(crate) struct ParsedRegoDoc {
    pub(crate) package: Option<String>,
    pub(crate) imports: Vec<String>,
    pub(crate) defaults: Vec<(String, String)>,
    pub(crate) rules: Vec<ParsedRegoRule>,
}

#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "specifications"), allow(dead_code))]
pub(crate) struct ParsedCedarPolicy {
    pub(crate) id: String,
    pub(crate) explicit_id: Option<String>,
    pub(crate) effect: &'static str,
    pub(crate) principal: String,
    pub(crate) action: String,
    pub(crate) resource: String,
    pub(crate) principal_unbounded: bool,
    pub(crate) resource_unbounded: bool,
    pub(crate) when_clause: Option<String>,
    pub(crate) unless_clause: Option<String>,
    pub(crate) annotations: Vec<(String, Option<String>)>,
    pub(crate) references: Vec<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct ParsedCedarDoc {
    pub(crate) policies: Vec<ParsedCedarPolicy>,
}

fn push_unique(out: &mut Vec<String>, token: String) {
    if !token.is_empty() && !out.contains(&token) {
        out.push(token);
    }
}

pub(crate) fn extract_typed_refs(text: &str) -> Vec<String> {
    let mut refs = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'['
            && bytes.get(i + 1) == Some(&b'[')
            && let Some(end_rel) = text[i + 2..].find("]]")
        {
            let inner = text[i + 2..i + 2 + end_rel].trim();
            if let Some((prefix, id)) = inner.split_once(':')
                && ENTITY_REF_PREFIXES.contains(&prefix.trim())
                && !id.trim().is_empty()
            {
                push_unique(&mut refs, format!("{}:{}", prefix.trim(), id.trim()));
            }
            i += 2 + end_rel + 2;
            continue;
        }
        let ch_start = text[i..]
            .chars()
            .next()
            .map(char::len_utf8)
            .unwrap_or(1);
        if bytes[i].is_ascii_lowercase() {
            let left_ok = i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'_'
                    || bytes[i - 1] == b'-');
            if left_ok
                && let Some(prefix) = ENTITY_REF_PREFIXES.iter().copied().find(|p| {
                    text[i..].starts_with(p) && text.as_bytes().get(i + p.len()) == Some(&b':')
                })
            {
                let id_start = i + prefix.len() + 1;
                if bytes.get(id_start) != Some(&b'/') {
                    let mut id_end = id_start;
                    while id_end < bytes.len() {
                        let b = bytes[id_end];
                        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
                            id_end += 1;
                        } else {
                            break;
                        }
                    }
                    while id_end > id_start && bytes[id_end - 1] == b'.' {
                        id_end -= 1;
                    }
                    if id_end > id_start {
                        push_unique(
                            &mut refs,
                            format!("{prefix}:{}", &text[id_start..id_end]),
                        );
                        i = id_end;
                        continue;
                    }
                }
            }
        }
        i += ch_start;
    }
    refs
}

fn strip_rego_comment(line: &str) -> (&str, Option<&str>) {
    let bytes = line.as_bytes();
    let mut in_double = false;
    let mut in_raw = false;
    let mut escaped = false;
    for (idx, &b) in bytes.iter().enumerate() {
        if in_double {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            continue;
        }
        if in_raw {
            if b == b'`' {
                in_raw = false;
            }
            continue;
        }
        match b {
            b'"' => in_double = true,
            b'`' => in_raw = true,
            b'#' => return (&line[..idx], Some(&line[idx + 1..])),
            _ => {}
        }
    }
    (line, None)
}

fn scan_rego_delimiters(code: &str, brace_depth: &mut usize, paren_depth: &mut usize) -> bool {
    let bytes = code.as_bytes();
    let mut in_double = false;
    let mut in_raw = false;
    let mut escaped = false;
    for &b in bytes {
        if in_double {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            continue;
        }
        if in_raw {
            if b == b'`' {
                in_raw = false;
            }
            continue;
        }
        match b {
            b'"' => in_double = true,
            b'`' => in_raw = true,
            b'{' => *brace_depth += 1,
            b'}' => {
                let Some(next) = brace_depth.checked_sub(1) else {
                    return false;
                };
                *brace_depth = next;
            }
            b'(' | b'[' => *paren_depth += 1,
            b')' | b']' => {
                let Some(next) = paren_depth.checked_sub(1) else {
                    return false;
                };
                *paren_depth = next;
            }
            _ => {}
        }
    }
    !in_double && !in_raw
}

fn first_rego_ident(s: &str) -> Option<&str> {
    let trimmed = s.trim_start();
    let mut end = 0usize;
    for (idx, ch) in trimmed.char_indices() {
        let valid = if idx == 0 {
            ch.is_ascii_alphabetic() || ch == '_'
        } else {
            ch.is_ascii_alphanumeric() || ch == '_'
        };
        if valid {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    (end > 0).then(|| &trimmed[..end])
}

fn extract_rego_body_summary(stmt: &str) -> (String, Option<String>) {
    let bytes = stmt.as_bytes();
    let mut in_double = false;
    let mut in_raw = false;
    let mut escaped = false;
    let mut brace_start = None;
    for (idx, &b) in bytes.iter().enumerate() {
        if in_double {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_double = false;
            }
            continue;
        }
        if in_raw {
            if b == b'`' {
                in_raw = false;
            }
            continue;
        }
        match b {
            b'"' => in_double = true,
            b'`' => in_raw = true,
            b'{' => {
                brace_start = Some(idx);
                break;
            }
            _ => {}
        }
    }
    match brace_start {
        Some(open) => {
            let head = stmt[..open]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let tail = stmt[open + 1..].trim();
            let inner = tail.strip_suffix('}').unwrap_or(tail).trim();
            let condensed = inner
                .lines()
                .map(|l| strip_rego_comment(l).0.trim())
                .filter(|l| !l.is_empty())
                .collect::<Vec<_>>()
                .join("; ");
            (head, Some(condensed))
        }
        None => (
            stmt.split_whitespace().collect::<Vec<_>>().join(" "),
            None,
        ),
    }
}

pub(crate) fn parse_rego_core(source: &str) -> Result<ParsedRegoDoc, String> {
    if source.trim().is_empty() {
        return Err("expected non-empty Rego policy".into());
    }

    let mut package: Option<String> = None;
    let mut imports = Vec::new();
    let mut defaults = Vec::new();
    let mut rules: Vec<ParsedRegoRule> = Vec::new();

    let mut current_stmt = String::new();
    let mut pending_comments = String::new();
    let mut brace_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut stmts_seen = 0usize;

    let mut finalize_stmt = |stmt: String, comments: &mut String| -> Result<(), String> {
        let trimmed = stmt.trim();
        if trimmed.is_empty() {
            comments.clear();
            return Ok(());
        }
        stmts_seen += 1;
        if stmts_seen > MAX_POLICY_STATEMENTS {
            return Err("Rego policy exceeds statement limit".into());
        }

        let (head, body_opt) = extract_rego_body_summary(trimmed);
        let refs = extract_typed_refs(comments);
        comments.clear();

        if let Some(rest) = head.strip_prefix("package ")
            && body_opt.is_none()
        {
            let pkg = rest.trim().trim_end_matches(';').trim();
            if pkg.is_empty() {
                return Err("empty Rego package name".into());
            }
            if package.is_none() {
                package = Some(pkg.to_owned());
            }
            return Ok(());
        }
        if let Some(rest) = head.strip_prefix("import ")
            && body_opt.is_none()
        {
            let imp = rest.trim().trim_end_matches(';').trim();
            if !imp.is_empty() {
                imports.push(imp.to_owned());
            }
            return Ok(());
        }
        if let Some(rest) = head.strip_prefix("default ")
            && body_opt.is_none()
        {
            if let Some((name, val)) = rest
                .split_once(":=")
                .or_else(|| rest.split_once('='))
            {
                let name = name.trim();
                let val = val.trim();
                if !name.is_empty() {
                    defaults.push((name.to_owned(), val.to_owned()));
                    return Ok(());
                }
            }
            return Err(format!("invalid Rego default declaration: {head}"));
        }

        let Some(ident) = first_rego_ident(&head) else {
            return Err(format!("unrecognized top-level Rego construct: {head}"));
        };
        if ident == "else" {
            if let Some(prev) = rules.last_mut() {
                for r in refs {
                    push_unique(&mut prev.references, r);
                }
            }
            return Ok(());
        }

        let after_ident = head[ident.len()..].trim_start();
        let kind = if after_ident.starts_with('(') {
            "function"
        } else if after_ident.starts_with('[') {
            if after_ident.contains(":=") || after_ident.contains('=') {
                "partial-object"
            } else {
                "partial-set"
            }
        } else if head.split_whitespace().any(|tok| tok == "contains") {
            "partial-set"
        } else {
            "rule"
        };

        let unconditional_true = if let Some(ref body) = body_opt {
            let b = body.trim();
            ident == "allow" && (b.is_empty() || b == "true")
        } else {
            ident == "allow"
                && head
                    .split_once(":=")
                    .or_else(|| head.split_once('='))
                    .is_some_and(|(_, rhs)| rhs.trim() == "true")
        };

        let condition_summary = match body_opt {
            Some(ref body) if !body.is_empty() => body.clone(),
            Some(_) => "(always)".into(),
            None => head
                .split_once(":=")
                .or_else(|| head.split_once('='))
                .map(|(_, rhs)| rhs.trim().to_owned())
                .unwrap_or_else(|| head.clone()),
        };

        let entity_id = match package.as_deref() {
            Some(pkg) => format!("{pkg}.{ident}"),
            None => ident.to_owned(),
        };

        rules.push(ParsedRegoRule {
            name: ident.to_owned(),
            entity_id,
            kind,
            head,
            condition_summary,
            unconditional_true,
            references: refs,
        });
        Ok(())
    };

    for raw_line in source.lines() {
        let (code_part, comment_part) = strip_rego_comment(raw_line);
        if let Some(comment) = comment_part {
            if !pending_comments.is_empty() {
                pending_comments.push('\n');
            }
            pending_comments.push_str(comment);
        }
        let code_trimmed = code_part.trim();
        if code_trimmed.is_empty() {
            if !current_stmt.is_empty() && brace_depth == 0 && paren_depth == 0 {
                let stmt = std::mem::take(&mut current_stmt);
                finalize_stmt(stmt, &mut pending_comments)?;
            }
            continue;
        }
        if !scan_rego_delimiters(code_trimmed, &mut brace_depth, &mut paren_depth) {
            return Err("unbalanced Rego braces or unterminated string literal".into());
        }
        if !current_stmt.is_empty() {
            current_stmt.push('\n');
        }
        current_stmt.push_str(code_trimmed);
        if brace_depth == 0 && paren_depth == 0 {
            let stmt = std::mem::take(&mut current_stmt);
            finalize_stmt(stmt, &mut pending_comments)?;
        }
    }

    if brace_depth != 0 || paren_depth != 0 {
        return Err("unclosed Rego block or delimiter".into());
    }
    if !current_stmt.is_empty() {
        let stmt = std::mem::take(&mut current_stmt);
        finalize_stmt(stmt, &mut pending_comments)?;
    }

    if package.is_none() && rules.is_empty() {
        return Err("expected a Rego package declaration or at least one rule".into());
    }

    Ok(ParsedRegoDoc {
        package,
        imports,
        defaults,
        rules,
    })
}

fn unescape_quoted(inner: &str) -> String {
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(esc) = chars.next() {
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn strip_cedar_comments(source: &str) -> Result<(String, Vec<(usize, String)>), String> {
    let bytes = source.as_bytes();
    let mut cleaned = String::with_capacity(source.len());
    let mut comments = Vec::new();
    let mut i = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            let ch = source[i..]
                .chars()
                .next()
                .unwrap_or(char::REPLACEMENT_CHARACTER);
            cleaned.push(ch);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            i += ch.len_utf8();
            continue;
        }
        if b == b'"' {
            in_string = true;
            cleaned.push('"');
            i += 1;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let start = i + 2;
            let end = source[start..]
                .find('\n')
                .map_or(source.len(), |rel| start + rel);
            comments.push((cleaned.len(), source[start..end].trim().to_owned()));
            i = end;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let start = i + 2;
            let Some(rel) = source[start..].find("*/") else {
                return Err("unterminated Cedar block comment".into());
            };
            comments.push((cleaned.len(), source[start..start + rel].trim().to_owned()));
            cleaned.push(' ');
            i = start + rel + 2;
            continue;
        }
        let ch = source[i..]
            .chars()
            .next()
            .unwrap_or(char::REPLACEMENT_CHARACTER);
        cleaned.push(ch);
        i += ch.len_utf8();
    }

    if in_string {
        return Err("unterminated Cedar string literal".into());
    }
    Ok((cleaned, comments))
}

fn split_cedar_statements(cleaned: &str) -> Result<Vec<(usize, usize, &str)>, String> {
    let bytes = cleaned.as_bytes();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut brace_depth = 0usize;
    let mut paren_depth = 0usize;
    let mut bracket_depth = 0usize;

    for (idx, &b) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' => brace_depth += 1,
            b'}' => {
                brace_depth = brace_depth
                    .checked_sub(1)
                    .ok_or_else(|| "unexpected closing '}' in Cedar policy".to_owned())?;
            }
            b'(' => paren_depth += 1,
            b')' => {
                paren_depth = paren_depth
                    .checked_sub(1)
                    .ok_or_else(|| "unexpected closing ')' in Cedar policy".to_owned())?;
            }
            b'[' => bracket_depth += 1,
            b']' => {
                bracket_depth = bracket_depth
                    .checked_sub(1)
                    .ok_or_else(|| "unexpected closing ']' in Cedar policy".to_owned())?;
            }
            b';' if brace_depth == 0 && paren_depth == 0 && bracket_depth == 0 => {
                let slice = cleaned[start..idx].trim();
                if !slice.is_empty() {
                    out.push((start, idx, slice));
                }
                start = idx + 1;
            }
            _ => {}
        }
    }
    if brace_depth != 0 || paren_depth != 0 || bracket_depth != 0 {
        return Err("unclosed Cedar delimiter or block".into());
    }
    let rem = cleaned[start..].trim();
    if !rem.is_empty() {
        return Err("Cedar policy statement must terminate with ';'".into());
    }
    Ok(out)
}

fn find_matching_delim(s: &str, open: u8, close: u8) -> Option<usize> {
    let bytes = s.as_bytes();
    if bytes.first() != Some(&open) {
        return None;
    }
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (idx, &b) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        if b == b'"' {
            in_string = true;
        } else if b == open {
            depth += 1;
        } else if b == close {
            depth -= 1;
            if depth == 0 {
                return Some(idx);
            }
        }
    }
    None
}

fn split_top_level_commas_cedar(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut start = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    let mut depth = 0usize;
    for (idx, &b) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b',' if depth == 0 => {
                out.push(&s[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

pub(crate) fn parse_cedar_core(source: &str) -> Result<ParsedCedarDoc, String> {
    if source.trim().is_empty() {
        return Err("expected non-empty Cedar policy".into());
    }
    let (cleaned, comments) = strip_cedar_comments(source)?;
    let stmts = split_cedar_statements(&cleaned)?;
    if stmts.is_empty() {
        return Err("expected at least one Cedar permit or forbid policy".into());
    }
    if stmts.len() > MAX_POLICY_STATEMENTS {
        return Err("Cedar policies exceed statement limit".into());
    }

    let mut policies = Vec::with_capacity(stmts.len());
    let mut prev_end = 0usize;

    for (stmt_idx, (stmt_start, stmt_end, stmt)) in stmts.into_iter().enumerate() {
        let mut cursor = stmt.trim_start();
        let mut annotations = Vec::new();
        let mut explicit_id = None;
        let mut ref_text = String::new();

        for (c_off, c_txt) in &comments {
            if *c_off >= prev_end && *c_off <= stmt_end {
                if !ref_text.is_empty() {
                    ref_text.push(' ');
                }
                ref_text.push_str(c_txt);
            }
        }
        prev_end = stmt_end;
        let _ = stmt_start;

        while let Some(after_at) = cursor.strip_prefix('@') {
            let mut end = 0usize;
            for (idx, ch) in after_at.char_indices() {
                if ch.is_ascii_alphanumeric() || ch == '_' {
                    end = idx + ch.len_utf8();
                } else {
                    break;
                }
            }
            if end == 0 {
                return Err("invalid Cedar annotation syntax".into());
            }
            let ann_name = after_at[..end].to_owned();
            let mut rest = after_at[end..].trim_start();
            let ann_val = if rest.starts_with('(') {
                let close = find_matching_delim(rest, b'(', b')')
                    .ok_or_else(|| "unclosed Cedar annotation argument".to_owned())?;
                let inner = rest[1..close].trim();
                rest = rest[close + 1..].trim_start();
                let cleaned_val = inner
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .map(unescape_quoted)
                    .unwrap_or_else(|| inner.to_owned());
                if !cleaned_val.is_empty() {
                    if !ref_text.is_empty() {
                        ref_text.push(' ');
                    }
                    ref_text.push_str(&cleaned_val);
                }
                if ann_name == "id" && !cleaned_val.trim().is_empty() {
                    explicit_id = Some(cleaned_val.trim().to_owned());
                }
                Some(cleaned_val)
            } else {
                None
            };
            annotations.push((ann_name, ann_val));
            cursor = rest;
        }

        let (effect, after_effect) = if let Some(rest) = cursor.strip_prefix("permit")
            && rest
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_whitespace() || c == '(')
        {
            ("permit", rest.trim_start())
        } else if let Some(rest) = cursor.strip_prefix("forbid")
            && rest
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_whitespace() || c == '(')
        {
            ("forbid", rest.trim_start())
        } else {
            return Err("expected Cedar 'permit' or 'forbid' keyword".into());
        };

        let close_scope = find_matching_delim(after_effect, b'(', b')')
            .ok_or_else(|| "expected Cedar policy scope '(principal, action, resource)'".to_owned())?;
        let scope_inner = &after_effect[1..close_scope];
        let mut principal = String::from("principal");
        let mut action = String::from("action");
        let mut resource = String::from("resource");
        for part in split_top_level_commas_cedar(scope_inner) {
            let trimmed = part.split_whitespace().collect::<Vec<_>>().join(" ");
            if trimmed.starts_with("principal") {
                principal = trimmed;
            } else if trimmed.starts_with("action") {
                action = trimmed;
            } else if trimmed.starts_with("resource") {
                resource = trimmed;
            } else if !trimmed.is_empty() {
                return Err(format!("unexpected Cedar scope clause: {trimmed}"));
            }
        }

        let principal_unbounded = principal == "principal";
        let resource_unbounded = resource == "resource";

        let mut tail = after_effect[close_scope + 1..].trim_start();
        let mut when_clause = None;
        let mut unless_clause = None;
        while !tail.is_empty() {
            if let Some(after_when) = tail.strip_prefix("when")
                && after_when
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_whitespace() || c == '{')
            {
                let rest = after_when.trim_start();
                let close = find_matching_delim(rest, b'{', b'}')
                    .ok_or_else(|| "unclosed Cedar 'when' block".to_owned())?;
                let inner = rest[1..close]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                when_clause = Some(inner);
                tail = rest[close + 1..].trim_start();
            } else if let Some(after_unless) = tail.strip_prefix("unless")
                && after_unless
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_whitespace() || c == '{')
            {
                let rest = after_unless.trim_start();
                let close = find_matching_delim(rest, b'{', b'}')
                    .ok_or_else(|| "unclosed Cedar 'unless' block".to_owned())?;
                let inner = rest[1..close]
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                unless_clause = Some(inner);
                tail = rest[close + 1..].trim_start();
            } else {
                return Err(format!("unexpected trailing Cedar clause: {tail}"));
            }
        }

        let id = explicit_id
            .clone()
            .unwrap_or_else(|| format!("cedar-{}", stmt_idx + 1));
        let references = extract_typed_refs(&ref_text);

        policies.push(ParsedCedarPolicy {
            id,
            explicit_id,
            effect,
            principal,
            action,
            resource,
            principal_unbounded,
            resource_unbounded,
            when_clause,
            unless_clause,
            annotations,
            references,
        });
    }

    Ok(ParsedCedarDoc { policies })
}
