// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeSet;
use std::fmt::Write as _;

use serde_json::{Value, json};

use crate::{
    analysis::spec_extract::{ExtractedEntity, SpecBlockExtraction, entity_anchor_id},
    disclosure::{
        Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
        render_disclosure_view, render_section_table, render_source_only, render_tree,
        source_label_for_lang,
    },
    fence::{attribute, nonempty_attr},
    inline::escape,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, findings_section, findings_summary_count,
    findings_to_extract, push_finding, push_section, value_with_lang,
};

fn field_str<'a>(val: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|k| {
            val.get(*k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or("")
}

fn field_array<'a>(val: &'a Value, keys: &[&str]) -> &'a [Value] {
    keys.iter()
        .find_map(|k| val.get(*k).and_then(Value::as_array).map(Vec::as_slice))
        .unwrap_or(&[])
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BilingualLayout {
    Parallel,
    Table,
    Tree,
    Source,
}

struct BilingualSegment {
    id: String,
    heading: String,
    left: String,
    right: String,
    note: String,
    status: String,
}

struct BilingualDoc {
    title: String,
    left_lang: String,
    right_lang: String,
    left_label: String,
    right_label: String,
    segments: Vec<BilingualSegment>,
    findings: Vec<AuditFinding>,
    entities: Vec<ExtractedEntity>,
}

fn lang_entry(val: &Value) -> (String, String) {
    if let Some(s) = val.as_str() {
        let code = s.trim().to_owned();
        let label = code.to_ascii_uppercase();
        (code, label)
    } else if val.is_object() {
        let code = field_str(val, &["code", "lang", "language", "id"]).to_owned();
        let label = field_str(val, &["label", "name", "title"]);
        let label = if label.is_empty() {
            code.to_ascii_uppercase()
        } else {
            label.to_owned()
        };
        (code, label)
    } else {
        (String::new(), String::new())
    }
}

fn lookup_text(seg: &Value, direct_keys: &[&str], lang_code: &str) -> String {
    for key in direct_keys {
        if let Some(s) = seg.get(*key).and_then(Value::as_str) {
            return s.trim().to_owned();
        }
    }
    if !lang_code.is_empty() {
        if let Some(s) = seg
            .get("translations")
            .and_then(|t| t.get(lang_code))
            .and_then(Value::as_str)
        {
            return s.trim().to_owned();
        }
        if let Some(s) = seg.get(lang_code).and_then(Value::as_str) {
            return s.trim().to_owned();
        }
        let lower = lang_code.to_ascii_lowercase();
        if let Some(s) = seg
            .get("translations")
            .and_then(|t| t.get(&lower))
            .and_then(Value::as_str)
        {
            return s.trim().to_owned();
        }
        if let Some(s) = seg.get(&lower).and_then(Value::as_str) {
            return s.trim().to_owned();
        }
    }
    String::new()
}

