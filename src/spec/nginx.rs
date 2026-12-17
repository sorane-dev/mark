// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};

use super::{MAX_SPEC_ROWS, Rendered, attribute, nonempty_attr, render_disclosure_view};

const MAX_DEPTH: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Severity {
    Info,
    Medium,
    High,
}

impl Severity {
    fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

enum Tok {
    Word(String),
    LBrace,
    RBrace,
    Semi,
}

struct Node {
    name: String,
    args: Vec<String>,
    children: Option<Vec<Node>>,
}

struct ServerSummary {
    name: String,
    listen: Vec<String>,
    tls_notes: Vec<String>,
    location_count: usize,
}

struct LocationSummary {
    location: String,
    server: String,
    target: String,
    notes: Vec<String>,
}

struct UpstreamSummary {
    name: String,
    backends: Vec<String>,
}

struct Finding {
    title: String,
    severity: Severity,
    scope: String,
    detail: String,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let server_filter = attribute(attrs, "server");
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Nginx configuration".into());

    let tokens = tokenize_nginx(source)?;
    if tokens.is_empty() {
        return Err("expected at least one Nginx directive".into());
    }
    let mut node_budget = MAX_SPEC_ROWS;
    let nodes = parse_block(&tokens, 0, &mut node_budget)?;
    if nodes.is_empty() {
        return Err("expected at least one Nginx directive".into());
    }

    let mut upstream_names = BTreeSet::new();
    collect_upstream_names(&nodes, &mut upstream_names);

    let mut servers = Vec::new();
    let mut locations = Vec::new();
    let mut upstreams = Vec::new();
    let mut top_directives = Vec::new();
    let mut findings = Vec::new();

    let ctx = WalkContext {
        server_label: None,
        parent_add_header: false,
        server_tokens_off: false,
        has_http_or_server: false,
        in_location: false,
    };
    let mut any_unprotected_scope = false;

    walk_nodes(
        &nodes,
        &ctx,
        &upstream_names,
        &mut servers,
        &mut locations,
        &mut upstreams,
        &mut top_directives,
        &mut findings,
        &mut any_unprotected_scope,
    );

    if any_unprotected_scope {
        findings.push(Finding {
            title: "Consider disabling server_tokens".into(),
            severity: Severity::Info,
            scope: "global".into(),
            detail: "Consider setting server_tokens off to avoid exposing Nginx version headers"
                .into(),
        });
    }

    let server_matches = |srv_name: &str| -> bool {
        server_filter.as_deref().is_none_or(|want| {
            srv_name
                .to_ascii_lowercase()
                .contains(&want.to_ascii_lowercase())
        })
    };

    let server_entries: Vec<Entry> = servers
        .iter()
        .filter(|s| server_matches(&s.name))
        .map(|s| Entry {
            name: s.name.clone(),
            cells: vec![
                Cell::Text(s.listen.join(", ")),
                Cell::Text(s.tls_notes.join("; ")),
                Cell::Text(s.location_count.to_string()),
            ],
        })
        .collect();

    let location_entries: Vec<Entry> = locations
        .iter()
        .filter(|l| server_matches(&l.server))
        .map(|l| Entry {
            name: l.location.clone(),
            cells: vec![
                Cell::Text(l.server.clone()),
                Cell::Text(l.target.clone()),
                Cell::Text(l.notes.join("; ")),
            ],
        })
        .collect();

    let upstream_entries: Vec<Entry> = upstreams
        .iter()
        .map(|u| Entry {
            name: u.name.clone(),
            cells: vec![Cell::Text(u.backends.join(", "))],
        })
        .collect();

