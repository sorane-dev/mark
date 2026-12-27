// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fmt::Write as _,
};

use crate::{
    Theme,
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction},
    disclosure::{
        Cell, Entry, RenderConfig, parse_include_source, render_disclosure_view,
        render_source_only, source_label_for_lang,
    },
    inline::escape,
    util::truncate_chars,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, attribute,
    diagram_util::{DiagramLayout, SvgPalette, draw_box_edge, start_svg, wrap_diagram_html},
    findings_section, findings_summary_count, findings_to_extract, join_or_dash, nonempty_attr,
    push_finding, push_section,
};

const MAX_DIAGRAM_RULES: usize = 48;

/// RFC 8610 Appendix D Standard Prelude identifiers.
const CDDL_PRELUDE: &[&str] = &[
    "any",
    "uint",
    "nint",
    "int",
    "bstr",
    "bytes",
    "tstr",
    "text",
    "tdate",
    "time",
    "number",
    "biguint",
    "bignint",
    "bigint",
    "integer",
    "unsigned",
    "decfrac",
    "bigfloat",
    "eb64url",
    "eb64legacy",
    "eb16",
    "encoded-cbor",
    "uri",
    "b64url",
    "b64legacy",
    "regexp",
    "mime-message",
    "cbor-any",
    "float16",
    "float32",
    "float64",
    "float16-32",
    "float32-64",
    "float",
    "false",
    "true",
    "bool",
    "nil",
    "null",
    "undefined",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum AssignOp {
    Base,        // =
    TypeChoice,  // /=
    GroupChoice, // //=
}

impl AssignOp {
    const fn symbol(self) -> &'static str {
        match self {
            Self::Base => "=",
            Self::TypeChoice => "/=",
            Self::GroupChoice => "//=",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RuleKind {
    Map,
    Array,
    Group,
    Choice,
    Tagged,
    Type,
}

impl RuleKind {
    const fn badge(self) -> &'static str {
        match self {
            Self::Map => "MAP",
            Self::Array => "ARR",
            Self::Group => "GRP",
            Self::Choice => "CHOICE",
            Self::Tagged => "TAG",
            Self::Type => "TYPE",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Map => "Map",
            Self::Array => "Array",
            Self::Group => "Group",
            Self::Choice => "Choice",
            Self::Tagged => "Tagged",
            Self::Type => "Type",
        }
    }
}

struct CddlRule {
    name: String,
    generics: Vec<String>,
    op: AssignOp,
    kind: RuleKind,
    rhs: String,
    controls: Vec<String>,
    refs: Vec<String>,
    line: usize,
    has_wildcard: bool,
}

struct ParsedCddl {
    rules: Vec<CddlRule>,
    defined: BTreeSet<String>,
    undefined_refs: BTreeSet<String>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str, theme: Option<&Theme>) -> Rendered {
    let layout = DiagramLayout::parse(attrs)?;
    let include_source = parse_include_source(attrs)?;
    let rule_filter = attribute(attrs, "rule");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "CDDL schema".into());

    let parsed = parse_cddl(source)?;
    let filtered: Vec<&CddlRule> = filter_rules(&parsed.rules, rule_filter.as_deref())?;

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "cddl",
        source_label: source_label_for_lang("cddl"),
        include_source,
    };

    match layout {
        DiagramLayout::Source => Ok(render_source_only(&config)),
        DiagramLayout::Diagram => {
            let svg = render_diagram_svg(&filtered, &parsed.defined, theme)?;
            wrap_diagram_html(source, "cddl", "cddl", "CDDL schema", attrs, svg)
        }
        DiagramLayout::Table | DiagramLayout::Tree => {
            let mut sections = Vec::new();
            let rule_entries: Vec<Entry> = filtered
                .iter()
                .map(|r| {
                    let name = if r.generics.is_empty() {
                        r.name.clone()
                    } else {
                        format!("{}<{}>", r.name, r.generics.join(", "))
                    };
                    Entry {
                        name,
                        cells: vec![
                            Cell::Text(r.op.symbol().to_owned()),
                            Cell::Text(r.kind.label().to_owned()),
                            Cell::Text(truncate_chars(&collapse_ws(&r.rhs), 140)),
                            Cell::Text(join_or_dash(&r.refs)),
                            Cell::Text(join_or_dash(&r.controls)),
                        ],
                    }
                })
                .collect();
            push_section(
                &mut sections,
                "Rules",
                &["Rule", "Op", "Kind", "Definition", "References", "Controls"],
                rule_entries,
            );

            if let Some(sec) = findings_section("Static audits", "Rule", &parsed.findings) {
                sections.push(sec);
            }

            let rule_count = filtered.len().to_string();
            let undef_count = parsed.undefined_refs.len().to_string();
            let finding_summary = findings_summary_count(parsed.findings.len());
            let mut overview = vec![("Rules", rule_count.as_str())];
            if !parsed.undefined_refs.is_empty() {
                overview.push(("Undefined refs", undef_count.as_str()));
            }
            if !finding_summary.is_empty() {
                overview.push(("Audits", finding_summary.as_str()));
            }
            Ok(render_disclosure_view(
                layout.to_disclosure_layout(),
                &config,
                &overview,
                &sections,
            ))
        }
    }
}

