// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::{
    disclosure::{Cell, Entry, Layout, Section, append_source_disclosure},
    fence::{attribute, nonempty_attr},
    inline::{escape, escape_into},
    util::has_japanese,
};

use super::{Rendered, SpecLayout, bool_attr, repr, value_with_lang};

const MAX_AMENDMENT_ITEMS: usize = 256;
const MAX_LCS_CELLS: usize = 250_000;

struct AmendmentItem {
    article: String,
    before: String,
    after: String,
    note: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ColumnOrder {
    AfterFirst,
    BeforeFirst,
}

pub(super) struct ParsedAmendment {
    title: String,
    before_label: String,
    after_label: String,
    order: ColumnOrder,
    japanese: bool,
    items: Vec<AmendmentItem>,
    source_lang: &'static str,
}

pub(super) fn parse_amendment(source: &str, attrs: &str) -> Result<ParsedAmendment, String> {
    let attr_order = match attribute(attrs, "order").as_deref() {
        None => None,
        Some("after-first") => Some(ColumnOrder::AfterFirst),
        Some("before-first") => Some(ColumnOrder::BeforeFirst),
        Some(_) => return Err("expected order=after-first or before-first".into()),
    };

    let (parsed, parsed_lang) = value_with_lang(source)?;
    let mut doc_title: Option<String> = None;
    let mut doc_before_label: Option<String> = None;
    let mut doc_after_label: Option<String> = None;
    let mut doc_order: Option<ColumnOrder> = None;
    let mut raw_items: Vec<&Value> = Vec::new();

    match &parsed {
        Value::Array(arr) => {
            raw_items.extend(arr.iter());
        }
        Value::Object(map) => {
            doc_title = first_nonempty(map, &["title", "caption", "name", "件名"]);
            doc_before_label = first_nonempty(map, &["before_label", "old_label", "現行見出し"]);
            doc_after_label = first_nonempty(map, &["after_label", "new_label", "改正後見出し"]);
            if let Some(order_str) = map.get("order").and_then(Value::as_str) {
                doc_order = match order_str.trim() {
                    "after-first" => Some(ColumnOrder::AfterFirst),
                    "before-first" => Some(ColumnOrder::BeforeFirst),
                    _ => {
                        return Err(
                            "expected order to be \"after-first\" or \"before-first\"".into()
                        );
                    }
                };
            }
            let list_key = ["items", "articles", "provisions", "changes", "rows"]
                .into_iter()
                .find(|k| map.contains_key(*k));
            if let Some(key) = list_key {
                let arr = map
                    .get(key)
                    .and_then(Value::as_array)
                    .ok_or_else(|| format!("expected '{key}' to be a list"))?;
                raw_items.extend(arr.iter());
            } else if map.contains_key("before")
                || map.contains_key("old")
                || map.contains_key("current")
                || map.contains_key("現行")
                || map.contains_key("改正前")
                || map.contains_key("after")
                || map.contains_key("new")
                || map.contains_key("revised")
                || map.contains_key("proposed")
                || map.contains_key("改正後")
                || map.contains_key("改正案")
            {
                raw_items.push(&parsed);
            } else {
                return Err(
                    "expected amendment mapping with 'items' list or 'before'/'after' fields"
                        .into(),
                );
            }
        }
        _ => return Err("expected amendment mapping or list".into()),
    }

    if raw_items.is_empty() {
        return Err("amendment item list is empty".into());
    }
    if raw_items.len() > MAX_AMENDMENT_ITEMS {
        return Err(format!(
            "amendment items exceed {MAX_AMENDMENT_ITEMS} entries"
        ));
    }

    let mut items = Vec::with_capacity(raw_items.len());
    for (idx, raw) in raw_items.into_iter().enumerate() {
        let obj = raw
            .as_object()
            .ok_or_else(|| format!("amendment item #{} must be an object", idx + 1))?;
        let article = first_repr(
            obj,
            &[
                "article",
                "section",
                "provision",
                "heading",
                "label",
                "条項",
            ],
        )
        .unwrap_or_default();
        let before =
            first_repr(obj, &["before", "old", "current", "現行", "改正前"]).unwrap_or_default();
        let after = first_repr(
            obj,
            &["after", "new", "revised", "proposed", "改正後", "改正案"],
        )
        .unwrap_or_default();
        if before.trim().is_empty() && after.trim().is_empty() {
            return Err(format!(
                "amendment item #{} requires at least one of 'before' or 'after'",
                idx + 1
            ));
        }
        let note = first_repr(obj, &["note", "reason", "remarks", "備考"]).unwrap_or_default();
        items.push(AmendmentItem {
            article,
            before,
            after,
            note,
        });
    }

    let japanese = doc_title.as_deref().is_some_and(has_japanese)
        || doc_before_label.as_deref().is_some_and(has_japanese)
        || doc_after_label.as_deref().is_some_and(has_japanese)
        || items.iter().any(|item| {
            has_japanese(&item.article)
                || has_japanese(&item.before)
                || has_japanese(&item.after)
                || has_japanese(&item.note)
        });

    let order = attr_order.or(doc_order).unwrap_or(if japanese {
        ColumnOrder::AfterFirst
    } else {
        ColumnOrder::BeforeFirst
    });

    let title = nonempty_attr(attrs, "title")
        .or(doc_title)
        .unwrap_or_else(|| {
            if japanese {
                "新旧対照表".into()
            } else {
                "Comparison Table".into()
            }
        });
    let before_label = doc_before_label.unwrap_or_else(|| {
        if japanese {
            "現行".into()
        } else {
            "Current".into()
        }
    });
    let after_label = doc_after_label.unwrap_or_else(|| {
        if japanese {
            "改正案".into()
        } else {
            "Revised".into()
        }
    });
    let source_lang = if parsed_lang == "json" && parsed.is_object() {
        "json"
    } else {
        "yaml"
    };

    Ok(ParsedAmendment {
        title,
        before_label,
        after_label,
        order,
        japanese,
        items,
        source_lang,
    })
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let parsed = parse_amendment(source, "").ok()?;
    let mut out = format!(
        "[Amendment] {} ({} items)",
        parsed.title,
        parsed.items.len()
    );
    for item in parsed.items.iter().take(40) {
        let label = if item.article.trim().is_empty() {
            "(provision)"
        } else {
            item.article.trim()
        };
        let after = crate::util::truncate_single_line(&item.after, 90);
        let before = crate::util::truncate_single_line(&item.before, 90);
        let _ = write!(out, "\n・ {label}: {before} -> {after}");
    }
    Some(out)
}

pub(super) fn extract(
    source: &str,
    attrs: &str,
) -> crate::analysis::spec_extract::SpecBlockExtraction {
    use serde_json::json;

    let parsed = match parse_amendment(source, attrs) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let mut entities = Vec::with_capacity(parsed.items.len());
    let mut items_json = Vec::with_capacity(parsed.items.len());
    for (idx, item) in parsed.items.iter().enumerate() {
        let id = if item.article.trim().is_empty() {
            format!("item-{}", idx + 1)
        } else {
            item.article.trim().to_owned()
        };
        entities.push(crate::analysis::spec_extract::ExtractedEntity {
            kind: "amendment-item".into(),
            id: id.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "amendment",
                &id,
            )),
            label: (!item.article.trim().is_empty()).then(|| item.article.clone()),
            references: Vec::new(),
        });
        items_json.push(json!({
            "article": item.article,
            "before": item.before,
            "after": item.after,
            "note": item.note,
        }));
    }
    let order = match parsed.order {
        ColumnOrder::AfterFirst => "after-first",
        ColumnOrder::BeforeFirst => "before-first",
    };
    let data = json!({
        "title": parsed.title,
        "before_label": parsed.before_label,
        "after_label": parsed.after_label,
        "order": order,
        "items": items_json,
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        Vec::new(),
        data,
    )
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let diff_enabled = bool_attr(attrs, "diff", true)?;
    let parsed = parse_amendment(source, attrs)?;
    let ParsedAmendment {
        title,
        before_label,
        after_label,
        order,
        japanese,
        items,
        source_lang,
    } = parsed;

    let has_article = items.iter().any(|item| !item.article.trim().is_empty());
    let has_note = items.iter().any(|item| !item.note.trim().is_empty());
    let view = spec_layout.view(&title, source, source_lang, "amendment");
    if view.is_source() {
        return Ok(view.render_source());
    }
    if view.layout == Layout::Tree {
        let mut columns = vec![if japanese { "条項" } else { "Provision" }];
        if order == ColumnOrder::AfterFirst {
            columns.push(after_label.as_str());
            columns.push(before_label.as_str());
        } else {
            columns.push(before_label.as_str());
            columns.push(after_label.as_str());
        }
        if has_note {
            columns.push(if japanese { "備考" } else { "Notes" });
        }
        let entries = items
            .iter()
            .enumerate()
            .map(|(idx, item)| {
                let name = if item.article.trim().is_empty() {
                    format!("#{}", idx + 1)
                } else {
                    item.article.clone()
                };
                let mut cells = if order == ColumnOrder::AfterFirst {
                    vec![
                        Cell::Text(item.after.clone()),
                        Cell::Text(item.before.clone()),
                    ]
                } else {
                    vec![
                        Cell::Text(item.before.clone()),
                        Cell::Text(item.after.clone()),
                    ]
                };
                if has_note {
                    cells.push(Cell::Text(item.note.clone()));
                }
                Entry { name, cells }
            })
            .collect();
        let section = Section::new(title.as_str(), &columns, entries);
        return Ok(view.render_tree(&[], &[section]));
    }

    let mut html = format!(
        "<figure class=\"amendment-preview\"><figcaption>{}</figcaption>\n<table class=\"amendment-table\">\n<thead><tr>",
        escape(&title)
    );
    if has_article {
        write!(
            html,
            "<th scope=\"col\">{}</th>",
            if japanese { "条項" } else { "Provision" }
        )
        .unwrap();
    }
    if order == ColumnOrder::AfterFirst {
        write!(
            html,
            "<th scope=\"col\">{}</th><th scope=\"col\">{}</th>",
            escape(&after_label),
            escape(&before_label)
        )
        .unwrap();
    } else {
        write!(
            html,
            "<th scope=\"col\">{}</th><th scope=\"col\">{}</th>",
            escape(&before_label),
            escape(&after_label)
        )
        .unwrap();
    }
    if has_note {
        write!(
            html,
            "<th scope=\"col\">{}</th>",
            if japanese { "備考" } else { "Notes" }
        )
        .unwrap();
    }
    html.push_str("</tr></thead>\n<tbody>\n");

    for item in &items {
        let (before_html, after_html) =
            render_diff_pair(&item.before, &item.after, diff_enabled, japanese);
        html.push_str("<tr>");
        if has_article {
            write!(
                html,
                "<th scope=\"row\" class=\"amendment-article\">{}</th>",
                format_multiline(&item.article)
            )
            .unwrap();
        }
        if order == ColumnOrder::AfterFirst {
            write!(
                html,
                "<td class=\"amendment-after\">{after_html}</td><td class=\"amendment-before\">{before_html}</td>"
            )
            .unwrap();
        } else {
            write!(
                html,
                "<td class=\"amendment-before\">{before_html}</td><td class=\"amendment-after\">{after_html}</td>"
            )
            .unwrap();
        }
        if has_note {
            write!(
                html,
                "<td class=\"amendment-note\">{}</td>",
                format_multiline(&item.note)
            )
            .unwrap();
        }
        html.push_str("</tr>\n");
    }
    html.push_str("</tbody>\n</table>\n");
    if view.config.include_source {
        let src_view = spec_layout.view("", source, "amendment", "amendment");
        append_source_disclosure(&mut html, &src_view.config);
    }
    html.push_str("</figure>\n");
    Ok(html)
}