fn parse_bilingual(source: &str, attrs: &str) -> Result<(BilingualDoc, &'static str), String> {
    let (root, src_lang) = value_with_lang(source)?;
    let (title_default, raw_segments): (String, &[Value]) = match &root {
        Value::Array(arr) => ("Bilingual Text".to_owned(), arr.as_slice()),
        Value::Object(_) => {
            let t = field_str(&root, &["title", "name", "caption"]);
            let segs = field_array(&root, &["segments", "clauses", "rows", "items", "pairs"]);
            (
                if t.is_empty() {
                    "Bilingual Text".to_owned()
                } else {
                    t.to_owned()
                },
                segs,
            )
        }
        _ => return Err("expected bilingual YAML/JSON object or array".into()),
    };

    if raw_segments.is_empty() {
        return Err("bilingual block contains no segments".into());
    }
    if raw_segments.len() > MAX_SPEC_ROWS {
        return Err(format!("bilingual block exceeds {MAX_SPEC_ROWS} segments"));
    }

    let langs_arr = if root.is_object() {
        field_array(&root, &["languages", "langs"])
    } else {
        &[]
    };
    let (first_code, first_label) = langs_arr
        .first()
        .map(lang_entry)
        .unwrap_or_else(|| (String::new(), String::new()));
    let (second_code, second_label) = langs_arr
        .get(1)
        .map(lang_entry)
        .unwrap_or_else(|| (String::new(), String::new()));

    let left_lang = if root.is_object() {
        let explicit = field_str(&root, &["left_lang", "source_lang"]);
        if !explicit.is_empty() {
            explicit.to_owned()
        } else if !first_code.is_empty() {
            first_code
        } else {
            "ja".to_owned()
        }
    } else {
        "ja".to_owned()
    };

    let right_lang = if root.is_object() {
        let explicit = field_str(&root, &["right_lang", "target_lang"]);
        if !explicit.is_empty() {
            explicit.to_owned()
        } else if !second_code.is_empty() {
            second_code
        } else {
            "en".to_owned()
        }
    } else {
        "en".to_owned()
    };

    let left_label = if root.is_object() {
        let explicit = field_str(&root, &["left_label", "source_label"]);
        if !explicit.is_empty() {
            explicit.to_owned()
        } else if !first_label.is_empty() {
            first_label
        } else {
            left_lang.to_ascii_uppercase()
        }
    } else {
        left_lang.to_ascii_uppercase()
    };

    let right_label = if root.is_object() {
        let explicit = field_str(&root, &["right_label", "target_label"]);
        if !explicit.is_empty() {
            explicit.to_owned()
        } else if !second_label.is_empty() {
            second_label
        } else {
            right_lang.to_ascii_uppercase()
        }
    } else {
        right_lang.to_ascii_uppercase()
    };

    let title = nonempty_attr(attrs, "title").unwrap_or(title_default);

    let mut segments = Vec::with_capacity(raw_segments.len());
    let mut findings = Vec::new();
    let mut entities = Vec::new();
    let mut seen_ids = BTreeSet::new();

    for (idx, raw) in raw_segments.iter().enumerate() {
        if !raw.is_object() {
            return Err(format!("bilingual segment #{} must be an object", idx + 1));
        }
        let id = field_str(raw, &["id"]).to_owned();
        let heading = field_str(raw, &["heading", "label", "article", "section"]).to_owned();
        let left = lookup_text(raw, &["left", "source"], &left_lang);
        let right = lookup_text(raw, &["right", "target"], &right_lang);
        let note = field_str(raw, &["note", "remarks", "comment"]).to_owned();
        let status = field_str(raw, &["status"]).to_owned();

        let subject = if !id.is_empty() {
            id.clone()
        } else if !heading.is_empty() {
            heading.clone()
        } else {
            format!("segment-{}", idx + 1)
        };

        if !id.is_empty() {
            if !seen_ids.insert(id.clone()) {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Duplicate segment ID",
                    &id,
                    format!("Segment ID `{id}` appears more than once."),
                );
            } else {
                entities.push(ExtractedEntity {
                    kind: "segment".into(),
                    anchor: Some(entity_anchor_id("segment", &id)),
                    id: id.clone(),
                    label: (!heading.is_empty()).then(|| heading.clone()),
                    references: Vec::new(),
                });
            }
        }

        if left.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Missing source translation",
                &subject,
                format!("Missing `{left_lang}` text for segment `{subject}`."),
            );
        }
        if right.is_empty() {
            push_finding(
                &mut findings,
                Severity::Medium,
                "Missing target translation",
                &subject,
                format!("Missing `{right_lang}` text for segment `{subject}`."),
            );
        }

        match status.to_ascii_lowercase().as_str() {
            "untranslated" | "diverged" => {
                push_finding(
                    &mut findings,
                    Severity::Medium,
                    "Translation requires attention",
                    &subject,
                    format!("Segment `{subject}` is marked `{status}`."),
                );
            }
            "needs-review" => {
                push_finding(
                    &mut findings,
                    Severity::Info,
                    "Translation needs review",
                    &subject,
                    format!("Segment `{subject}` is marked `needs-review`."),
                );
            }
            _ => {}
        }

        segments.push(BilingualSegment {
            id,
            heading,
            left,
            right,
            note,
            status,
        });
    }

    Ok((
        BilingualDoc {
            title,
            left_lang,
            right_lang,
            left_label,
            right_label,
            segments,
            findings,
            entities,
        },
        src_lang,
    ))
}