pub(super) fn render_svg(
    source: &str,
    attrs: &str,
    theme: Option<&Theme>,
) -> Result<Option<String>, String> {
    if DiagramLayout::parse(attrs)? != DiagramLayout::Diagram {
        return Ok(None);
    }
    let parsed = parse_cddl(source)?;
    let rule_filter = attribute(attrs, "rule");
    let filtered = filter_rules(&parsed.rules, rule_filter.as_deref())?;
    render_diagram_svg(&filtered, &parsed.defined, theme).map(Some)
}

pub(super) fn extract(source: &str) -> SpecBlockExtraction {
    let Ok(parsed) = parse_cddl(source) else {
        return SpecBlockExtraction::default();
    };
    let entities = parsed
        .rules
        .iter()
        .map(|rule| ExtractedEntity {
            kind: "rule".into(),
            id: rule.name.clone(),
            anchor: None,
            label: Some(format!(
                "{} {} ({})",
                rule.name,
                rule.op.symbol(),
                rule.kind.label()
            )),
            references: rule.refs.clone(),
        })
        .collect();
    SpecBlockExtraction {
        title: Some("CDDL schema".into()),
        entities,
        findings: findings_to_extract(&parsed.findings),
        ..Default::default()
    }
}

fn filter_rules<'a>(
    rules: &'a [CddlRule],
    filter: Option<&str>,
) -> Result<Vec<&'a CddlRule>, String> {
    let Some(raw) = filter else {
        return Ok(rules.iter().collect());
    };
    let wanted: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if wanted.is_empty() {
        return Err("no matching CDDL rule".into());
    }
    let matched: Vec<&CddlRule> = rules
        .iter()
        .filter(|r| wanted.iter().any(|w| r.name.eq_ignore_ascii_case(w)))
        .collect();
    if matched.is_empty() {
        return Err(format!("no CDDL rule matched rule={raw}"));
    }
    Ok(matched)
}

