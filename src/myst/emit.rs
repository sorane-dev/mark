// SPDX-License-Identifier: MIT OR Apache-2.0

mod directives;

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
    pub(super) theorem_seq: usize,
    pub(super) section_seq: usize,
    pub(super) seen_matters: u8,
    pub(super) inline_footnote_seq: usize,
    pub(super) inline_footnotes: Vec<(usize, String)>,
    pub(super) requirements: Vec<super::ScannedRequirement>,
    pub(super) issues: Vec<super::ScannedIssue>,
    pub(super) algorithms: Vec<super::ScannedAlgorithm>,
    pub(super) examples: Vec<super::ScannedExample>,
    pub(super) theorems: Vec<super::ScannedTheorem>,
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

    fn push_plain_line(&mut self, prefix: &str, line: &Line<'_>) {
        self.push(prefix, line.offset, false);
        if !line.in_code
            && !self.ai_mode
            && line.text.contains("^[")
            && let Some(expanded) = expand_inline_footnotes_in_line(
                line.text,
                &mut self.inline_footnote_seq,
                &mut self.inline_footnotes,
            )
        {
            self.changed = true;
            self.push(&expanded, line.offset, false);
        } else {
            self.push(line.text, line.offset, true);
        }
    }

    pub(super) fn flush_inline_footnotes(&mut self, end_offset: usize) {
        if self.inline_footnotes.is_empty() {
            return;
        }
        self.changed = true;
        if !self.text.ends_with('\n') {
            self.push("\n", end_offset, false);
        }
        let notes = std::mem::take(&mut self.inline_footnotes);
        for (seq, body) in notes {
            self.push(
                &format!("\n[^sorane-in-{seq}]: {body}\n"),
                end_offset,
                false,
            );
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

    fn push_callout_title_marker(&mut self, prefix: &str, offset: usize, is_summary: bool) {
        self.ensure_marker_newline(prefix, offset);
        let pos = self.text.len();
        self.layout_markers.insert(
            pos,
            LayoutMarker {
                kind: LayoutMarkerKind::CalloutTitleNextParagraph { is_summary },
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
                                self.push_plain_line(prefix, plain);
                            }
                            lines = &lines[skip..];
                            continue;
                        }
                    }
                }
                self.push_plain_line(prefix, line);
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
                    "note" | "note+" | "note-" | "tip" | "tip+" | "tip-" | "important"
                    | "important+" | "important-" | "warning" | "warning+" | "warning-"
                    | "caution" | "caution+" | "caution-" | "details" | "details+" | "details-" => {
                        self.changed = true;
                        let (base_kind, default_tone, fold, default_title) = match kind {
                            "note" => ("note", "note", None, "Note"),
                            "note+" => ("note", "note", Some(true), "Note"),
                            "note-" => ("note", "note", Some(false), "Note"),
                            "tip" => ("tip", "tip", None, "Tip"),
                            "tip+" => ("tip", "tip", Some(true), "Tip"),
                            "tip-" => ("tip", "tip", Some(false), "Tip"),
                            "important" => ("important", "important", None, "Important"),
                            "important+" => ("important", "important", Some(true), "Important"),
                            "important-" => ("important", "important", Some(false), "Important"),
                            "warning" => ("warning", "warning", None, "Warning"),
                            "warning+" => ("warning", "warning", Some(true), "Warning"),
                            "warning-" => ("warning", "warning", Some(false), "Warning"),
                            "caution" => ("caution", "caution", None, "Caution"),
                            "caution+" => ("caution", "caution", Some(true), "Caution"),
                            "caution-" => ("caution", "caution", Some(false), "Caution"),
                            "details+" => ("details", "note", Some(true), "Details"),
                            _ => ("details", "note", Some(false), "Details"),
                        };
                        let explicit_title = !argument.is_empty();
                        let title = if explicit_title {
                            argument
                        } else {
                            default_title
                        };
                        let mut callout_attrs = BTreeMap::new();
                        callout_attrs.insert("kind".to_owned(), base_kind.to_owned());
                        callout_attrs.insert("tone".to_owned(), default_tone.to_owned());
                        if let Some(open) = fold {
                            callout_attrs.insert(
                                "fold".to_owned(),
                                if open { "open" } else { "closed" }.to_owned(),
                            );
                        }
                        if explicit_title {
                            callout_attrs.insert("explicit-title".to_owned(), "1".to_owned());
                            callout_attrs.insert("inline-title".to_owned(), "1".to_owned());
                        }
                        let (open_html, close_html) = if let Some(open) = fold {
                            let open_attr = if open { " open" } else { "" };
                            let head = if explicit_title {
                                format!(
                                    "<details class=\"callout callout-{default_tone}\" data-callout=\"{base_kind}\"{open_attr}>\n"
                                )
                            } else {
                                format!(
                                    "<details class=\"callout callout-{default_tone}\" data-callout=\"{base_kind}\"{open_attr}>\n<summary>{}</summary>\n",
                                    escape(title)
                                )
                            };
                            (head, "</details>\n")
                        } else {
                            let head = if explicit_title {
                                format!(
                                    "<aside class=\"callout callout-{default_tone}\" data-callout=\"{base_kind}\">\n"
                                )
                            } else {
                                format!(
                                    "<aside class=\"callout callout-{default_tone}\" data-callout=\"{base_kind}\">\n<p class=\"callout-title\">{}</p>\n",
                                    escape(title)
                                )
                            };
                            (head, "</aside>\n")
                        };
                        let plain_label = if explicit_title && self.ai_mode {
                            None
                        } else {
                            Some(title.to_owned())
                        };
                        self.push_layout_marker(
                            prefix,
                            line.offset,
                            open_html,
                            LayoutStructure::open_with("callout", callout_attrs),
                            plain_label,
                        );
                        if explicit_title {
                            self.push_callout_title_marker(prefix, line.offset, fold.is_some());
                            let arg_offset = line.offset + line.text.rfind(argument).unwrap_or(0);
                            self.push(prefix, arg_offset, false);
                            self.push(argument, arg_offset, true);
                            self.push("\n\n", arg_offset, false);
                        }
                        self.lines(body, prefix, depth + 1);
                        self.push_layout_marker(
                            prefix,
                            last,
                            close_html.to_owned(),
                            LayoutStructure::CloseContainer,
                            None,
                        );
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
                    "div" => {
                        if let Some(attrs) = crate::render::safe_html::parse_brace_attrs(argument) {
                            self.changed = true;
                            let mut open_html = String::from("<div");
                            if let Some(ref id) = attrs.id {
                                open_html.push_str(&format!(" id=\"{}\"", escape(id)));
                            }
                            if !attrs.classes.is_empty() {
                                open_html.push_str(&format!(
                                    " class=\"{}\"",
                                    attrs
                                        .classes
                                        .iter()
                                        .map(|c| escape(c))
                                        .collect::<Vec<_>>()
                                        .join(" ")
                                ));
                            }
                            open_html.push_str(">\n");
                            self.push_layout_marker(
                                prefix,
                                line.offset,
                                open_html,
                                LayoutStructure::open("div"),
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
                    _ if self.emit_structured_directive(
                        kind,
                        argument,
                        body,
                        prefix,
                        depth,
                        line.offset,
                        last,
                        rest[end].offset + rest[end].text.len(),
                    ) =>
                    {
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

const MAX_INLINE_FOOTNOTES: usize = 512;
const MAX_INLINE_FOOTNOTE_BYTES: usize = 4_096;
const MAX_INLINE_FOOTNOTE_NESTING: usize = 8;

fn expand_inline_footnotes_in_line(
    line: &str,
    next_seq: &mut usize,
    out_notes: &mut Vec<(usize, String)>,
) -> Option<String> {
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut cursor = 0usize;
    let mut out: Option<String> = None;

    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 1 < bytes.len() {
            i += 2;
            continue;
        }
        // Skip inline code spans (`...`).
        if bytes[i] == b'`' {
            let start = i;
            while i < bytes.len() && bytes[i] == b'`' {
                i += 1;
            }
            let tick_len = i - start;
            let mut found = false;
            while i < bytes.len() {
                if bytes[i] == b'`' {
                    let close_start = i;
                    while i < bytes.len() && bytes[i] == b'`' {
                        i += 1;
                    }
                    if i - close_start == tick_len {
                        found = true;
                        break;
                    }
                } else {
                    i += 1;
                }
            }
            if !found {
                i = start + tick_len;
            }
            continue;
        }
        // Skip inline/display math spans ($...$ or $$...$$) on the line.
        if bytes[i] == b'$' {
            let start = i;
            let delim_len = if bytes.get(i + 1) == Some(&b'$') {
                2
            } else {
                1
            };
            i += delim_len;
            let mut found = false;
            while i < bytes.len() {
                if bytes[i] == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if bytes[i] == b'$' && (delim_len == 1 || bytes.get(i + 1) == Some(&b'$')) {
                    i += delim_len;
                    found = true;
                    break;
                }
                i += 1;
            }
            if !found {
                i = start + delim_len;
            }
            continue;
        }
        // Match inline footnote `^[...]`.
        if bytes[i] == b'^' && bytes.get(i + 1) == Some(&b'[') {
            if *next_seq >= MAX_INLINE_FOOTNOTES {
                break;
            }
            let body_start = i + 2;
            let mut j = body_start;
            let mut depth = 1usize;
            let mut too_deep = false;
            let mut too_long = false;
            while j < bytes.len() && depth > 0 {
                if bytes[j] == b'\\' && j + 1 < bytes.len() {
                    j += 2;
                    continue;
                }
                if bytes[j] == b'[' {
                    depth += 1;
                    if depth > MAX_INLINE_FOOTNOTE_NESTING {
                        too_deep = true;
                        break;
                    }
                } else if bytes[j] == b']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                j += 1;
                if j - body_start > MAX_INLINE_FOOTNOTE_BYTES {
                    too_long = true;
                    break;
                }
            }
            if !too_deep && !too_long && depth == 0 && j < bytes.len() && j > body_start {
                let body = line[body_start..j].trim();
                if !body.is_empty() {
                    *next_seq += 1;
                    let seq = *next_seq;
                    let buf = out.get_or_insert_with(|| String::with_capacity(line.len()));
                    buf.push_str(&line[cursor..i]);
                    buf.push_str(&format!("[^sorane-in-{seq}]"));
                    out_notes.push((seq, body.to_owned()));
                    i = j + 1;
                    cursor = i;
                    continue;
                }
            }
        }
        i += 1;
    }

    out.map(|mut buf| {
        buf.push_str(&line[cursor..]);
        buf
    })
}