fn render_diff_pair(
    before: &str,
    after: &str,
    diff_enabled: bool,
    japanese: bool,
) -> (String, String) {
    let before_trim = before.trim();
    let after_trim = after.trim();
    if before_trim.is_empty() {
        let empty = if japanese {
            "<span class=\"amendment-empty\">（新設）</span>"
        } else {
            "<span class=\"amendment-empty\">(Added)</span>"
        };
        let after_html = if diff_enabled {
            format!(
                "<ins class=\"amendment-ins\">{}</ins>",
                format_multiline(after_trim)
            )
        } else {
            format_multiline(after_trim)
        };
        return (empty.into(), after_html);
    }
    if after_trim.is_empty() {
        let empty = if japanese {
            "<span class=\"amendment-empty\">（削除）</span>"
        } else {
            "<span class=\"amendment-empty\">(Deleted)</span>"
        };
        let before_html = if diff_enabled {
            format!(
                "<del class=\"amendment-del\">{}</del>",
                format_multiline(before_trim)
            )
        } else {
            format_multiline(before_trim)
        };
        return (before_html, empty.into());
    }
    if !diff_enabled || before_trim == after_trim {
        let plain = format_multiline(before_trim);
        if before_trim == after_trim {
            return (plain.clone(), plain);
        }
        return (plain, format_multiline(after_trim));
    }

    let (a_units, b_units) = split_diff_pair(before_trim, after_trim);
    let ops = compute_lcs_ops(&a_units, &b_units);

    let mut before_out = String::new();
    let mut after_out = String::new();
    let mut i = 0;
    while i < ops.len() {
        match ops[i] {
            DiffOp::Equal(s) => {
                append_escaped_diff_chunk(&mut before_out, s);
                append_escaped_diff_chunk(&mut after_out, s);
                i += 1;
            }
            DiffOp::Delete(_) => {
                before_out.push_str("<del class=\"amendment-del\">");
                while let Some(DiffOp::Delete(s)) = ops.get(i).copied() {
                    append_escaped_diff_chunk(&mut before_out, s);
                    i += 1;
                }
                before_out.push_str("</del>");
            }
            DiffOp::Insert(_) => {
                after_out.push_str("<ins class=\"amendment-ins\">");
                while let Some(DiffOp::Insert(s)) = ops.get(i).copied() {
                    append_escaped_diff_chunk(&mut after_out, s);
                    i += 1;
                }
                after_out.push_str("</ins>");
            }
        }
    }
    (before_out, after_out)
}