fn parse_cddl(source: &str) -> Result<ParsedCddl, String> {
    // Strip `; ...` comments while respecting string literals `"..."` and `'...'`.
    let cleaned_lines = strip_cddl_comments(source);
    let mut raw_rules: Vec<(String, Vec<String>, AssignOp, String, usize)> = Vec::new();

    for (line_no, line) in cleaned_lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((name, generics, op, rhs)) = split_rule_header(trimmed) {
            if raw_rules.len() >= MAX_SPEC_ROWS {
                return Err("CDDL schema exceeds 1024 rules".into());
            }
            raw_rules.push((name, generics, op, rhs.trim().to_owned(), line_no));
        } else if let Some(last) = raw_rules.last_mut() {
            if !last.3.is_empty() {
                last.3.push('\n');
            }
            last.3.push_str(trimmed);
        } else {
            return Err(format!(
                "line {line_no}: expected CDDL rule assignment ('=', '/=', or '//=')"
            ));
        }
    }

    if raw_rules.is_empty() {
        return Err("expected at least one CDDL rule".into());
    }

    let mut rules = Vec::with_capacity(raw_rules.len());
    let mut base_counts: HashMap<String, usize> = HashMap::new();
    let mut defined = BTreeSet::new();

    for (name, generics, op, rhs, line) in raw_rules {
        if rhs.trim().is_empty() {
            return Err(format!(
                "line {line}: CDDL rule '{name}' has an empty right-hand side"
            ));
        }
        defined.insert(name.clone());
        if op == AssignOp::Base {
            *base_counts.entry(name.clone()).or_insert(0) += 1;
        }
        let kind = classify_rhs(&rhs);
        let controls = extract_controls(&rhs);
        let generic_set: HashSet<&str> = generics.iter().map(String::as_str).collect();
        let refs = extract_references(&rhs, &generic_set);
        let has_wildcard = has_unbounded_wildcard(&rhs);
        rules.push(CddlRule {
            name,
            generics,
            op,
            kind,
            rhs,
            controls,
            refs,
            line,
            has_wildcard,
        });
    }

    let mut findings = Vec::new();
    let mut undefined_refs = BTreeSet::new();
    let mut all_referenced = HashSet::new();

    // Duplicate base definitions
    let mut reported_dup = HashSet::new();
    for rule in &rules {
        if rule.op == AssignOp::Base
            && base_counts.get(&rule.name).copied().unwrap_or(0) > 1
            && reported_dup.insert(rule.name.clone())
        {
            push_finding(
                &mut findings,
                Severity::High,
                "Duplicate base definition",
                &rule.name,
                format!(
                    "Rule '{}' is defined multiple times with '=' (use '/=' or '//=' to extend)",
                    rule.name
                ),
            );
        }
        if rule.op != AssignOp::Base && base_counts.get(&rule.name).copied().unwrap_or(0) == 0 {
            push_finding(
                &mut findings,
                Severity::Info,
                "Extension without base rule",
                &rule.name,
                format!(
                    "Line {}: rule '{}' uses '{}' without a local '=' base definition",
                    rule.line,
                    rule.name,
                    rule.op.symbol()
                ),
            );
        }
        for r in &rule.refs {
            all_referenced.insert(r.clone());
            if !defined.contains(r) && !is_prelude(r) {
                undefined_refs.insert(r.clone());
                push_finding(
                    &mut findings,
                    Severity::High,
                    "Undefined rule reference",
                    &rule.name,
                    format!("Line {}: references undefined CDDL rule '{r}'", rule.line),
                );
            }
        }
        if rule.has_wildcard {
            push_finding(
                &mut findings,
                Severity::Info,
                "Unbounded wildcard extension",
                &rule.name,
                format!(
                    "Line {}: rule '{}' allows arbitrary extension entries (* ... => any)",
                    rule.line, rule.name
                ),
            );
        }
    }

    // Unused non-root rules (first rule is treated as root/entry point)
    if rules.len() > 1 {
        let root_name = &rules[0].name;
        let mut reported_unused = HashSet::new();
        for rule in rules.iter().skip(1) {
            if &rule.name != root_name
                && !all_referenced.contains(&rule.name)
                && !rule.name.starts_with('$')
                && reported_unused.insert(rule.name.clone())
            {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "Unreferenced rule",
                    &rule.name,
                    format!(
                        "Rule '{}' is not referenced by any other rule in this block",
                        rule.name
                    ),
                );
            }
        }
    }

    Ok(ParsedCddl {
        rules,
        defined,
        undefined_refs,
        findings,
    })
}

fn strip_cddl_comments(source: &str) -> Vec<(usize, String)> {
    source
        .lines()
        .enumerate()
        .map(|(idx, line)| {
            let mut out = String::with_capacity(line.len());
            let mut in_quote: Option<char> = None;
            let mut escaped = false;
            for ch in line.chars() {
                if let Some(q) = in_quote {
                    out.push(ch);
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == q {
                        in_quote = None;
                    }
                    continue;
                }
                match ch {
                    ';' => break,
                    '"' | '\'' => {
                        in_quote = Some(ch);
                        out.push(ch);
                    }
                    _ => out.push(ch),
                }
            }
            (idx + 1, out)
        })
        .collect()
}

