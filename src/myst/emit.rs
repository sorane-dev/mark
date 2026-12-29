// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::inline::escape;

use super::{
    FIGURE, LayoutMarker, LayoutMarkerKind, LayoutStructure, MATH,
    deflist::{DefListProbe, probe_definition_list},
    image_url,
    parse::*,
};

#[derive(Default)]
pub(super) struct Output {
    pub(super) text: String,
    pub(super) offsets: Vec<(usize, usize, bool)>,
    pub(super) generated_fences: HashSet<usize>,
    pub(super) layout_markers: HashMap<usize, LayoutMarker>,
    pub(super) tab_group_seq: usize,
    pub(super) req_seq: usize,
    pub(super) issue_seq: usize,
    pub(super) algo_seq: usize,
    pub(super) example_seq: usize,
    pub(super) section_seq: usize,
    pub(super) requirements: Vec<super::ScannedRequirement>,
    pub(super) issues: Vec<super::ScannedIssue>,
    pub(super) algorithms: Vec<super::ScannedAlgorithm>,
    pub(super) examples: Vec<super::ScannedExample>,
    pub(super) findings: Vec<crate::analysis::security::FindingSummaryRow>,
    pub(super) has_def_marker: bool,
    pub(super) ai_mode: bool,
    pub(super) changed: bool,
}

impl Output {
    fn push(&mut self, value: &str, offset: usize, source: bool) {
        if !value.is_empty() {
            self.offsets.push((self.text.len(), offset, source));
            self.text.push_str(value);
        }
    }

    fn ensure_marker_newline(&mut self, prefix: &str, offset: usize) {
        if !self.text.is_empty() && !self.text.ends_with('\n') {
            self.push("\n", offset, false);
        }
        self.push(&format!("{prefix}\n{prefix}"), offset, false);
    }

    fn push_layout_marker(
        &mut self,
        prefix: &str,
        offset: usize,
        html: String,
        structure: LayoutStructure,
        plain_label: Option<String>,
    ) {
        self.ensure_marker_newline(prefix, offset);
        let pos = self.text.len();
        self.layout_markers.insert(
            pos,
            LayoutMarker {
                kind: LayoutMarkerKind::Html { html, structure },
                plain_label,
            },
        );
        self.push("<!--sorane-layout-->\n", offset, false);
        self.push(&format!("{prefix}\n"), offset, false);
    }

    fn push_dt_marker(&mut self, prefix: &str, offset: usize) {
        self.ensure_marker_newline(prefix, offset);
        let pos = self.text.len();
        self.layout_markers.insert(
            pos,
            LayoutMarker {
                kind: LayoutMarkerKind::DtNextParagraph,
                plain_label: None,
            },
        );
        self.push("<!--sorane-layout-->\n", offset, false);
    }