fn split_word_chunks(text: &str) -> Vec<&str> {
    let mut chunks = Vec::new();
    let mut start = 0;
    for (idx, ch) in text.char_indices() {
        if ch.is_whitespace() || matches!(ch, '。' | '、' | '，' | '．' | '.' | ',' | ';') {
            if idx > start {
                chunks.push(&text[start..idx]);
            }
            let end = idx + ch.len_utf8();
            chunks.push(&text[idx..end]);
            start = end;
        }
    }
    if start < text.len() {
        chunks.push(&text[start..]);
    }
    chunks
}

fn split_diff_pair<'a>(before: &'a str, after: &'a str) -> (Vec<&'a str>, Vec<&'a str>) {
    let g_a: Vec<&str> = before.graphemes(true).collect();
    let g_b: Vec<&str> = after.graphemes(true).collect();
    if g_a.len().saturating_mul(g_b.len()) <= MAX_LCS_CELLS {
        return (g_a, g_b);
    }
    (split_word_chunks(before), split_word_chunks(after))
}

#[derive(Clone, Copy)]
enum DiffOp<'a> {
    Equal(&'a str),
    Delete(&'a str),
    Insert(&'a str),
}

fn compute_lcs_ops<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<DiffOp<'a>> {
    let n = a.len();
    let m = b.len();
    if n.saturating_mul(m) > MAX_LCS_CELLS {
        return a
            .iter()
            .copied()
            .map(DiffOp::Delete)
            .chain(b.iter().copied().map(DiffOp::Insert))
            .collect();
    }
    let mut prefix = 0usize;
    while prefix < n && prefix < m && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut ops = Vec::with_capacity(n + m);
    for &tok in &a[..prefix] {
        ops.push(DiffOp::Equal(tok));
    }
    let a_tail = &a[prefix..];
    let b_tail = &b[prefix..];
    let tn = a_tail.len();
    let tm = b_tail.len();
    let cols = tm + 1;
    let mut dp = vec![0u32; (tn + 1) * cols];
    for i in (0..tn).rev() {
        for j in (0..tm).rev() {
            dp[i * cols + j] = if a_tail[i] == b_tail[j] {
                dp[(i + 1) * cols + (j + 1)] + 1
            } else {
                dp[(i + 1) * cols + j].max(dp[i * cols + (j + 1)])
            };
        }
    }

    let (mut i, mut j) = (0usize, 0usize);
    while i < tn && j < tm {
        if a_tail[i] == b_tail[j] {
            ops.push(DiffOp::Equal(a_tail[i]));
            i += 1;
            j += 1;
        } else if dp[(i + 1) * cols + j] >= dp[i * cols + (j + 1)] {
            ops.push(DiffOp::Delete(a_tail[i]));
            i += 1;
        } else {
            ops.push(DiffOp::Insert(b_tail[j]));
            j += 1;
        }
    }
    while i < tn {
        ops.push(DiffOp::Delete(a_tail[i]));
        i += 1;
    }
    while j < tm {
        ops.push(DiffOp::Insert(b_tail[j]));
        j += 1;
    }
    ops
}

fn append_escaped_diff_chunk(out: &mut String, text: &str) {
    for (idx, line) in text.split('\n').enumerate() {
        if idx > 0 {
            out.push_str("<br>");
        }
        escape_into(out, line.strip_suffix('\r').unwrap_or(line));
    }
}

fn format_multiline(text: &str) -> String {
    let trimmed = text.trim();
    if !trimmed.contains('\n') {
        return escape(trimmed);
    }
    let mut out = String::with_capacity(trimmed.len());
    for (idx, line) in trimmed.lines().enumerate() {
        if idx > 0 {
            out.push_str("<br>");
        }
        escape_into(&mut out, line.trim_end_matches('\r'));
    }
    out
}

fn first_nonempty(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|k| {
        map.get(*k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    })
}

fn first_repr(map: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|k| map.get(*k).filter(|v| !v.is_null()).map(repr))
}