fn split_rule_header(line: &str) -> Option<(String, Vec<String>, AssignOp, &str)> {
    let bytes = line.as_bytes();
    if bytes.is_empty() || !is_cddl_ident_start(bytes[0]) {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() && is_cddl_ident_cont(bytes[i]) {
        i += 1;
    }
    let name = line[..i].to_owned();
    let mut rest = line[i..].trim_start();
    let mut generics = Vec::new();
    if let Some(after_lt) = rest.strip_prefix('<') {
        let close = after_lt.find('>')?;
        for part in after_lt[..close].split(',') {
            let p = part.trim();
            if !p.is_empty() {
                generics.push(p.to_owned());
            }
        }
        rest = after_lt[close + 1..].trim_start();
    }
    let (op, rhs) = if let Some(after) = rest.strip_prefix("//=") {
        (AssignOp::GroupChoice, after)
    } else if let Some(after) = rest.strip_prefix("/=") {
        (AssignOp::TypeChoice, after)
    } else {
        let after = rest.strip_prefix('=')?;
        // Reject `=>` (map member arrow inside multi-line map body)
        if after.starts_with('>') {
            return None;
        }
        (AssignOp::Base, after)
    };
    Some((name, generics, op, rhs))
}

fn is_cddl_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || matches!(b, b'@' | b'_' | b'$')
}

fn is_cddl_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'@' | b'$')
}

fn classify_rhs(rhs: &str) -> RuleKind {
    let t = rhs.trim();
    if t.starts_with('{') {
        RuleKind::Map
    } else if t.starts_with('[') {
        RuleKind::Array
    } else if t.starts_with('(') {
        RuleKind::Group
    } else if t.starts_with("#6.") {
        RuleKind::Tagged
    } else if has_top_level_slash(t) {
        RuleKind::Choice
    } else {
        RuleKind::Type
    }
}

fn has_top_level_slash(s: &str) -> bool {
    let mut depth = 0usize;
    let mut in_quote: Option<char> = None;
    let mut escaped = false;
    for ch in s.chars() {
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => in_quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            '/' if depth == 0 => return true,
            _ => {}
        }
    }
    false
}

fn extract_controls(rhs: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let bytes = rhs.as_bytes();
    let mut i = 0;
    let mut in_quote: Option<u8> = None;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            i += 1;
            continue;
        }
        if b == b'.'
            && (i == 0 || bytes[i - 1].is_ascii_whitespace() || matches!(bytes[i - 1], b')' | b']'))
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_alphabetic()
        {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'-') {
                i += 1;
            }
            let ctrl = rhs[start..i].to_owned();
            if seen.insert(ctrl.clone()) {
                out.push(ctrl);
            }
            continue;
        }
        i += 1;
    }
    out
}

fn extract_references(rhs: &str, generics: &HashSet<&str>) -> Vec<String> {
    let mut refs = Vec::new();
    let mut seen = HashSet::new();
    let bytes = rhs.as_bytes();
    let mut i = 0;
    let mut in_quote: Option<u8> = None;
    let mut escaped = false;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if b == b'"' || b == b'\'' {
            in_quote = Some(b);
            i += 1;
            continue;
        }
        // Skip byte string prefixes like h'...' or b64'...'
        if (b == b'h' && bytes.get(i + 1) == Some(&b'\'')) || (rhs[i..].starts_with("b64'")) {
            if b == b'h' {
                i += 1;
            } else {
                i += 3;
            }
            continue;
        }
        // Skip control operators like `.size`, `.regexp`
        if b == b'.'
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_alphabetic()
            && (i == 0 || !is_cddl_ident_cont(bytes[i - 1]))
        {
            i += 1;
            while i < bytes.len() && is_cddl_ident_cont(bytes[i]) {
                i += 1;
            }
            continue;
        }
        if is_cddl_ident_start(b) {
            let start = i;
            i += 1;
            while i < bytes.len() && is_cddl_ident_cont(bytes[i]) {
                i += 1;
            }
            let token = &rhs[start..i];
            // Bareword member key `key:` is not a rule reference (unless followed by `=>` or value).
            let rest = rhs[i..].trim_start();
            let is_bareword_key = rest.starts_with(':') && !rest.starts_with("::");
            if !is_bareword_key
                && !is_prelude(token)
                && !generics.contains(token)
                && !token.starts_with('#')
                && seen.insert(token.to_owned())
            {
                refs.push(token.to_owned());
            }
            continue;
        }
        i += 1;
    }
    refs
}

