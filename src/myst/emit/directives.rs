// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use crate::inline::escape;

use crate::myst::{LayoutStructure, parse::*};

use super::Output;

impl Output {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn emit_structured_directive(
        &mut self,
        kind: &str,
        argument: &str,
        body: &[Line<'_>],
        prefix: &str,
        depth: usize,
        line_offset: usize,
        last_offset: usize,
        end_offset: usize,
    ) -> bool {
        match kind {
            "requirement" => {
                let attrs = parse_requirement_attrs(argument, self.req_seq);
                self.req_seq += 1;
                let anchor =
                    crate::analysis::spec_extract::entity_anchor_id("requirement", &attrs.id);
                let level_slug: String = attrs
                    .level
                    .to_ascii_lowercase()
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect();
                let mut open_html = format!(
                    "<section class=\"sorane-requirement sorane-req-{level_slug}\" id=\"{}\" data-sorane-req-id=\"{}\" data-sorane-req-level=\"{}\"",
                    escape(&anchor),
                    escape(&attrs.id),
                    escape(&attrs.level),
                );
                if !attrs.basis.is_empty() {
                    let basis_csv = attrs.basis.join(", ");
                    open_html.push_str(&format!(
                        " data-sorane-req-basis=\"{}\"",
                        escape(&basis_csv)
                    ));
                }
                if let Some(ref since) = attrs.since {
                    open_html.push_str(&format!(" data-sorane-req-since=\"{}\"", escape(since)));
                }
                if let Some(ref dep) = attrs.deprecated {
                    open_html.push_str(&format!(" data-sorane-req-deprecated=\"{}\"", escape(dep)));
                }
                if let Some(ref rem) = attrs.removed {
                    open_html.push_str(&format!(" data-sorane-req-removed=\"{}\"", escape(rem)));
                }
                if let Some(ref comp) = attrs.component {
                    open_html.push_str(&format!(" data-sorane-req-component=\"{}\"", escape(comp)));
                }
                if let Some(ref prof) = attrs.profile {
                    open_html.push_str(&format!(" data-sorane-req-profile=\"{}\"", escape(prof)));
                }
                if !attrs.verify.is_empty() {
                    open_html.push_str(&format!(
                        " data-sorane-req-verify=\"{}\"",
                        escape(&attrs.verify.join(", "))
                    ));
                }
                open_html.push_str(">\n<header class=\"sorane-req-header\">");
                open_html.push_str(&format!(
                    "<span class=\"sorane-req-id\">{}</span> <span class=\"sorane-req-level\">{}</span>",
                    escape(&attrs.id),
                    escape(&attrs.level)
                ));
                if let Some(ref title) = attrs.title {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-req-title\">{}</span>",
                        escape(title)
                    ));
                }
                if let Some(ref comp) = attrs.component {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-req-chip sorane-req-component\">{}</span>",
                        escape(comp)
                    ));
                }
                if let Some(ref prof) = attrs.profile {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-req-chip sorane-req-profile\">profile: {}</span>",
                        escape(prof)
                    ));
                }
                if let Some(ref since) = attrs.since {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-req-chip sorane-req-since\">since {}</span>",
                        escape(since)
                    ));
                }
                if let Some(ref dep) = attrs.deprecated {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-req-chip sorane-req-deprecated\">deprecated {}</span>",
                        escape(dep)
                    ));
                }
                if let Some(ref rem) = attrs.removed {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-req-chip sorane-req-removed\">removed {}</span>",
                        escape(rem)
                    ));
                }
                if !attrs.basis.is_empty() {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-req-basis\">basis: {}</span>",
                        escape(&attrs.basis.join(", "))
                    ));
                }
                if !attrs.verify.is_empty() {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-req-verify\">verify: {}</span>",
                        escape(&attrs.verify.join(", "))
                    ));
                }
                if let Some(ref status) = attrs.status {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-req-meta\">{}</span>",
                        escape(status)
                    ));
                }
                open_html.push_str("</header>\n<div class=\"sorane-req-body\">\n");
                let plain_label = match attrs.title.as_deref() {
                    Some(t) if !t.trim().is_empty() => {
                        format!("[Requirement {} | {}] {}", attrs.id, attrs.level, t.trim())
                    }
                    _ => format!("[Requirement {} | {}]", attrs.id, attrs.level),
                };
                let mut body_src = String::new();
                for b_line in body {
                    body_src.push_str(b_line.text);
                }
                let mut req_attrs = BTreeMap::new();
                req_attrs.insert("sorane-req-id".to_owned(), escape(&attrs.id));
                req_attrs.insert("sorane-req-anchor".to_owned(), anchor);
                req_attrs.insert("sorane-req-level".to_owned(), escape(&attrs.level));
                if let Some(ref title) = attrs.title {
                    req_attrs.insert("sorane-req-title".to_owned(), title.clone());
                }
                if let Some(ref status) = attrs.status {
                    req_attrs.insert("sorane-req-status".to_owned(), status.clone());
                }
                if !attrs.basis.is_empty() {
                    req_attrs.insert(
                        "sorane-req-basis".to_owned(),
                        escape(&attrs.basis.join(", ")),
                    );
                }
                if let Some(ref comp) = attrs.component {
                    req_attrs.insert("sorane-req-component".to_owned(), escape(comp));
                }
                if let Some(ref prof) = attrs.profile {
                    req_attrs.insert("sorane-req-profile".to_owned(), escape(prof));
                }
                if let Some(ref since) = attrs.since {
                    req_attrs.insert("sorane-req-since".to_owned(), escape(since));
                }
                if let Some(ref dep) = attrs.deprecated {
                    req_attrs.insert("sorane-req-deprecated".to_owned(), escape(dep));
                }
                if let Some(ref rem) = attrs.removed {
                    req_attrs.insert("sorane-req-removed".to_owned(), escape(rem));
                }
                if !attrs.verify.is_empty() {
                    req_attrs.insert(
                        "sorane-req-verify".to_owned(),
                        escape(&attrs.verify.join(", ")),
                    );
                }
                self.requirements.push(crate::myst::ScannedRequirement {
                    id: attrs.id,
                    level: attrs.level,
                    basis: attrs.basis,
                    owner: attrs.owner,
                    status: attrs.status,
                    title: attrs.title,
                    since: attrs.since,
                    deprecated: attrs.deprecated,
                    removed: attrs.removed,
                    component: attrs.component,
                    profile: attrs.profile,
                    verify: attrs.verify,
                    body: body_src,
                    start: line_offset,
                    end: end_offset,
                });
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    open_html,
                    LayoutStructure::open_with("requirement", req_attrs),
                    Some(plain_label),
                );
                self.lines(body, prefix, depth + 1);
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    "</div>\n</section>\n".to_owned(),
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            "informative" | "normative" => {
                let is_informative = kind == "informative";
                let title = parse_bracket_or_plain_title(argument)
                    .map(str::trim)
                    .filter(|t| !t.is_empty());
                let badge = if is_informative {
                    "Non-Normative"
                } else {
                    "Normative"
                };
                let class = if is_informative {
                    "sorane-informative"
                } else {
                    "sorane-normative"
                };
                let mut open_html = format!(
                    "<section class=\"{class}\" data-sorane-normativity=\"{kind}\">\n<header class=\"sorane-normativity-header\"><span class=\"sorane-normativity-badge\">{badge}</span>"
                );
                if let Some(t) = title {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-normativity-title\">{}</span>",
                        escape(t)
                    ));
                } else if is_informative {
                    open_html.push_str(
                        " <span class=\"sorane-normativity-note\">This section is non-normative.</span>",
                    );
                }
                open_html.push_str("</header>\n<div class=\"sorane-normativity-body\">\n");
                let plain_label = match title {
                    Some(t) => format!("[{badge}] {t}"),
                    None => format!("[{badge}]"),
                };
                let static_kind = if is_informative {
                    "informative"
                } else {
                    "normative"
                };
                let mut norm_attrs = BTreeMap::new();
                norm_attrs.insert("normativity".to_owned(), static_kind.to_owned());
                if let Some(t) = title {
                    norm_attrs.insert("title".to_owned(), t.to_owned());
                }
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    open_html,
                    LayoutStructure::open_with(static_kind, norm_attrs),
                    Some(plain_label),
                );
                self.lines(body, prefix, depth + 1);
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    "</div>\n</section>\n".to_owned(),
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            "example" => {
                let attrs = parse_example_attrs(argument, self.example_seq);
                self.example_seq += 1;
                let anchor = if attrs.id.starts_with("ex:") {
                    attrs.id.clone()
                } else {
                    format!(
                        "ex:{}",
                        crate::analysis::spec_extract::sanitize_anchor_token(&attrs.id)
                    )
                };
                let mut open_html = format!(
                    "<section class=\"sorane-example\" id=\"{}\" data-sorane-example-id=\"{}\">\n<header class=\"sorane-example-header\"><span class=\"sorane-example-badge\">Example</span><span class=\"sorane-example-id\">{}</span>",
                    escape(&anchor),
                    escape(&attrs.id),
                    escape(&attrs.id),
                );
                if let Some(ref title) = attrs.title {
                    open_html.push_str(&format!(
                        "<span class=\"sorane-example-title\">{}</span>",
                        escape(title)
                    ));
                }
                open_html.push_str("</header>\n<div class=\"sorane-example-body\">\n");
                let plain_label = match attrs.title.as_deref() {
                    Some(t) => format!("[Example {}] {t}", attrs.id),
                    None => format!("[Example {}]", attrs.id),
                };
                let mut ex_attrs = BTreeMap::new();
                ex_attrs.insert("id".to_owned(), attrs.id.clone());
                ex_attrs.insert("anchor".to_owned(), anchor);
                if let Some(ref title) = attrs.title {
                    ex_attrs.insert("title".to_owned(), title.clone());
                }
                self.examples.push(crate::myst::ScannedExample {
                    id: attrs.id,
                    title: attrs.title,
                    start: line_offset,
                    end: end_offset,
                });
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    open_html,
                    LayoutStructure::open_with("example", ex_attrs),
                    Some(plain_label),
                );
                self.lines(body, prefix, depth + 1);
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    "</div>\n</section>\n".to_owned(),
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            "issue" => {
                let attrs = parse_issue_attrs(argument, self.issue_seq);
                self.issue_seq += 1;
                let anchor = crate::analysis::spec_extract::entity_anchor_id("issue", &attrs.id);
                let status_slug: String = attrs
                    .status
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
                    .collect();
                let mut open_html = format!(
                    "<section class=\"sorane-issue sorane-issue-{status_slug}\" id=\"{}\" data-sorane-issue-id=\"{}\" data-sorane-issue-status=\"{}\"",
                    escape(&anchor),
                    escape(&attrs.id),
                    escape(&attrs.status),
                );
                if let Some(ref owner) = attrs.owner {
                    open_html.push_str(&format!(" data-sorane-issue-owner=\"{}\"", escape(owner)));
                }
                open_html.push_str(">\n<header class=\"sorane-issue-header\">");
                open_html.push_str(&format!(
                    "<span class=\"sorane-issue-id\">{}</span> <span class=\"sorane-issue-status\">{}</span>",
                    escape(&attrs.id),
                    escape(&attrs.status),
                ));
                if let Some(ref title) = attrs.title {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-issue-title\">{}</span>",
                        escape(title)
                    ));
                }
                if let Some(ref owner) = attrs.owner {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-issue-owner\">owner: {}</span>",
                        escape(owner)
                    ));
                }
                open_html.push_str("</header>\n<div class=\"sorane-issue-body\">\n");
                let mut body_src = String::new();
                for b_line in body {
                    body_src.push_str(b_line.text);
                }
                let plain_label = match attrs.title.as_deref() {
                    Some(t) => format!("[Issue {} | {}] {t}", attrs.id, attrs.status),
                    None => format!("[Issue {} | {}]", attrs.id, attrs.status),
                };
                let mut issue_attrs = BTreeMap::new();
                issue_attrs.insert("id".to_owned(), attrs.id.clone());
                issue_attrs.insert("anchor".to_owned(), anchor);
                issue_attrs.insert("status".to_owned(), attrs.status.clone());
                if let Some(ref owner) = attrs.owner {
                    issue_attrs.insert("owner".to_owned(), owner.clone());
                }
                if let Some(ref title) = attrs.title {
                    issue_attrs.insert("title".to_owned(), title.clone());
                }
                self.issues.push(crate::myst::ScannedIssue {
                    id: attrs.id,
                    owner: attrs.owner,
                    status: attrs.status,
                    title: attrs.title,
                    body: body_src,
                    start: line_offset,
                    end: end_offset,
                });
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    open_html,
                    LayoutStructure::open_with("issue", issue_attrs),
                    Some(plain_label),
                );
                self.lines(body, prefix, depth + 1);
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    "</div>\n</section>\n".to_owned(),
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            "sidenote" => {
                let title = parse_bracket_or_plain_title(argument)
                    .map(str::trim)
                    .filter(|t| !t.is_empty());
                let mut open_html = String::from(
                    "<aside class=\"sorane-sidenote sorane-sidenote-block\" role=\"doc-footnote\">\n",
                );
                if let Some(t) = title {
                    open_html.push_str(&format!(
                        "<span class=\"sorane-sidenote-title\">{}</span> ",
                        escape(t)
                    ));
                }
                let plain_label = title.map(|t| format!("[Sidenote] {t}"));
                let mut sn_attrs = BTreeMap::new();
                if let Some(t) = title {
                    sn_attrs.insert("title".to_owned(), t.to_owned());
                }
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    open_html,
                    LayoutStructure::open_with("sidenote", sn_attrs),
                    plain_label,
                );
                self.lines(body, prefix, depth + 1);
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    "</aside>\n".to_owned(),
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            "algorithm" => {
                let attrs = parse_algorithm_attrs(argument, self.algo_seq);
                self.algo_seq += 1;
                let anchor = if attrs.id.starts_with("algo:") {
                    attrs.id.clone()
                } else {
                    format!(
                        "algo:{}",
                        crate::analysis::spec_extract::sanitize_anchor_token(&attrs.id)
                    )
                };
                let mut open_html = format!(
                    "<section class=\"sorane-algorithm\" id=\"{}\" data-sorane-algo-id=\"{}\">\n<header class=\"sorane-algo-header\"><span class=\"sorane-algo-badge\">Algorithm</span> <span class=\"sorane-algo-id\">{}</span>",
                    escape(&anchor),
                    escape(&attrs.id),
                    escape(&attrs.id),
                );
                if let Some(ref title) = attrs.title {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-algo-title\">{}</span>",
                        escape(title)
                    ));
                }
                open_html.push_str("</header>\n");
                if !attrs.inputs.is_empty()
                    || !attrs.outputs.is_empty()
                    || !attrs.invariants.is_empty()
                {
                    open_html.push_str("<dl class=\"sorane-algo-signature\">");
                    if !attrs.inputs.is_empty() {
                        open_html.push_str(&format!(
                            "<dt>Inputs</dt><dd>{}</dd>",
                            escape(&attrs.inputs.join(", "))
                        ));
                    }
                    if !attrs.outputs.is_empty() {
                        open_html.push_str(&format!(
                            "<dt>Outputs</dt><dd>{}</dd>",
                            escape(&attrs.outputs.join(", "))
                        ));
                    }
                    if !attrs.invariants.is_empty() {
                        open_html.push_str(&format!(
                            "<dt>Invariants</dt><dd>{}</dd>",
                            escape(&attrs.invariants.join("; "))
                        ));
                    }
                    open_html.push_str("</dl>\n");
                }
                open_html.push_str("<div class=\"sorane-algo-body\">\n");
                let mut body_src = String::new();
                for b_line in body {
                    body_src.push_str(b_line.text);
                }
                let plain_label = match attrs.title.as_deref() {
                    Some(t) => format!("[Algorithm {}] {t}", attrs.id),
                    None => format!("[Algorithm {}]", attrs.id),
                };
                let mut algo_attrs = BTreeMap::new();
                algo_attrs.insert("id".to_owned(), attrs.id.clone());
                algo_attrs.insert("anchor".to_owned(), anchor);
                if let Some(ref title) = attrs.title {
                    algo_attrs.insert("title".to_owned(), title.clone());
                }
                if !attrs.inputs.is_empty() {
                    algo_attrs.insert("inputs".to_owned(), attrs.inputs.join(", "));
                }
                if !attrs.outputs.is_empty() {
                    algo_attrs.insert("outputs".to_owned(), attrs.outputs.join(", "));
                }
                if !attrs.invariants.is_empty() {
                    algo_attrs.insert("invariants".to_owned(), attrs.invariants.join("; "));
                }
                self.algorithms.push(crate::myst::ScannedAlgorithm {
                    id: attrs.id,
                    title: attrs.title,
                    inputs: attrs.inputs,
                    outputs: attrs.outputs,
                    invariants: attrs.invariants,
                    body: body_src,
                    start: line_offset,
                    end: end_offset,
                });
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    open_html,
                    LayoutStructure::open_with("algorithm", algo_attrs),
                    Some(plain_label),
                );
                self.lines(body, prefix, depth + 1);
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    "</div>\n</section>\n".to_owned(),
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            "page" if let Some(page_name) = parse_page_name(argument) => {
                self.changed = true;
                if self.ai_mode {
                    self.lines(body, prefix, depth + 1);
                } else {
                    let role = match page_name.as_str() {
                        "colophon" => " role=\"doc-colophon\"",
                        "cover" => " role=\"doc-cover\"",
                        _ => "",
                    };
                    let mut page_attrs = BTreeMap::new();
                    page_attrs.insert("sorane-page".to_owned(), page_name.clone());
                    let open_html = format!(
                        "<div class=\"sorane-page sorane-page-{page_name}\" data-sorane-page=\"{page_name}\"{role}>\n"
                    );
                    self.push_layout_marker(
                        prefix,
                        line_offset,
                        open_html,
                        LayoutStructure::open_with("page", page_attrs),
                        None,
                    );
                    self.lines(body, prefix, depth + 1);
                    self.push_layout_marker(
                        prefix,
                        last_offset,
                        "</div>\n".to_owned(),
                        LayoutStructure::CloseContainer,
                        None,
                    );
                }
                true
            }
            "finding-summary" => {
                let title = parse_bracket_or_plain_title(argument)
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or("Finding Summary");
                let body_trimmed = body
                    .iter()
                    .map(|l| l.text.trim())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join(" ");
                let is_auto = body_trimmed.is_empty() || body_trimmed.eq_ignore_ascii_case("auto");
                self.changed = true;
                if is_auto && !self.findings.is_empty() {
                    let (html, plain) =
                        crate::analysis::security::render_finding_summary_table_html(
                            title,
                            &self.findings,
                        );
                    self.push_layout_marker(
                        prefix,
                        line_offset,
                        html,
                        LayoutStructure::LeafHtml,
                        Some(plain),
                    );
                } else {
                    let has_body = !body_trimmed.is_empty();
                    let open_html = format!(
                        "<section class=\"sorane-finding-summary\" data-sorane-block=\"finding-summary\">\n<header class=\"sorane-security-header\">{}</header>\n<div class=\"sorane-security-body\">\n",
                        escape(title)
                    );
                    self.push_layout_marker(
                        prefix,
                        line_offset,
                        open_html,
                        LayoutStructure::open("finding-summary"),
                        Some(format!("[Finding Summary] {title}")),
                    );
                    if has_body {
                        self.lines(body, prefix, depth + 1);
                    } else {
                        self.push_layout_marker(
                            prefix,
                            line_offset,
                            "<p class=\"sorane-finding-summary-empty\">No findings recorded.</p>\n"
                                .to_owned(),
                            LayoutStructure::LeafHtml,
                            Some("No findings recorded.".to_owned()),
                        );
                    }
                    self.push_layout_marker(
                        prefix,
                        last_offset,
                        "</div>\n</section>\n".to_owned(),
                        LayoutStructure::CloseContainer,
                        None,
                    );
                }
                true
            }
            "ioc" => {
                let title = parse_bracket_or_plain_title(argument)
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or("Indicators of Compromise (IoC)");
                self.changed = true;
                if let Some(rows) = parse_ioc_rows(body) {
                    let mut html = format!(
                        "<section class=\"sorane-ioc\" data-sorane-block=\"ioc\">\n<header class=\"sorane-security-header\">{}</header>\n<table class=\"sorane-ioc-table\"><thead><tr><th>Field</th><th>Value</th></tr></thead><tbody>\n",
                        escape(title)
                    );
                    let mut plain_lines = vec![format!("[IoC] {title}")];
                    for (key, value) in rows {
                        let defanged = crate::analysis::security::defang_ioc(value);
                        html.push_str(&format!(
                            "<tr><td>{}</td><td><code>{}</code></td></tr>\n",
                            escape(key),
                            escape(&defanged)
                        ));
                        plain_lines.push(format!("- {key}: {defanged}"));
                    }
                    html.push_str("</tbody></table>\n</section>\n");
                    self.push_layout_marker(
                        prefix,
                        line_offset,
                        html,
                        LayoutStructure::LeafHtml,
                        Some(plain_lines.join("\n")),
                    );
                } else {
                    let open_html = format!(
                        "<section class=\"sorane-ioc\" data-sorane-block=\"ioc\">\n<header class=\"sorane-security-header\">{}</header>\n<div class=\"sorane-security-body\">\n",
                        escape(title)
                    );
                    self.push_layout_marker(
                        prefix,
                        line_offset,
                        open_html,
                        LayoutStructure::open("ioc"),
                        Some(format!("[IoC] {title}")),
                    );
                    self.lines(body, prefix, depth + 1);
                    self.push_layout_marker(
                        prefix,
                        last_offset,
                        "</div>\n</section>\n".to_owned(),
                        LayoutStructure::CloseContainer,
                        None,
                    );
                }
                true
            }
            "timeline" => {
                let title = parse_bracket_or_plain_title(argument)
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or("Timeline");
                self.changed = true;
                if let Some(entries) = parse_timeline_entries(body) {
                    let mut html = format!(
                        "<section class=\"sorane-timeline\" data-sorane-block=\"timeline\">\n<header class=\"sorane-security-header\">{}</header>\n<ol class=\"sorane-timeline-list\">\n",
                        escape(title)
                    );
                    let mut plain_lines = vec![format!("[Timeline] {title}")];
                    for (when, event) in entries {
                        html.push_str(&format!(
                                    "<li class=\"sorane-timeline-item\"><time class=\"sorane-timeline-time\">{}</time> <span class=\"sorane-timeline-event\">{}</span></li>\n",
                                    escape(when),
                                    escape(event)
                                ));
                        plain_lines.push(format!("- {when}: {event}"));
                    }
                    html.push_str("</ol>\n</section>\n");
                    self.push_layout_marker(
                        prefix,
                        line_offset,
                        html,
                        LayoutStructure::LeafHtml,
                        Some(plain_lines.join("\n")),
                    );
                } else {
                    let open_html = format!(
                        "<section class=\"sorane-timeline\" data-sorane-block=\"timeline\">\n<header class=\"sorane-security-header\">{}</header>\n<div class=\"sorane-security-body\">\n",
                        escape(title)
                    );
                    self.push_layout_marker(
                        prefix,
                        line_offset,
                        open_html,
                        LayoutStructure::open("timeline"),
                        Some(format!("[Timeline] {title}")),
                    );
                    self.lines(body, prefix, depth + 1);
                    self.push_layout_marker(
                        prefix,
                        last_offset,
                        "</div>\n</section>\n".to_owned(),
                        LayoutStructure::CloseContainer,
                        None,
                    );
                }
                true
            }
            "theorem" | "lemma" | "proposition" | "corollary" => {
                let attrs = parse_example_attrs(argument, self.theorem_seq);
                self.theorem_seq += 1;
                let (static_kind, prefix_key, badge_en) = match kind {
                    "lemma" => ("lemma", "lem", "Lemma"),
                    "proposition" => ("proposition", "prop", "Proposition"),
                    "corollary" => ("corollary", "cor", "Corollary"),
                    _ => ("theorem", "thm", "Theorem"),
                };
                let anchor = if attrs.id.starts_with(&format!("{prefix_key}:")) {
                    attrs.id.clone()
                } else {
                    format!(
                        "{prefix_key}:{}",
                        crate::analysis::spec_extract::sanitize_anchor_token(&attrs.id)
                    )
                };
                let mut open_html = format!(
                    "<section class=\"sorane-theorem sorane-{static_kind}\" id=\"{}\" data-sorane-theorem-kind=\"{static_kind}\" data-sorane-theorem-id=\"{}\">\n<header class=\"sorane-theorem-header\"><span class=\"sorane-theorem-badge\">{badge_en}</span><span class=\"sorane-theorem-id\">{}</span>",
                    escape(&anchor),
                    escape(&attrs.id),
                    escape(&attrs.id),
                );
                if let Some(ref title) = attrs.title {
                    open_html.push_str(&format!(
                        " <span class=\"sorane-theorem-title\">{}</span>",
                        escape(title)
                    ));
                }
                open_html.push_str("</header>\n<div class=\"sorane-theorem-body\">\n");
                let plain_label = match attrs.title.as_deref() {
                    Some(t) => format!("[{badge_en} {}] {t}", attrs.id),
                    None => format!("[{badge_en} {}]", attrs.id),
                };
                let mut thm_attrs = BTreeMap::new();
                thm_attrs.insert("kind".to_owned(), static_kind.to_owned());
                thm_attrs.insert("id".to_owned(), attrs.id.clone());
                thm_attrs.insert("anchor".to_owned(), anchor);
                if let Some(ref title) = attrs.title {
                    thm_attrs.insert("title".to_owned(), title.clone());
                }
                self.theorems.push(crate::myst::ScannedTheorem {
                    kind: static_kind,
                    id: attrs.id,
                    title: attrs.title,
                    start: line_offset,
                    end: end_offset,
                });
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    open_html,
                    LayoutStructure::open_with(static_kind, thm_attrs),
                    Some(plain_label),
                );
                self.lines(body, prefix, depth + 1);
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    "</div>\n</section>\n".to_owned(),
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            "proof" => {
                let title = parse_bracket_or_plain_title(argument)
                    .map(str::trim)
                    .filter(|t| !t.is_empty());
                let label = title.unwrap_or("Proof");
                let open_html = format!(
                    "<section class=\"sorane-proof\" data-sorane-block=\"proof\">\n<header class=\"sorane-proof-header\">{}</header>\n<div class=\"sorane-proof-body\">\n",
                    escape(label)
                );
                let mut proof_attrs = BTreeMap::new();
                if let Some(t) = title {
                    proof_attrs.insert("title".to_owned(), t.to_owned());
                }
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    open_html,
                    LayoutStructure::open_with("proof", proof_attrs),
                    Some(format!("[{label}]")),
                );
                self.lines(body, prefix, depth + 1);
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    "<span class=\"sorane-qed\" aria-hidden=\"true\">□</span>\n</div>\n</section>\n"
                        .to_owned(),
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            "epigraph" => {
                let author = parse_bracket_or_plain_title(argument)
                    .map(str::trim)
                    .filter(|t| !t.is_empty());
                let mut epi_attrs = BTreeMap::new();
                if let Some(a) = author {
                    epi_attrs.insert("author".to_owned(), a.to_owned());
                }
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    "<figure class=\"sorane-epigraph\">\n<blockquote>\n".to_owned(),
                    LayoutStructure::open_with("epigraph", epi_attrs),
                    author.map(|a| format!("[Epigraph — {a}]")),
                );
                self.lines(body, prefix, depth + 1);
                let close_html = match author {
                    Some(a) => format!(
                        "</blockquote>\n<figcaption>— {}</figcaption>\n</figure>\n",
                        escape(a)
                    ),
                    None => "</blockquote>\n</figure>\n".to_owned(),
                };
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    close_html,
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            "frontmatter" | "mainmatter" | "appendix" | "backmatter" => {
                let (matter, bit) = match kind {
                    "frontmatter" => ("front", 1u8),
                    "mainmatter" => ("main", 2u8),
                    "appendix" => ("appendix", 4u8),
                    _ => ("back", 8u8),
                };
                let is_first = (self.seen_matters & bit) == 0;
                self.seen_matters |= bit;
                let start_attr = if is_first {
                    format!(" data-matter-start=\"{matter}\"")
                } else {
                    String::new()
                };
                let open_html = format!(
                    "<section class=\"sorane-matter sorane-matter-{matter}\" data-matter=\"{matter}\"{start_attr}>\n"
                );
                let mut matter_attrs = BTreeMap::new();
                matter_attrs.insert("matter".to_owned(), matter.to_owned());
                if is_first {
                    matter_attrs.insert("matter_start".to_owned(), matter.to_owned());
                }
                self.changed = true;
                self.push_layout_marker(
                    prefix,
                    line_offset,
                    open_html,
                    LayoutStructure::open_with("matter", matter_attrs),
                    None,
                );
                self.lines(body, prefix, depth + 1);
                self.push_layout_marker(
                    prefix,
                    last_offset,
                    "</section>\n".to_owned(),
                    LayoutStructure::CloseContainer,
                    None,
                );
                true
            }
            _ => false,
        }
    }
}