fn build_sections(doc: &BilingualDoc) -> Vec<Section> {
    let mut sections = Vec::new();
    let seg_entries: Vec<Entry> = doc
        .segments
        .iter()
        .enumerate()
        .map(|(idx, seg)| {
            let name = if !seg.heading.is_empty() {
                seg.heading.clone()
            } else if !seg.id.is_empty() {
                seg.id.clone()
            } else {
                format!("#{}", idx + 1)
            };
            let mut detail = String::new();
            if !seg.status.is_empty() {
                detail.push_str(&seg.status);
            }
            if !seg.note.is_empty() {
                if !detail.is_empty() {
                    detail.push_str(" — ");
                }
                detail.push_str(&seg.note);
            }
            Entry {
                name,
                cells: vec![
                    Cell::Text(seg.left.clone()),
                    Cell::Text(seg.right.clone()),
                    Cell::Text(detail),
                ],
            }
        })
        .collect();
    let seg_ids: Vec<Option<String>> = doc
        .segments
        .iter()
        .map(|seg| (!seg.id.is_empty()).then(|| entity_anchor_id("segment", &seg.id)))
        .collect();
    let cols = [
        "Section",
        doc.left_label.as_str(),
        doc.right_label.as_str(),
        "Status / Note",
    ];
    push_section(&mut sections, "Segments", &cols, seg_entries);
    if let Some(sec) = sections.last_mut() {
        sec.entry_ids = seg_ids;
    }
    if let Some(sec) = findings_section("Audit Findings", "Segment", &doc.findings) {
        sections.push(sec);
    }
    sections
}