    pub(super) fn lines(&mut self, mut lines: &[Line<'_>], prefix: &str, depth: usize) {
        while let Some((line, rest)) = lines.split_first() {
            let Some(open) = line.marker() else {
                if self.has_def_marker && depth < 8 {
                    match probe_definition_list(lines) {
                        DefListProbe::Matched(groups, consumed) => {
                            self.changed = true;
                            self.push_layout_marker(
                                prefix,
                                line.offset,
                                "<dl class=\"sorane-dl\">\n".to_owned(),
                                LayoutStructure::OpenDefList,
                                None,
                            );
                            for group in groups {
                                for term in group.terms {
                                    self.push_dt_marker(prefix, term.offset);
                                    self.push(prefix, term.offset, false);
                                    self.push(term.text, term.offset, true);
                                    if !term.text.ends_with('\n') {
                                        self.push("\n", term.offset, false);
                                    }
                                    self.push(&format!("{prefix}\n"), term.offset, false);
                                }
                                for dd_lines in group.defs {
                                    let dd_start =
                                        dd_lines.first().map_or(line.offset, |l| l.offset);
                                    let dd_end = dd_lines.last().map_or(dd_start, |l| l.offset);
                                    self.push_layout_marker(
                                        prefix,
                                        dd_start,
                                        "<dd>\n".to_owned(),
                                        LayoutStructure::OpenDefEntry,
                                        None,
                                    );
                                    self.lines(&dd_lines, prefix, depth + 1);
                                    self.push_layout_marker(
                                        prefix,
                                        dd_end,
                                        "</dd>\n".to_owned(),
                                        LayoutStructure::CloseDefEntry,
                                        None,
                                    );
                                }
                            }
                            self.push_layout_marker(
                                prefix,
                                line.offset,
                                "</dl>\n".to_owned(),
                                LayoutStructure::CloseDefList,
                                None,
                            );
                            lines = &lines[consumed..];
                            continue;
                        }
                        DefListProbe::NoMatch(skip) => {
                            for plain in &lines[..skip] {
                                self.push(prefix, plain.offset, false);
                                self.push(plain.text, plain.offset, true);
                            }
                            lines = &lines[skip..];
                            continue;
                        }
                    }
                }
                self.push(prefix, line.offset, false);
                self.push(line.text, line.offset, true);
                lines = rest;
                continue;
            };
            let parsed = directive(&open);
            if open.marker == b':'
                && let Some(pb_variant) = parse_pagebreak(open.info)
            {
                self.changed = true;
                if !self.ai_mode {
                    let class = match pb_variant {
                        PageBreakVariant::Auto => "sorane-pagebreak",
                        PageBreakVariant::Right => "sorane-pagebreak sorane-pagebreak-right",
                        PageBreakVariant::Left => "sorane-pagebreak sorane-pagebreak-left",
                    };
                    self.push_layout_marker(
                        prefix,
                        line.offset,
                        format!("<hr class=\"{class}\" aria-hidden=\"true\">\n"),
                        LayoutStructure::LeafHtml,
                        None,
                    );
                }
                lines = rest;
                continue;
            }
            if open.marker == b':' && is_columnbreak(open.info) {
                self.changed = true;
                if !self.ai_mode {
                    self.push_layout_marker(
                        prefix,
                        line.offset,
                        "<hr class=\"sorane-columnbreak\" aria-hidden=\"true\">\n".to_owned(),
                        LayoutStructure::LeafHtml,
                        None,
                    );
                }
                lines = rest;
                continue;
            }
            if open.marker == b':'
                && let Some(title_opt) = parse_index_directive(open.info)
            {
                self.changed = true;
                let title_encoded = title_opt
                    .as_deref()
                    .map(|t| escape(&t.replace("-->", "")))
                    .unwrap_or_default();
                let placeholder = format!("<!--sorane-auto-list:index:{title_encoded}-->\n");
                let plain = Some(match title_opt {
                    Some(t) => format!("[Index] {t}"),
                    None => "[Index]".to_owned(),
                });
                self.push_layout_marker(
                    prefix,
                    line.offset,
                    placeholder,
                    LayoutStructure::LeafHtml,
                    plain,
                );
                lines = rest;
                continue;
            }
            if open.marker == b':'
                && let Some((list_kind, title_opt)) = parse_auto_list_directive(open.info)
            {
                self.changed = true;
                let title_encoded = title_opt
                    .as_deref()
                    .map(|t| escape(&t.replace("-->", "")))
                    .unwrap_or_default();
                let placeholder = format!(
                    "<!--sorane-auto-list:{}:{title_encoded}-->\n",
                    list_kind.key()
                );
                let plain = Some(match title_opt {
                    Some(t) => format!("[List of {}] {t}", list_kind.key()),
                    None => format!("[List of {}]", list_kind.key()),
                });
                self.push_layout_marker(
                    prefix,
                    line.offset,
                    placeholder,
                    LayoutStructure::LeafHtml,
                    plain,
                );
                lines = rest;
                continue;
            }
            if open.marker == b':'
                && let Some(sec_dir) = parse_section_directive(open.info)
            {
                match sec_dir {
                    SectionDirective::End => {
                        self.changed = true;
                        lines = rest;
                        continue;
                    }
                    SectionDirective::Start(attrs) if depth < 8 => {
                        let (body, consumed) = find_section_end(rest, &open);
                        self.changed = true;
                        if self.ai_mode {
                            self.lines(body, prefix, depth + 1);
                        } else {
                            self.section_seq += 1;
                            let seq = self.section_seq;
                            let mut class_attr = format!("sorane-section sorane-section-{seq}");
                            if let Some(brk) = attrs.break_kind {
                                class_attr
                                    .push_str(&format!(" sorane-section-break-{}", brk.as_str()));
                            }
                            let mut sec_attrs = BTreeMap::new();
                            sec_attrs
                                .insert("sorane-section".to_owned(), format!("sorane-sec-{seq}"));
                            let mut open_html = format!(
                                "<section class=\"{class_attr}\" data-sorane-section=\"sorane-sec-{seq}\""
                            );
                            if let Some(brk) = attrs.break_kind {
                                sec_attrs
                                    .insert("section-break".to_owned(), brk.as_str().to_owned());
                                open_html
                                    .push_str(&format!(" data-section-break=\"{}\"", brk.as_str()));
                            }
                            if let Some(ref size) = attrs.size {
                                let esc = escape(size);
                                sec_attrs.insert("section-size".to_owned(), esc.clone());
                                open_html.push_str(&format!(" data-section-size=\"{esc}\""));
                            }
                            if let Some(orient) = attrs.orientation {
                                sec_attrs
                                    .insert("section-orientation".to_owned(), orient.to_owned());
                                open_html
                                    .push_str(&format!(" data-section-orientation=\"{orient}\""));
                            }
                            if let Some(ref margin) = attrs.margin {
                                let esc = escape(margin);
                                sec_attrs.insert("section-margin".to_owned(), esc.clone());
                                open_html.push_str(&format!(" data-section-margin=\"{esc}\""));
                            }
                            if let Some(cols) = attrs.columns {
                                sec_attrs.insert("section-columns".to_owned(), cols.to_string());
                                open_html.push_str(&format!(" data-section-columns=\"{cols}\""));
                            }
                            if attrs.column_separator {
                                sec_attrs.insert(
                                    "section-column-separator".to_owned(),
                                    "true".to_owned(),
                                );
                                open_html.push_str(" data-section-column-separator=\"true\"");
                            }
                            if let Some(pn) = attrs.page_number {
                                sec_attrs.insert("section-page-number".to_owned(), pn.to_string());
                                open_html.push_str(&format!(" data-section-page-number=\"{pn}\""));
                            }
                            if let Some(ref header) = attrs.header {
                                let esc = escape(header);
                                sec_attrs.insert("section-header".to_owned(), esc.clone());
                                open_html.push_str(&format!(" data-section-header=\"{esc}\""));
                            }
                            if let Some(ref footer) = attrs.footer {
                                let esc = escape(footer);
                                sec_attrs.insert("section-footer".to_owned(), esc.clone());
                                open_html.push_str(&format!(" data-section-footer=\"{esc}\""));
                            }
                            open_html.push_str(">\n");
                            self.push_layout_marker(
                                prefix,
                                line.offset,
                                open_html,
                                LayoutStructure::open_with("section", sec_attrs),
                                None,
                            );
                            self.lines(body, prefix, depth + 1);
                            let close_offset = body.last().map_or(line.offset, |l| l.offset);
                            self.push_layout_marker(
                                prefix,
                                close_offset,
                                "</section>\n".to_owned(),
                                LayoutStructure::CloseContainer,
                                None,
                            );
                        }
                        lines = &rest[consumed..];
                        continue;
                    }
                    SectionDirective::Start(_) => {}
                }
            }
            if open.marker == b':' && parsed.is_none() {
                self.push(prefix, line.offset, false);
                self.push(line.text, line.offset, true);
                lines = rest;
                continue;
            }
            let close = closing(rest, &open);
            let block_len = close.map_or(rest.len(), |end| end + 1);
            if let Some((kind, argument)) = parsed
                && let Some(end) = close
                && depth < 8
            {
                let body = &rest[..end];
                let last = rest[end].offset;
                match kind {
                    "note" | "tip" | "important" | "warning" | "caution" | "hint" | "attention"
                    | "details" => {
                        self.changed = true;
                        let fold = if kind == "details" { "-" } else { "" };
                        let in_header = open.info.starts_with('{') || kind == "details";
                        let header = if in_header { argument } else { "" };
                        self.push(
                            &format!(
                                "{prefix}\n{prefix}> [!{}]{fold} {header}\n{prefix}>\n",
                                kind.to_ascii_uppercase()
                            ),
                            line.offset,
                            false,
                        );
                        // Docs shows the alert kind followed by the optional
                        // bold title, which can itself contain inline Markdown.
                        if !in_header && !argument.is_empty() {
                            self.push(&format!("{prefix}> **"), line.offset, false);
                            self.push(
                                argument,
                                line.offset + line.text.rfind(argument).unwrap_or(0),
                                true,
                            );
                            self.push("**\n", line.offset, false);
                        }
                        self.lines(body, &format!("{prefix}> "), depth + 1);
                        self.push(&format!("{prefix}\n"), last, false);
                        lines = &rest[block_len..];
                        continue;
                    }
                    "tabs" => {
                        if let Some(raw_tabs) = parse_colon_children(body, "tab") {
                            let mut parsed_tabs = Vec::with_capacity(raw_tabs.len());
                            let mut valid = true;
                            for (idx, (tail, tab_body)) in raw_tabs.into_iter().enumerate() {
                                let Some((raw_label, active)) = parse_tab_header(tail) else {
                                    valid = false;
                                    break;
                                };
                                let label = if raw_label.is_empty() {
                                    format!("Tab {}", idx + 1)
                                } else {
                                    raw_label
                                };
                                parsed_tabs.push((label, active, tab_body));
                            }
                            if valid {
                                self.changed = true;
                                let active_idx = parsed_tabs
                                    .iter()
                                    .position(|(_, active, _)| *active)
                                    .unwrap_or(0);
                                let mut hash = 0x811c_9dc5_u32;
                                let mut feed = |bytes: &[u8]| {
                                    for &b in bytes {
                                        hash ^= u32::from(b);
                                        hash = hash.wrapping_mul(0x0100_0193);
                                    }
                                };
                                feed(&parsed_tabs.len().to_le_bytes());
                                for (label, _, _) in &parsed_tabs {
                                    feed(label.as_bytes());
                                    feed(&[0xff]);
                                }
                                self.tab_group_seq += 1;
                                let group =
                                    format!("sorane-tabs-{}-{hash:08x}", self.tab_group_seq);
                                self.push_layout_marker(
                                    prefix,
                                    line.offset,
                                    "<div class=\"sorane-tabs\">\n".to_owned(),
                                    LayoutStructure::open("tabs"),
                                    None,
                                );
                                for (idx, (label, _, tab_body)) in
                                    parsed_tabs.into_iter().enumerate()
                                {
                                    let checked = if idx == active_idx { " checked" } else { "" };
                                    let esc_label = escape(&label);
                                    let open_html = format!(
                                        "<input class=\"sorane-tab-input\" type=\"radio\" name=\"{group}\" id=\"{group}-{idx}\"{checked}>\n<label class=\"sorane-tab-label\" for=\"{group}-{idx}\">{esc_label}</label>\n<div class=\"sorane-tab-panel\">\n<p class=\"sorane-tab-print-title\" aria-hidden=\"true\">{esc_label}</p>\n"
                                    );
                                    self.push_layout_marker(
                                        prefix,
                                        line.offset,
                                        open_html,
                                        LayoutStructure::open("tab-panel"),
                                        Some(label),
                                    );
                                    self.lines(tab_body, prefix, depth + 1);
                                    self.push_layout_marker(
                                        prefix,
                                        last,
                                        "</div>\n".to_owned(),
                                        LayoutStructure::CloseContainer,
                                        None,
                                    );
                                }
                                self.push_layout_marker(
                                    prefix,
                                    last,
                                    "</div>\n".to_owned(),
                                    LayoutStructure::CloseContainer,
                                    None,
                                );
                                lines = &rest[block_len..];
                                continue;
                            }
                        }
                    }
                    "steps" => {
                        self.changed = true;
                        let (open_html, plain_label) = if argument.is_empty() {
                            ("<div class=\"sorane-steps\">\n".to_owned(), None)
                        } else {
                            (
                                format!(
                                    "<div class=\"sorane-steps\">\n<p class=\"sorane-steps-title\">{}</p>\n",
                                    escape(argument)
                                ),
                                Some(argument.to_owned()),
                            )
                        };
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            open_html,
                            LayoutStructure::open("steps"),
                            plain_label,
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            "</div>\n".to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
                        lines = &rest[block_len..];
                        continue;
                    }
                    "columns" => {
                        if let Some((explicit_cols, ratio, align)) = parse_columns_attrs(argument) {
                            let columns = parse_colon_children(body, "column")
                                .filter(|children| children.iter().all(|(tail, _)| tail.is_empty()))
                                .map(|children| {
                                    children.into_iter().map(|(_, col)| col).collect::<Vec<_>>()
                                })
                                .or_else(|| split_columnbreaks(body));
                            if let Some(columns) = columns {
                                self.changed = true;
                                let count =
                                    explicit_cols.unwrap_or_else(|| columns.len().clamp(2, 4));
                                let ratio_attr = ratio
                                    .map_or_else(String::new, |r| format!(" data-ratio=\"{r}\""));
                                let align_attr = align
                                    .map_or_else(String::new, |a| format!(" data-align=\"{a}\""));
                                let mut col_attrs = BTreeMap::new();
                                col_attrs.insert("columns".to_owned(), count.to_string());
                                if let Some(r) = ratio {
                                    col_attrs.insert("ratio".to_owned(), r.to_owned());
                                }
                                if let Some(a) = align {
                                    col_attrs.insert("align".to_owned(), a.to_owned());
                                }
                                self.push_layout_marker(
                                    prefix,
                                    line.offset,
                                    format!(
                                        "<div class=\"sorane-columns\" data-columns=\"{count}\"{ratio_attr}{align_attr}>\n"
                                    ),
                                    LayoutStructure::open_with("columns", col_attrs),
                                    None,
                                );
                                for col_body in columns {
                                    self.push_layout_marker(
                                        prefix,
                                        line.offset,
                                        "<div class=\"sorane-column\">\n".to_owned(),
                                        LayoutStructure::open("column"),
                                        None,
                                    );
                                    self.lines(col_body, prefix, depth + 1);
                                    self.push_layout_marker(
                                        prefix,
                                        last,
                                        "</div>\n".to_owned(),
                                        LayoutStructure::CloseContainer,
                                        None,
                                    );
                                }
                                self.push_layout_marker(
                                    prefix,
                                    last,
                                    "</div>\n".to_owned(),
                                    LayoutStructure::CloseContainer,
                                    None,
                                );
                                lines = &rest[block_len..];
                                continue;
                            }
                        }
                    }
                    "cards" => {
                        if let Some(explicit_cols) = parse_cards_attrs(argument)
                            && let Some(raw_cards) = parse_colon_children(body, "card")
                        {
                            let mut parsed_cards = Vec::with_capacity(raw_cards.len());
                            let mut valid = true;
                            for (tail, card_body) in raw_cards {
                                let Some(title) = parse_bracket_or_plain_title(tail) else {
                                    valid = false;
                                    break;
                                };
                                parsed_cards.push((title, card_body));
                            }
                            if valid {
                                self.changed = true;
                                let cols_attr = explicit_cols
                                    .map_or_else(String::new, |n| format!(" data-columns=\"{n}\""));
                                let mut cards_attrs = BTreeMap::new();
                                if let Some(n) = explicit_cols {
                                    cards_attrs.insert("columns".to_owned(), n.to_string());
                                }
                                self.push_layout_marker(
                                    prefix,
                                    line.offset,
                                    format!("<div class=\"sorane-cards\"{cols_attr}>\n"),
                                    LayoutStructure::open_with("cards", cards_attrs),
                                    None,
                                );
                                for (title, card_body) in parsed_cards {
                                    let (open_html, plain_label) = if title.is_empty() {
                                        ("<article class=\"sorane-card\">\n".to_owned(), None)
                                    } else {
                                        (
                                            format!(
                                                "<article class=\"sorane-card\">\n<p class=\"sorane-card-title\">{}</p>\n",
                                                escape(title)
                                            ),
                                            Some(title.to_owned()),
                                        )
                                    };
                                    self.push_layout_marker(
                                        prefix,
                                        line.offset,
                                        open_html,
                                        LayoutStructure::open("card"),
                                        plain_label,
                                    );
                                    self.lines(card_body, prefix, depth + 1);
                                    self.push_layout_marker(
                                        prefix,
                                        last,
                                        "</article>\n".to_owned(),
                                        LayoutStructure::CloseContainer,
                                        None,
                                    );
                                }
                                self.push_layout_marker(
                                    prefix,
                                    last,
                                    "</div>\n".to_owned(),
                                    LayoutStructure::CloseContainer,
                                    None,
                                );
                                lines = &rest[block_len..];
                                continue;
                            }
                        }
                    }
                    "lead" => {
                        self.changed = true;
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            "<div class=\"sorane-lead\">\n".to_owned(),
                            LayoutStructure::open("lead"),
                            None,
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            "</div>\n".to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
                        lines = &rest[block_len..];
                        continue;
                    }
                    "center" => {
                        self.changed = true;
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            "<div class=\"sorane-align sorane-align-center\">\n".to_owned(),
                            LayoutStructure::open("align"),
                            None,
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            "</div>\n".to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
                        lines = &rest[block_len..];
                        continue;
                    }
                    "align" => {
                        let align = match argument.to_ascii_lowercase().as_str() {
                            "left" => Some("left"),
                            "center" => Some("center"),
                            "right" => Some("right"),
                            _ => None,
                        };
                        if let Some(align) = align {
                            self.changed = true;
                            self.push_layout_marker(
                                prefix,
                                line.offset,
                                format!("<div class=\"sorane-align sorane-align-{align}\">\n"),
                                LayoutStructure::open("align"),
                                None,
                            );
                            self.lines(body, prefix, depth + 1);
                            self.push_layout_marker(
                                prefix,
                                last,
                                "</div>\n".to_owned(),
                                LayoutStructure::CloseContainer,
                                None,
                            );
                            lines = &rest[block_len..];
                            continue;
                        }
                    }
                    "figure" | "math"
                        if (kind == "figure" && image_url(argument))
                            || (kind == "math" && argument.is_empty()) =>
                    {
                        self.changed = true;
                        if self.ai_mode {
                            if kind == "math" {
                                let mut body_slice = body;
                                while let Some((first, rest_lines)) = body_slice.split_first() {
                                    let t = first.text.trim();
                                    if let Some(after) = t.strip_prefix(':')
                                        && after.contains(':')
                                    {
                                        body_slice = rest_lines;
                                    } else {
                                        break;
                                    }
                                }
                                while let Some((first, rest_lines)) = body_slice.split_first() {
                                    if first.text.trim().is_empty() {
                                        body_slice = rest_lines;
                                    } else {
                                        break;
                                    }
                                }
                                self.push(&format!("{prefix}\n{prefix}$$\n"), line.offset, false);
                                for math_line in body_slice {
                                    self.push(prefix, math_line.offset, false);
                                    self.push(math_line.text, math_line.offset, true);
                                    if !math_line.text.ends_with('\n') {
                                        self.push("\n", math_line.offset, false);
                                    }
                                }
                                self.push(&format!("{prefix}$$\n{prefix}\n"), last, false);
                            } else {
                                let mut alt: Option<String> = None;
                                let mut caption_parts: Vec<&str> = Vec::new();
                                let mut in_options = true;
                                for fig_line in body {
                                    let t = fig_line.text.trim();
                                    if in_options
                                        && let Some(after) = t.strip_prefix(':')
                                        && let Some((opt_key, opt_val)) = after.split_once(':')
                                    {
                                        if opt_key.trim().eq_ignore_ascii_case("alt") {
                                            let v = opt_val.trim();
                                            if !v.is_empty() {
                                                alt = Some(v.to_owned());
                                            }
                                        }
                                        continue;
                                    }
                                    in_options = false;
                                    if !t.is_empty() {
                                        caption_parts.push(t);
                                    }
                                }
                                let caption = caption_parts.join(" ");
                                let raw_alt = alt
                                    .as_deref()
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or(caption.as_str());
                                let safe_alt = raw_alt.replace('[', "\\[").replace(']', "\\]");
                                self.push(
                                    &format!("{prefix}\n{prefix}![{safe_alt}]({argument})\n"),
                                    line.offset,
                                    false,
                                );
                                if let Some(ref alt_text) = alt
                                    && !caption.is_empty()
                                    && caption != *alt_text
                                {
                                    self.push(
                                        &format!("{prefix}\n{prefix}{caption}\n"),
                                        line.offset,
                                        false,
                                    );
                                }
                                self.push(&format!("{prefix}\n"), last, false);
                            }
                            lines = &rest[block_len..];
                            continue;
                        }
                        let fence_size = body
                            .iter()
                            .filter_map(|line| fence(line.text))
                            .filter(|fence| fence.marker == b'~')
                            .map(|fence| fence.width)
                            .max()
                            .unwrap_or(2)
                            + 1;
                        let delimiter = "~".repeat(fence_size);
                        let language = if kind == "figure" { FIGURE } else { MATH };
                        self.push(&format!("{prefix}\n{prefix}"), line.offset, false);
                        self.generated_fences.insert(self.text.len());
                        self.push(&format!("{delimiter}{language}\n"), line.offset, false);
                        if kind == "figure" {
                            self.push(&format!("{prefix}:src: {argument}\n"), line.offset, false);
                        }
                        for line in body {
                            self.push(prefix, line.offset, false);
                            self.push(line.text, line.offset, true);
                        }
                        self.push(&format!("{prefix}{delimiter}\n{prefix}\n"), last, false);
                        lines = &rest[block_len..];
                        continue;
                    }
                    "requirement" => {
                        let attrs = parse_requirement_attrs(argument, self.req_seq);
                        self.req_seq += 1;
                        let anchor = crate::analysis::spec_extract::entity_anchor_id(
                            "requirement",
                            &attrs.id,
                        );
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
                            open_html
                                .push_str(&format!(" data-sorane-req-since=\"{}\"", escape(since)));
                        }
                        if let Some(ref dep) = attrs.deprecated {
                            open_html.push_str(&format!(
                                " data-sorane-req-deprecated=\"{}\"",
                                escape(dep)
                            ));
                        }
                        if let Some(ref rem) = attrs.removed {
                            open_html
                                .push_str(&format!(" data-sorane-req-removed=\"{}\"", escape(rem)));
                        }
                        if let Some(ref comp) = attrs.component {
                            open_html.push_str(&format!(
                                " data-sorane-req-component=\"{}\"",
                                escape(comp)
                            ));
                        }
                        if let Some(ref prof) = attrs.profile {
                            open_html.push_str(&format!(
                                " data-sorane-req-profile=\"{}\"",
                                escape(prof)
                            ));
                        }
                        if !attrs.verify.is_empty() {
                            open_html.push_str(&format!(
                                " data-sorane-req-verify=\"{}\"",
                                escape(&attrs.verify.join(", "))
                            ));
                        }
                        open_html.push_str(">\n<header class=\"sorane-req-header\">");
                        open_html.push_str(&format!(
                            "<span class=\"sorane-req-id\">{}</span><span class=\"sorane-req-level\">{}</span>",
                            escape(&attrs.id),
                            escape(&attrs.level)
                        ));
                        if let Some(ref title) = attrs.title {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-req-title\">{}</span>",
                                escape(title)
                            ));
                        }
                        if let Some(ref comp) = attrs.component {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-req-chip sorane-req-component\">{}</span>",
                                escape(comp)
                            ));
                        }
                        if let Some(ref prof) = attrs.profile {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-req-chip sorane-req-profile\">profile: {}</span>",
                                escape(prof)
                            ));
                        }
                        if let Some(ref since) = attrs.since {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-req-chip sorane-req-since\">since {}</span>",
                                escape(since)
                            ));
                        }
                        if let Some(ref dep) = attrs.deprecated {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-req-chip sorane-req-deprecated\">deprecated {}</span>",
                                escape(dep)
                            ));
                        }
                        if let Some(ref rem) = attrs.removed {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-req-chip sorane-req-removed\">removed {}</span>",
                                escape(rem)
                            ));
                        }
                        if !attrs.basis.is_empty() {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-req-basis\">basis: {}</span>",
                                escape(&attrs.basis.join(", "))
                            ));
                        }
                        if !attrs.verify.is_empty() {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-req-verify\">verify: {}</span>",
                                escape(&attrs.verify.join(", "))
                            ));
                        }
                        if let Some(ref status) = attrs.status {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-req-meta\">{}</span>",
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
                        let end_offset = rest[end].offset + rest[end].text.len();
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
                        self.requirements.push(super::ScannedRequirement {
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
                            start: line.offset,
                            end: end_offset,
                        });
                        self.changed = true;
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            open_html,
                            LayoutStructure::open_with("requirement", req_attrs),
                            Some(plain_label),
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            "</div>\n</section>\n".to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
                        lines = &rest[block_len..];
                        continue;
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
                                "<span class=\"sorane-normativity-title\">{}</span>",
                                escape(t)
                            ));
                        } else if is_informative {
                            open_html.push_str(
                                "<span class=\"sorane-normativity-note\">This section is non-normative.</span>",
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
                            line.offset,
                            open_html,
                            LayoutStructure::open_with(static_kind, norm_attrs),
                            Some(plain_label),
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            "</div>\n</section>\n".to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
                        lines = &rest[block_len..];
                        continue;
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
                        let end_offset = rest[end].offset + rest[end].text.len();
                        self.examples.push(super::ScannedExample {
                            id: attrs.id,
                            title: attrs.title,
                            start: line.offset,
                            end: end_offset,
                        });
                        self.changed = true;
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            open_html,
                            LayoutStructure::open_with("example", ex_attrs),
                            Some(plain_label),
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            "</div>\n</section>\n".to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
                        lines = &rest[block_len..];
                        continue;
                    }
                    "issue" => {
                        let attrs = parse_issue_attrs(argument, self.issue_seq);
                        self.issue_seq += 1;
                        let anchor =
                            crate::analysis::spec_extract::entity_anchor_id("issue", &attrs.id);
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
                            open_html.push_str(&format!(
                                " data-sorane-issue-owner=\"{}\"",
                                escape(owner)
                            ));
                        }
                        open_html.push_str(">\n<header class=\"sorane-issue-header\">");
                        open_html.push_str(&format!(
                            "<span class=\"sorane-issue-id\">{}</span><span class=\"sorane-issue-status\">{}</span>",
                            escape(&attrs.id),
                            escape(&attrs.status),
                        ));
                        if let Some(ref title) = attrs.title {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-issue-title\">{}</span>",
                                escape(title)
                            ));
                        }
                        if let Some(ref owner) = attrs.owner {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-issue-owner\">owner: {}</span>",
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
                        let end_offset = rest[end].offset + rest[end].text.len();
                        self.issues.push(super::ScannedIssue {
                            id: attrs.id,
                            owner: attrs.owner,
                            status: attrs.status,
                            title: attrs.title,
                            body: body_src,
                            start: line.offset,
                            end: end_offset,
                        });
                        self.changed = true;
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            open_html,
                            LayoutStructure::open_with("issue", issue_attrs),
                            Some(plain_label),
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            "</div>\n</section>\n".to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
                        lines = &rest[block_len..];
                        continue;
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
                            line.offset,
                            open_html,
                            LayoutStructure::open_with("sidenote", sn_attrs),
                            plain_label,
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            "</aside>\n".to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
                        lines = &rest[block_len..];
                        continue;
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
                            "<section class=\"sorane-algorithm\" id=\"{}\" data-sorane-algo-id=\"{}\">\n<header class=\"sorane-algo-header\"><span class=\"sorane-algo-badge\">Algorithm</span><span class=\"sorane-algo-id\">{}</span>",
                            escape(&anchor),
                            escape(&attrs.id),
                            escape(&attrs.id),
                        );
                        if let Some(ref title) = attrs.title {
                            open_html.push_str(&format!(
                                "<span class=\"sorane-algo-title\">{}</span>",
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
                        let end_offset = rest[end].offset + rest[end].text.len();
                        self.algorithms.push(super::ScannedAlgorithm {
                            id: attrs.id,
                            title: attrs.title,
                            inputs: attrs.inputs,
                            outputs: attrs.outputs,
                            invariants: attrs.invariants,
                            body: body_src,
                            start: line.offset,
                            end: end_offset,
                        });
                        self.changed = true;
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            open_html,
                            LayoutStructure::open_with("algorithm", algo_attrs),
                            Some(plain_label),
                        );
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            "</div>\n</section>\n".to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
                        lines = &rest[block_len..];
                        continue;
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
                                line.offset,
                                open_html,
                                LayoutStructure::open_with("page", page_attrs),
                                None,
                            );
                            self.lines(body, prefix, depth + 1);
                            self.push_layout_marker(
                                prefix,
                                last,
                                "</div>\n".to_owned(),
                                LayoutStructure::CloseContainer,
                                None,
                            );
                        }
                        lines = &rest[block_len..];
                        continue;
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
                        let is_auto =
                            body_trimmed.is_empty() || body_trimmed.eq_ignore_ascii_case("auto");
                        self.changed = true;
                        if is_auto && !self.findings.is_empty() {
                            let (html, plain) =
                                crate::analysis::security::render_finding_summary_table_html(
                                    title,
                                    &self.findings,
                                );
                            self.push_layout_marker(
                                prefix,
                                line.offset,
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
                                line.offset,
                                open_html,
                                LayoutStructure::open("finding-summary"),
                                Some(format!("[Finding Summary] {title}")),
                            );
                            if has_body {
                                self.lines(body, prefix, depth + 1);
                            } else {
                                self.push_layout_marker(
                                    prefix,
                                    line.offset,
                                    "<p class=\"sorane-finding-summary-empty\">No findings recorded.</p>\n".to_owned(),
                                    LayoutStructure::LeafHtml,
                                    Some("No findings recorded.".to_owned()),
                                );
                            }
                            self.push_layout_marker(
                                prefix,
                                last,
                                "</div>\n</section>\n".to_owned(),
                                LayoutStructure::CloseContainer,
                                None,
                            );
                        }
                        lines = &rest[block_len..];
                        continue;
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
                                line.offset,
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
                                line.offset,
                                open_html,
                                LayoutStructure::open("ioc"),
                                Some(format!("[IoC] {title}")),
                            );
                            self.lines(body, prefix, depth + 1);
                            self.push_layout_marker(
                                prefix,
                                last,
                                "</div>\n</section>\n".to_owned(),
                                LayoutStructure::CloseContainer,
                                None,
                            );
                        }
                        lines = &rest[block_len..];
                        continue;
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
                                line.offset,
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
                                line.offset,
                                open_html,
                                LayoutStructure::open("timeline"),
                                Some(format!("[Timeline] {title}")),
                            );
                            self.lines(body, prefix, depth + 1);
                            self.push_layout_marker(
                                prefix,
                                last,
                                "</div>\n</section>\n".to_owned(),
                                LayoutStructure::CloseContainer,
                                None,
                            );
                        }
                        lines = &rest[block_len..];
                        continue;
                    }
                    _ => {}
                }
            }
            // Ordinary fences and unknown directives keep their contents literal.
            for line in &lines[..=block_len] {
                self.push(prefix, line.offset, false);
                self.push(line.text, line.offset, true);
            }
            lines = &rest[block_len..];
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