fn is_prelude(ident: &str) -> bool {
    CDDL_PRELUDE.contains(&ident)
}

fn has_unbounded_wildcard(rhs: &str) -> bool {
    let collapsed = collapse_ws(rhs);
    collapsed.contains("* any => any")
        || collapsed.contains("* tstr => any")
        || collapsed.contains("* text => any")
        || collapsed.contains("* int => any")
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn render_diagram_svg(
    rules: &[&CddlRule],
    defined: &BTreeSet<String>,
    theme: Option<&Theme>,
) -> Result<String, String> {
    if rules.len() > MAX_DIAGRAM_RULES {
        return Err(format!(
            "CDDL diagram supports at most {MAX_DIAGRAM_RULES} rules; filter with rule="
        ));
    }

    let p = SvgPalette::from_theme(theme);

    // Layout rules in a clean 2-column grid with directed Bezier edges between known rules.
    let cols = if rules.len() <= 3 { 1 } else { 2 };
    let box_w = 270usize;
    let box_h = 66usize;
    let col_gap = 72usize;
    let row_gap = 28usize;
    let pad = 24usize;
    let rows = rules.len().div_ceil(cols);
    let width = pad * 2 + cols * box_w + (cols.saturating_sub(1)) * col_gap;
    let height = pad * 2 + rows * box_h + (rows.saturating_sub(1)) * row_gap;

    let mut positions: HashMap<&str, (usize, usize)> = HashMap::new();
    for (idx, rule) in rules.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let x = pad + col * (box_w + col_gap);
        let y = pad + row * (box_h + row_gap);
        positions.entry(rule.name.as_str()).or_insert((x, y));
    }

    let mut svg = String::new();
    start_svg(
        &mut svg,
        width,
        height,
        true,
        Some(("cddl-arrow", p.accent)),
    );

    // Edges first so boxes sit cleanly on top
    for rule in rules {
        let Some(&(sx, sy)) = positions.get(rule.name.as_str()) else {
            continue;
        };
        for target in &rule.refs {
            if target == &rule.name {
                continue;
            }
            let Some(&(tx, ty)) = positions.get(target.as_str()) else {
                continue;
            };
            draw_box_edge(
                &mut svg,
                sx,
                sy,
                tx,
                ty,
                box_w,
                box_h,
                p.accent,
                "cddl-arrow",
                Some("0.75"),
            );
        }
    }

    // Rule cards
    for (idx, rule) in rules.iter().enumerate() {
        let col = idx % cols;
        let row = idx / cols;
        let x = pad + col * (box_w + col_gap);
        let y = pad + row * (box_h + row_gap);
        let badge = rule.kind.badge();
        let has_undef = rule
            .refs
            .iter()
            .any(|r| !defined.contains(r) && !is_prelude(r));
        let stroke = if has_undef { "#dc2626" } else { p.border };
        let summary = truncate_chars(&collapse_ws(&rule.rhs), 32);
        let label = truncate_chars(&rule.name, 22);
        let _ = writeln!(
            svg,
            "<g><rect x=\"{x}\" y=\"{y}\" width=\"{box_w}\" height=\"{box_h}\" rx=\"8\" fill=\"{}\" stroke=\"{stroke}\" stroke-width=\"1.5\"/>",
            p.surface
        );
        let _ = writeln!(
            svg,
            "<rect x=\"{}\" y=\"{}\" width=\"54\" height=\"18\" rx=\"4\" fill=\"{}\" fill-opacity=\"0.14\"/>",
            x + 10,
            y + 10,
            p.accent
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"10\" font-weight=\"700\" fill=\"{}\">{}</text>",
            x + 16,
            y + 23,
            p.accent,
            escape(badge)
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"12\" font-weight=\"700\" fill=\"{}\">{}</text>",
            x + 72,
            y + 23,
            p.text,
            escape(&label)
        );
        let _ = writeln!(
            svg,
            "<text x=\"{}\" y=\"{}\" font-size=\"10.5\" fill=\"{}\">{}</text></g>",
            x + 12,
            y + 49,
            p.muted,
            escape(&summary)
        );
    }

    svg.push_str("</svg>");
    Ok(svg)
}