fn render_parallel_html(doc: &BilingualDoc, config: &RenderConfig<'_>) -> String {
    let has_meta_col = doc
        .segments
        .iter()
        .any(|s| !s.status.is_empty() || !s.note.is_empty());
    let has_section_col = doc
        .segments
        .iter()
        .any(|s| !s.heading.is_empty() || !s.id.is_empty());

    let mut html = String::from("<figure class=\"spec-preview sorane-bilingual\">\n");
    writeln!(html, "<figcaption>{}</figcaption>", escape(&doc.title)).unwrap();
    html.push_str("<table class=\"sorane-bilingual-table\"><thead><tr>");
    if has_section_col {
        html.push_str("<th scope=\"col\">Section</th>");
    }
    write!(
        html,
        "<th scope=\"col\" lang=\"{}\">{}</th><th scope=\"col\" lang=\"{}\">{}</th>",
        escape(&doc.left_lang),
        escape(&doc.left_label),
        escape(&doc.right_lang),
        escape(&doc.right_label),
    )
    .unwrap();
    if has_meta_col {
        html.push_str("<th scope=\"col\">Note / Status</th>");
    }
    html.push_str("</tr></thead><tbody>\n");

    let mut emitted_ids = BTreeSet::new();
    for seg in &doc.segments {
        if !seg.id.is_empty() && emitted_ids.insert(seg.id.as_str()) {
            let anchor = entity_anchor_id("segment", &seg.id);
            writeln!(html, "<tr id=\"{}\">", escape(&anchor)).unwrap();
        } else {
            html.push_str("<tr>");
        }
        if has_section_col {
            let heading_label = if !seg.heading.is_empty() {
                seg.heading.as_str()
            } else {
                seg.id.as_str()
            };
            if !seg.id.is_empty() && !seg.heading.is_empty() {
                write!(
                    html,
                    "<th scope=\"row\">{} <span class=\"sorane-bilingual-id\">{}</span></th>",
                    escape(heading_label),
                    escape(&seg.id)
                )
                .unwrap();
            } else {
                write!(html, "<th scope=\"row\">{}</th>", escape(heading_label)).unwrap();
            }
        }
        write!(
            html,
            "<td lang=\"{}\">{}</td><td lang=\"{}\">{}</td>",
            escape(&doc.left_lang),
            escape(&seg.left),
            escape(&doc.right_lang),
            escape(&seg.right),
        )
        .unwrap();
        if has_meta_col {
            html.push_str("<td class=\"sorane-bilingual-meta\">");
            if !seg.status.is_empty() {
                write!(
                    html,
                    "<span class=\"sorane-bilingual-status\">{}</span>",
                    escape(&seg.status)
                )
                .unwrap();
            }
            if !seg.note.is_empty() {
                if !seg.status.is_empty() {
                    html.push(' ');
                }
                html.push_str(&escape(&seg.note));
            }
            html.push_str("</td>");
        }
        html.push_str("</tr>\n");
    }
    html.push_str("</tbody></table>\n");
    if let Some(sec) = findings_section("Audit Findings", "Segment", &doc.findings) {
        html.push_str(&render_section_table("Audit Findings", &sec));
    }
    if config.include_source {
        append_source_disclosure(&mut html, config);
    }
    html.push_str("</figure>\n");
    html
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = match attribute(attrs, "layout").as_deref() {
        None | Some("parallel") => BilingualLayout::Parallel,
        Some("table") => BilingualLayout::Table,
        Some("tree") => BilingualLayout::Tree,
        Some("source") => BilingualLayout::Source,
        Some(_) => return Err("expected layout=parallel, table, tree, or source".into()),
    };
    let include_source = parse_include_source(attrs)?;
    let (doc, src_lang) = parse_bilingual(source, attrs)?;
    let config = RenderConfig {
        prefix: "spec",
        title: &doc.title,
        source,
        source_lang: src_lang,
        source_label: source_label_for_lang("bilingual"),
        include_source,
    };

    match layout {
        BilingualLayout::Parallel => Ok(render_parallel_html(&doc, &config)),
        BilingualLayout::Source => Ok(render_source_only(&config)),
        BilingualLayout::Table | BilingualLayout::Tree => {
            let count = doc.segments.len().to_string();
            let findings_summary = findings_summary_count(doc.findings.len());
            let pair = format!("{} / {}", doc.left_lang, doc.right_lang);
            let overview = [
                ("Languages", pair.as_str()),
                ("Segments", count.as_str()),
                ("Findings", findings_summary.as_str()),
            ];
            let sections = build_sections(&doc);
            if layout == BilingualLayout::Tree {
                Ok(render_tree(&config, &overview, &sections))
            } else {
                Ok(render_disclosure_view(
                    Layout::Table,
                    &config,
                    &overview,
                    &sections,
                ))
            }
        }
    }
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (doc, _) = parse_bilingual(source, "").ok()?;
    let mut out = format!(
        "Bilingual: {} ({} / {}, {} segments)",
        doc.title,
        doc.left_lang,
        doc.right_lang,
        doc.segments.len()
    );
    for seg in doc.segments.iter().take(40) {
        let label = if !seg.heading.is_empty() {
            seg.heading.as_str()
        } else {
            seg.id.as_str()
        };
        if label.is_empty() {
            let _ = write!(
                out,
                "\n- [{}] {} | [{}] {}",
                doc.left_lang, seg.left, doc.right_lang, seg.right
            );
        } else {
            let _ = write!(
                out,
                "\n- {label}: [{}] {} | [{}] {}",
                doc.left_lang, seg.left, doc.right_lang, seg.right
            );
        }
        if !seg.status.is_empty() || !seg.note.is_empty() {
            let _ = write!(out, " ({} {})", seg.status, seg.note);
        }
    }
    if !doc.findings.is_empty() {
        let _ = write!(out, "\nFindings: {} issue(s)", doc.findings.len());
        for f in doc.findings.iter().take(10) {
            let _ = write!(
                out,
                "\n  - [{}] {}: {}",
                f.severity.label(),
                f.subject,
                f.title
            );
        }
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> SpecBlockExtraction {
    let (doc, _) = match parse_bilingual(source, "") {
        Ok(res) => res,
        Err(err) => return SpecBlockExtraction::from_error(err),
    };
    let segments: Vec<Value> = doc
        .segments
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "heading": s.heading,
                "left": s.left,
                "right": s.right,
                "status": s.status,
                "note": s.note,
            })
        })
        .collect();
    let data = json!({
        "title": doc.title,
        "languages": [
            { "code": doc.left_lang, "label": doc.left_label },
            { "code": doc.right_lang, "label": doc.right_label },
        ],
        "segments": segments,
    });
    let findings = findings_to_extract(&doc.findings);
    SpecBlockExtraction::ok(Some(doc.title), doc.entities, findings, data)
}