    let finding_entries: Vec<Entry> = findings
        .iter()
        .map(|f| Entry {
            name: f.title.clone(),
            cells: vec![
                Cell::Text(f.severity.label().into()),
                Cell::Text(f.scope.clone()),
                Cell::Text(f.detail.clone()),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    if !server_entries.is_empty() {
        sections.push(Section {
            title: "Servers".into(),
            columns: vec![
                "Server".into(),
                "Listen".into(),
                "TLS / Security".into(),
                "Locations".into(),
            ],
            entries: server_entries,
        });
    }
    if !location_entries.is_empty() {
        sections.push(Section {
            title: "Locations".into(),
            columns: vec![
                "Location".into(),
                "Server".into(),
                "Target / Action".into(),
                "Notes".into(),
            ],
            entries: location_entries,
        });
    }
    if !upstream_entries.is_empty() {
        sections.push(Section {
            title: "Upstreams".into(),
            columns: vec!["Upstream".into(), "Backends".into()],
            entries: upstream_entries,
        });
    }
    if sections.is_empty() && !top_directives.is_empty() {
        sections.push(Section {
            title: "Directives".into(),
            columns: vec!["Directive".into(), "Arguments".into()],
            entries: top_directives,
        });
    }
    if !finding_entries.is_empty() {
        sections.push(Section {
            title: "Audit findings".into(),
            columns: vec![
                "Finding".into(),
                "Severity".into(),
                "Scope".into(),
                "Detail".into(),
            ],
            entries: finding_entries,
        });
    }

    let servers_cnt = servers.len().to_string();
    let locations_cnt = locations.len().to_string();
    let upstreams_cnt = upstreams.len().to_string();
    let findings_summary = if findings.is_empty() {
        String::new()
    } else {
        format!("{} issues", findings.len())
    };

    let overview = [
        ("Servers", servers_cnt.as_str()),
        ("Locations", locations_cnt.as_str()),
        ("Upstreams", upstreams_cnt.as_str()),
        ("Findings", findings_summary.as_str()),
    ];

    Ok(render_disclosure_view(
        layout,
        &RenderConfig {
            prefix: "spec",
            title: &title,
            source,
            source_lang: "nginx",
            source_label: source_label_for_lang("nginx"),
            include_source,
        },
        &overview,
        &sections,
    ))
}

#[derive(Clone)]
struct WalkContext {
    server_label: Option<String>,
    parent_add_header: bool,
    server_tokens_off: bool,
    has_http_or_server: bool,
    in_location: bool,
}

fn tokenize_nginx(source: &str) -> Result<Vec<Tok>, String> {
    let mut tokens = Vec::new();
    let mut chars = source.chars().peekable();
    let mut line_no = 1usize;

    while let Some(&ch) = chars.peek() {
        if ch == '\n' {
            line_no += 1;
            chars.next();
            continue;
        }
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '#' {
            for c in chars.by_ref() {
                if c == '\n' {
                    line_no += 1;
                    break;
                }
            }
            continue;
        }
        if ch == '{' {
            tokens.push(Tok::LBrace);
            chars.next();
            continue;
        }
        if ch == '}' {
            tokens.push(Tok::RBrace);
            chars.next();
            continue;
        }
        if ch == ';' {
            tokens.push(Tok::Semi);
            chars.next();
            continue;
        }
        if ch == '"' || ch == '\'' {
            let quote = ch;
            chars.next();
            let mut buf = String::new();
            let mut closed = false;
            while let Some(c) = chars.next() {
                if c == '\n' {
                    line_no += 1;
                }
                if c == '\\' {
                    if let Some(esc) = chars.next() {
                        if esc == '\n' {
                            line_no += 1;
                        }
                        buf.push(esc);
                    } else {
                        return Err(format!("line {line_no}: trailing escape in string"));
                    }
                } else if c == quote {
                    closed = true;
                    break;
                } else {
                    buf.push(c);
                }
            }
            if !closed {
                return Err(format!(
                    "line {line_no}: unclosed quoted string in Nginx config"
                ));
            }
            tokens.push(Tok::Word(buf));
            continue;
        }

        let mut word = String::new();
        while let Some(&c) = chars.peek() {
            if c.is_whitespace() || matches!(c, '{' | '}' | ';') {
                break;
            }
            word.push(c);
            chars.next();
        }
        tokens.push(Tok::Word(word));
    }

    Ok(tokens)
}

fn parse_block(tokens: &[Tok], depth: usize, budget: &mut usize) -> Result<Vec<Node>, String> {
    if depth > MAX_DEPTH {
        return Err("Nginx configuration nesting exceeds 16 levels".into());
    }
    let (nodes, consumed) = parse_block_inner(tokens, depth, budget)?;
    if consumed < tokens.len() {
        return Err("unexpected closing '}' in Nginx configuration".into());
    }
    Ok(nodes)
}

fn parse_block_inner(
    tokens: &[Tok],
    depth: usize,
    budget: &mut usize,
) -> Result<(Vec<Node>, usize), String> {
    if depth > MAX_DEPTH {
        return Err("Nginx configuration nesting exceeds 16 levels".into());
    }
    let mut nodes = Vec::new();
    let mut i = 0;

    while i < tokens.len() {
        match &tokens[i] {
            Tok::RBrace => {
                if depth == 0 {
                    return Err("unexpected closing '}' in Nginx configuration".into());
                }
                return Ok((nodes, i + 1));
            }
            Tok::Semi => {
                i += 1;
            }
            Tok::LBrace => {
                return Err("unexpected '{' without directive name in Nginx configuration".into());
            }
            Tok::Word(name) => {
                *budget = budget
                    .checked_sub(1)
                    .ok_or("Nginx configuration exceeds 1024 directives")?;
                let dir_name = name.clone();
                i += 1;
                let mut args = Vec::new();
                let mut completed = false;
                while i < tokens.len() {
                    match &tokens[i] {
                        Tok::Word(arg) => {
                            args.push(arg.clone());
                            i += 1;
                        }
                        Tok::Semi => {
                            i += 1;
                            nodes.push(Node {
                                name: dir_name.clone(),
                                args,
                                children: None,
                            });
                            completed = true;
                            break;
                        }
                        Tok::LBrace => {
                            i += 1;
                            let (children, inner_consumed) =
                                parse_block_inner(&tokens[i..], depth + 1, budget)?;
                            i += inner_consumed;
                            nodes.push(Node {
                                name: dir_name.clone(),
                                args,
                                children: Some(children),
                            });
                            completed = true;
                            break;
                        }
                        Tok::RBrace => {
                            return Err(format!("directive '{dir_name}' missing ';' before '}}'"));
                        }
                    }
                }
                if !completed {
                    return Err(format!("directive '{dir_name}' missing trailing ';'"));
                }
            }
        }
    }

    if depth > 0 {
        return Err("unclosed '{' block in Nginx configuration".into());
    }
    Ok((nodes, i))
}

fn collect_upstream_names(nodes: &[Node], out: &mut BTreeSet<String>) {
    for node in nodes {
        if node.name == "upstream"
            && let Some(name) = node.args.first()
        {
            out.insert(name.to_ascii_lowercase());
        }
        if let Some(ref children) = node.children {
            collect_upstream_names(children, out);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn walk_nodes(
    nodes: &[Node],
    ctx: &WalkContext,
    upstream_names: &BTreeSet<String>,
    servers: &mut Vec<ServerSummary>,
    locations: &mut Vec<LocationSummary>,
    upstreams: &mut Vec<UpstreamSummary>,
    top_directives: &mut Vec<Entry>,
    findings: &mut Vec<Finding>,
    any_unprotected_scope: &mut bool,
) -> (bool, bool) {
    let scope_label = ctx.server_label.as_deref().unwrap_or("global");
    let mut local_add_header = ctx.parent_add_header;
    let mut local_tokens_off = ctx.server_tokens_off;
    let mut local_explicit_on = false;

    // First pass in current block: detect add_header and server_tokens at this scope.
    for node in nodes {
        if node.children.is_none() {
            if node.name == "add_header" {
                local_add_header = true;
            } else if node.name == "server_tokens" {
                if node
                    .args
                    .first()
                    .is_some_and(|a| a.eq_ignore_ascii_case("off"))
                {
                    local_tokens_off = true;
                    local_explicit_on = false;
                } else if node
                    .args
                    .first()
                    .is_some_and(|a| a.eq_ignore_ascii_case("on"))
                {
                    local_tokens_off = false;
                    local_explicit_on = true;
                    findings.push(Finding {
                        title: "server_tokens enabled".into(),
                        severity: Severity::Medium,
                        scope: scope_label.to_owned(),
                        detail: "server_tokens on exposes Nginx version details".into(),
                    });
                }
            }
        }
    }

    for node in nodes {
        match (node.name.as_str(), &node.children) {
            ("http", Some(children)) => {
                for child in children {
                    if child.children.is_some() {
                        continue;
                    }
                    match child.name.as_str() {
                        "ssl_protocols" => {
                            let bad: Vec<&str> = child
                                .args
                                .iter()
                                .map(String::as_str)
                                .filter(|p| {
                                    matches!(
                                        p.to_ascii_uppercase().as_str(),
                                        "SSLV2" | "SSLV3" | "TLSV1" | "TLSV1.1"
                                    )
                                })
                                .collect();
                            if !bad.is_empty() {
                                findings.push(Finding {
                                    title: "Legacy TLS/SSL protocol".into(),
                                    severity: Severity::High,
                                    scope: "http".into(),
                                    detail: format!(
                                        "Legacy TLS/SSL protocol enabled ({})",
                                        bad.join(", ")
                                    ),
                                });
                            }
                        }
                        "autoindex"
                            if child
                                .args
                                .first()
                                .is_some_and(|a| a.eq_ignore_ascii_case("on")) =>
                        {
                            findings.push(Finding {
                                title: "Directory listing enabled".into(),
                                severity: Severity::Medium,
                                scope: "http".into(),
                                detail: "Directory listing enabled (autoindex on)".into(),
                            });
                        }
                        _ => {}
                    }
                }
                let servers_before = servers.len();
                let next_ctx = WalkContext {
                    server_label: Some("http".into()),
                    parent_add_header: local_add_header,
                    server_tokens_off: local_tokens_off,
                    has_http_or_server: true,
                    in_location: false,
                };
                let (http_off, http_on) = walk_nodes(
                    children,
                    &next_ctx,
                    upstream_names,
                    servers,
                    locations,
                    upstreams,
                    top_directives,
                    findings,
                    any_unprotected_scope,
                );
                if servers.len() == servers_before && !http_off && !http_on {
                    *any_unprotected_scope = true;
                }
            }
            ("upstream", Some(children)) => {
                let name = node
                    .args
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "(unnamed)".into());
                let backends = children
                    .iter()
                    .filter(|c| c.name == "server" && c.children.is_none())
                    .map(|c| c.args.join(" "))
                    .collect();
                upstreams.push(UpstreamSummary { name, backends });
            }
            ("server", Some(children)) => {
                let server_names = collect_arg_values(children, "server_name");
                let listens = collect_arg_values(children, "listen");
                let srv_label = if !server_names.is_empty() {
                    server_names.join(" ")
                } else if !listens.is_empty() {
                    format!("server ({})", listens[0])
                } else {
                    format!("server #{}", servers.len() + 1)
                };

                let mut tls_notes = Vec::new();
                let mut srv_add_header = local_add_header;
                for child in children {
                    if child.children.is_some() {
                        continue;
                    }
                    match child.name.as_str() {
                        "ssl_protocols" => {
                            let bad: Vec<&str> = child
                                .args
                                .iter()
                                .map(String::as_str)
                                .filter(|p| {
                                    matches!(
                                        p.to_ascii_uppercase().as_str(),
                                        "SSLV2" | "SSLV3" | "TLSV1" | "TLSV1.1"
                                    )
                                })
                                .collect();
                            if !bad.is_empty() {
                                tls_notes.push(format!("legacy TLS: {}", bad.join(", ")));
                                findings.push(Finding {
                                    title: "Legacy TLS/SSL protocol".into(),
                                    severity: Severity::High,
                                    scope: srv_label.clone(),
                                    detail: format!(
                                        "Legacy TLS/SSL protocol enabled ({})",
                                        bad.join(", ")
                                    ),
                                });
                            } else if !child.args.is_empty() {
                                tls_notes.push(child.args.join(" "));
                            }
                        }
                        "autoindex"
                            if child
                                .args
                                .first()
                                .is_some_and(|a| a.eq_ignore_ascii_case("on")) =>
                        {
                            tls_notes.push("autoindex on".into());
                            findings.push(Finding {
                                title: "Directory listing enabled".into(),
                                severity: Severity::Medium,
                                scope: srv_label.clone(),
                                detail: "Directory listing enabled (autoindex on)".into(),
                            });
                        }
                        "add_header" => srv_add_header = true,
                        _ => {}
                    }
                }

                let locs_before = locations.len();
                let next_ctx = WalkContext {
                    server_label: Some(srv_label.clone()),
                    parent_add_header: srv_add_header,
                    server_tokens_off: local_tokens_off,
                    has_http_or_server: true,
                    in_location: false,
                };
                let (srv_off, srv_on) = walk_nodes(
                    children,
                    &next_ctx,
                    upstream_names,
                    servers,
                    locations,
                    upstreams,
                    top_directives,
                    findings,
                    any_unprotected_scope,
                );
                if !srv_off && !srv_on {
                    *any_unprotected_scope = true;
                }
                let location_count = locations.len() - locs_before;

                servers.push(ServerSummary {
                    name: srv_label,
                    listen: listens,
                    tls_notes,
                    location_count,
                });
            }
            ("location", Some(children)) => {
                let (modifier, path) = parse_location_args(&node.args);
                let loc_display = node.args.join(" ");
                let srv = ctx.server_label.clone().unwrap_or_else(|| "global".into());
                let mut targets = Vec::new();
                let mut notes = Vec::new();
                let mut loc_has_add_header = false;

                for child in children {
                    if child.children.is_some() {
                        continue;
                    }
                    let joined = child.args.join(" ");
                    match child.name.as_str() {
                        "proxy_pass" => {
                            targets.push(format!("proxy_pass {joined}"));
                            if let Some(url) = child.args.first()
                                && is_nonlocal_plaintext_http(url, upstream_names)
                            {
                                notes.push("plaintext HTTP proxy".into());
                                findings.push(Finding {
                                    title: "Plaintext proxy_pass".into(),
                                    severity: Severity::Info,
                                    scope: format!("{srv} ({loc_display})"),
                                    detail: format!(
                                        "Upstream proxy_pass uses plaintext HTTP ({url})"
                                    ),
                                });
                            }
                        }
                        "root" => targets.push(format!("root {joined}")),
                        "alias" => {
                            targets.push(format!("alias {joined}"));
                            if !matches!(modifier.as_str(), "~" | "~*" | "=")
                                && !path.ends_with('/')
                                && child.args.first().is_some_and(|a| a.ends_with('/'))
                            {
                                notes.push("alias path traversal risk".into());
                                findings.push(Finding {
                                    title: "alias path traversal risk".into(),
                                    severity: Severity::High,
                                    scope: format!("{srv} ({loc_display})"),
                                    detail: "location without trailing '/' paired with alias ending in '/' enables path traversal".into(),
                                });
                            }
                        }
                        "return" => targets.push(format!("return {joined}")),
                        "rewrite" => targets.push(format!("rewrite {joined}")),
                        "try_files" => targets.push(format!("try_files {joined}")),
                        "autoindex"
                            if child
                                .args
                                .first()
                                .is_some_and(|a| a.eq_ignore_ascii_case("on")) =>
                        {
                            notes.push("autoindex on".into());
                            findings.push(Finding {
                                title: "Directory listing enabled".into(),
                                severity: Severity::Medium,
                                scope: format!("{srv} ({loc_display})"),
                                detail: "Directory listing enabled (autoindex on)".into(),
                            });
                        }
                        "add_header" => loc_has_add_header = true,
                        _ => {}
                    }
                }

                if ctx.parent_add_header && loc_has_add_header {
                    notes.push("overrides parent add_header".into());
                    findings.push(Finding {
                        title: "add_header overrides parent headers".into(),
                        severity: Severity::Info,
                        scope: format!("{srv} ({loc_display})"),
                        detail: "location add_header overrides all parent add_header directives"
                            .into(),
                    });
                }

                locations.push(LocationSummary {
                    location: loc_display,
                    server: srv,
                    target: crate::util::truncate_within(&targets.join("; "), 120),
                    notes,
                });

                // Recurse into any nested location blocks.
                let next_ctx = WalkContext {
                    parent_add_header: ctx.parent_add_header || loc_has_add_header,
                    server_tokens_off: local_tokens_off,
                    in_location: true,
                    ..ctx.clone()
                };
                let _ = walk_nodes(
                    children,
                    &next_ctx,
                    upstream_names,
                    servers,
                    locations,
                    upstreams,
                    top_directives,
                    findings,
                    any_unprotected_scope,
                );
            }
            (_, Some(children)) => {
                let _ = walk_nodes(
                    children,
                    ctx,
                    upstream_names,
                    servers,
                    locations,
                    upstreams,
                    top_directives,
                    findings,
                    any_unprotected_scope,
                );
            }
            (dir_name, None) => {
                if !ctx.has_http_or_server && !ctx.in_location {
                    if dir_name == "autoindex"
                        && node
                            .args
                            .first()
                            .is_some_and(|a| a.eq_ignore_ascii_case("on"))
                    {
                        findings.push(Finding {
                            title: "Directory listing enabled".into(),
                            severity: Severity::Medium,
                            scope: scope_label.to_owned(),
                            detail: "Directory listing enabled (autoindex on)".into(),
                        });
                    }
                    top_directives.push(Entry {
                        name: dir_name.to_owned(),
                        cells: vec![Cell::Text(node.args.join(" "))],
                    });
                }
            }
        }
    }
    (local_tokens_off, local_explicit_on)
}

fn collect_arg_values(children: &[Node], directive: &str) -> Vec<String> {
    children
        .iter()
        .filter(|n| n.children.is_none() && n.name == directive)
        .map(|n| n.args.join(" "))
        .collect()
}

fn parse_location_args(args: &[String]) -> (String, String) {
    match args {
        [single] => (String::new(), single.clone()),
        [mod_or_path, rest, ..] => {
            if matches!(mod_or_path.as_str(), "=" | "~" | "~*" | "^~") {
                (mod_or_path.clone(), rest.clone())
            } else {
                (String::new(), mod_or_path.clone())
            }
        }
        [] => (String::new(), String::new()),
    }
}

fn is_nonlocal_plaintext_http(url: &str, upstream_names: &BTreeSet<String>) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://") else {
        return false;
    };
    if rest.starts_with("unix:") {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let hostport = authority.rsplit_once('@').map_or(authority, |(_, hp)| hp);
    let host = if hostport.starts_with('[') {
        hostport
            .split(']')
            .next()
            .unwrap_or("")
            .trim_start_matches('[')
    } else {
        hostport.split(':').next().unwrap_or("")
    };
    !matches!(host, "127.0.0.1" | "localhost" | "::1") && !upstream_names.contains(host)
}