fn parse_ioc_rows<'a>(body: &'a [Line<'a>]) -> Option<Vec<(&'a str, &'a str)>> {
    let mut rows = Vec::new();
    for line in body {
        let trimmed = line.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (key, val) = trimmed.split_once(':')?;
        let key = key.trim();
        let val = val.trim();
        if key.is_empty()
            || val.is_empty()
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.- ".contains(&b))
        {
            return None;
        }
        rows.push((key, val));
    }
    (!rows.is_empty()).then_some(rows)
}

fn parse_timeline_entries<'a>(body: &'a [Line<'a>]) -> Option<Vec<(&'a str, &'a str)>> {
    let mut entries = Vec::new();
    for line in body {
        let trimmed = line.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        let item = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))?;
        let (when, event) = item
            .split_once(": ")
            .or_else(|| item.split_once(" — "))
            .or_else(|| item.split_once(" - "))?;
        let when = when.trim();
        let event = event.trim();
        if when.is_empty() || event.is_empty() {
            return None;
        }
        entries.push((when, event));
    }
    if entries.is_empty() {
        return None;
    }
    let keys: Option<Vec<i128>> = entries
        .iter()
        .map(|(when, _)| crate::analysis::security::parse_iso_timestamp_sort_key(when))
        .collect();
    if let Some(keys) = keys {
        let mut keyed: Vec<(i128, (&str, &str))> = keys.into_iter().zip(entries).collect();
        keyed.sort_by_key(|(k, _)| *k);
        entries = keyed.into_iter().map(|(_, pair)| pair).collect();
    }
    Some(entries)
}
