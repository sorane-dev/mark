// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use roxmltree::Node;

use crate::fence::parse_xml;

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, is_unsafe_uri_scheme,
    law::{
        LawArticle, LawDoc, LawItem, LawParagraph, MAX_SUBITEM_DEPTH, MAX_XML_NODES,
        collect_clean_text, render_law_doc, summarize_law_plain_text,
    },
    push_finding,
};

const CONTAINER_TAGS: &[&str] = &[
    "book",
    "tome",
    "part",
    "title",
    "chapter",
    "subchapter",
    "division",
    "subdivision",
    "subpart",
    "hcontainer",
    "level",
    "crossheading",
];

const BODY_WRAPPER_TAGS: &[&str] = &[
    "body",
    "mainBody",
    "judgmentBody",
    "debateBody",
    "portionBody",
];

const LIST_ITEM_TAGS: &[&str] = &["point", "subparagraph", "item", "indent", "alinea", "list"];

pub(super) fn render(source: &str, language: &str, attrs: &str) -> Rendered {
    let doc = parse_akoma_ntoso(source)?;
    render_law_doc(doc, source, "xml", language, attrs, "Akoma Ntoso Document")
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let doc = parse_akoma_ntoso(source).ok()?;
    Some(summarize_law_plain_text(&doc, "Akoma Ntoso"))
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    match parse_akoma_ntoso(source) {
        Ok(doc) => super::law::extract_law_doc(doc),
        Err(err) => crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    }
}

pub(super) fn parse_akoma_ntoso(source: &str) -> Result<LawDoc, String> {
    let xml = parse_xml(source, MAX_XML_NODES)
        .map_err(|error| format!("invalid Akoma Ntoso XML: {error}"))?;
    let root = xml.root_element();

    let (doc_node, is_full_akn) = match root.tag_name().name() {
        "akomaNtoso" => {
            let child = root
                .children()
                .find(|c| {
                    c.is_element()
                        && matches!(
                            c.tag_name().name(),
                            "act"
                                | "bill"
                                | "debate"
                                | "judgment"
                                | "doc"
                                | "statement"
                                | "amendment"
                                | "amendmentList"
                                | "officialGazette"
                                | "portion"
                                | "documentCollection"
                        )
                })
                .ok_or("expected Akoma Ntoso document element inside <akomaNtoso>")?;
            (child, true)
        }
        "act" | "bill" | "debate" | "judgment" | "doc" | "statement" | "amendment"
        | "amendmentList" | "officialGazette" | "portion" | "body" | "mainBody"
        | "judgmentBody" | "debateBody" | "portionBody" | "article" | "section" => (root, false),
        _ => {
            return Err(
                "expected an Akoma Ntoso XML root (akomaNtoso, act, bill, judgment, body, article, or section)"
                    .into(),
            );
        }
    };

    let mut findings = Vec::new();
    audit_akn_tree(root, doc_node, is_full_akn, &mut findings);

    let metadata = extract_frbr_metadata(doc_node);
    let title = extract_title(doc_node);
    let law_num = extract_law_num(doc_node);

    let mut articles = Vec::new();
    let mut headings = Vec::new();
    match doc_node.tag_name().name() {
        "article" => articles.push(parse_akn_provision(doc_node, &headings)?),
        "section" => collect_section_or_provision(doc_node, &mut headings, &mut articles, 0)?,
        _ => collect_body_elements(doc_node, &mut headings, &mut articles, 0)?,
    }

    if articles.is_empty() {
        return Err("Akoma Ntoso XML contains no article or section provisions".into());
    }

    Ok(LawDoc {
        title,
        law_num,
        metadata,
        articles,
        findings,
    })
}

fn audit_akn_tree(
    root: Node<'_, '_>,
    doc_node: Node<'_, '_>,
    is_full_akn: bool,
    findings: &mut Vec<AuditFinding>,
) {
    let mut seen_eids = HashSet::new();
    let mut dup_eids = HashSet::new();
    for node in root.descendants().filter(Node::is_element) {
        if let Some(eid) = node
            .attribute("eId")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && !seen_eids.insert(eid)
            && dup_eids.insert(eid)
        {
            push_finding(
                findings,
                Severity::High,
                "Duplicate eId",
                eid,
                format!("Element eId '{eid}' appears multiple times"),
            );
        }
        let tag = node.tag_name().name();
        for attr_name in ["href", "src"] {
            if let Some(val) = node.attribute(attr_name)
                && is_unsafe_uri_scheme(val)
            {
                push_finding(
                    findings,
                    Severity::High,
                    "Unsafe URI reference",
                    format!("<{tag} {attr_name}>"),
                    format!("Disallowed URI scheme in {tag}/@{attr_name}"),
                );
            }
        }
        if matches!(tag, "FRBRuri" | "FRBRauthor")
            && let Some(val) = node.attribute("value").or_else(|| node.attribute("href"))
            && is_unsafe_uri_scheme(val)
        {
            push_finding(
                findings,
                Severity::High,
                "Unsafe URI reference",
                format!("<{tag}>"),
                format!("Disallowed URI scheme in FRBR metadata <{tag}>"),
            );
        }
    }

    if is_full_akn {
        let work_uri = doc_node
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "FRBRWork")
            .and_then(|work| {
                work.children()
                    .find(|n| n.is_element() && n.tag_name().name() == "FRBRuri")
            })
            .and_then(|uri| uri.attribute("value"))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if work_uri.is_none() {
            push_finding(
                findings,
                Severity::Medium,
                "Missing FRBR identification",
                "meta.identification",
                "Document omits FRBRWork / FRBRuri identification",
            );
        }
    }
}

fn extract_frbr_metadata(doc_node: Node<'_, '_>) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let tag = doc_node.tag_name().name();
    if !matches!(tag, "article" | "section") && !BODY_WRAPPER_TAGS.contains(&tag) {
        let doc_type = match doc_node
            .attribute("name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(name) => format!("{tag} ({name})"),
            None => tag.to_owned(),
        };
        out.push(("Document Type", doc_type));
    }

    let ident = doc_node
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "meta")
        .and_then(|m| {
            m.children()
                .find(|n| n.is_element() && n.tag_name().name() == "identification")
        });

    if let Some(ident) = ident {
        let work = ident
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "FRBRWork");
        let expr = ident
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == "FRBRExpression");

        if let Some(work) = work {
            if let Some(uri) = frbr_attr(work, "FRBRuri", "value") {
                out.push(("FRBR Work URI", uri));
            }
            if let Some(country) = frbr_attr(work, "FRBRcountry", "value") {
                out.push(("Country", country));
            }
            if let Some(date) = frbr_attr(work, "FRBRdate", "date") {
                out.push(("Date", date));
            }
            if let Some(num) = frbr_attr(work, "FRBRnumber", "value") {
                out.push(("FRBR Number", num));
            }
            if let Some(author) = frbr_attr(work, "FRBRauthor", "href") {
                out.push(("Author", author));
            }
        }
        if let Some(expr) = expr {
            if let Some(uri) = frbr_attr(expr, "FRBRuri", "value") {
                out.push(("FRBR Expression URI", uri));
            }
            if let Some(lang) = frbr_attr(expr, "FRBRlanguage", "language") {
                out.push(("Language", lang));
            }
        }
    }

    out
}

fn frbr_attr(parent: Node<'_, '_>, child_tag: &str, attr_name: &str) -> Option<String> {
    parent
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == child_tag)
        .and_then(|n| n.attribute(attr_name))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn extract_title(doc_node: Node<'_, '_>) -> Option<String> {
    if let Some(preface) = doc_node
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "preface")
    {
        for tag in ["docTitle", "shortTitle", "longTitle"] {
            if let Some(found) = preface
                .descendants()
                .find(|n| n.is_element() && n.tag_name().name() == tag)
                .map(collect_clean_text)
                .filter(|s| !s.is_empty())
            {
                return Some(found);
            }
        }
    }
    doc_node
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "FRBRWork")
        .and_then(|w| frbr_attr(w, "FRBRname", "value"))
        .or_else(|| {
            doc_node
                .attribute("name")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        })
}

fn extract_law_num(doc_node: Node<'_, '_>) -> Option<String> {
    if let Some(preface) = doc_node
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "preface")
        && let Some(found) = preface
            .descendants()
            .find(|n| n.is_element() && n.tag_name().name() == "docNumber")
            .map(collect_clean_text)
            .filter(|s| !s.is_empty())
    {
        return Some(found);
    }
    doc_node
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "FRBRWork")
        .and_then(|w| frbr_attr(w, "FRBRnumber", "value"))
}

fn collect_body_elements(
    node: Node<'_, '_>,
    headings: &mut Vec<String>,
    articles: &mut Vec<LawArticle>,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_SUBITEM_DEPTH {
        return Err("Akoma Ntoso XML nesting exceeds 16 levels".into());
    }
    for child in node.children().filter(Node::is_element) {
        let tag = child.tag_name().name();
        if BODY_WRAPPER_TAGS.contains(&tag) {
            collect_body_elements(child, headings, articles, depth + 1)?;
        } else if CONTAINER_TAGS.contains(&tag) {
            let heading = combined_heading(child);
            if let Some(heading) = heading {
                headings.push(heading);
                collect_body_elements(child, headings, articles, depth + 1)?;
                headings.pop();
            } else {
                collect_body_elements(child, headings, articles, depth + 1)?;
            }
        } else if tag == "section" {
            collect_section_or_provision(child, headings, articles, depth)?;
        } else if tag == "article" {
            if articles.len() >= MAX_SPEC_ROWS {
                return Err(format!("legal document exceeds {MAX_SPEC_ROWS} articles"));
            }
            articles.push(parse_akn_provision(child, headings)?);
        }
    }
    Ok(())
}

fn collect_section_or_provision(
    node: Node<'_, '_>,
    headings: &mut Vec<String>,
    articles: &mut Vec<LawArticle>,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_SUBITEM_DEPTH {
        return Err("Akoma Ntoso XML nesting exceeds 16 levels".into());
    }
    let acts_as_container = node.descendants().skip(1).any(|d| {
        d.is_element() && (d.tag_name().name() == "article" || d.tag_name().name() == "section")
    });
    if acts_as_container {
        let heading = combined_heading(node);
        if let Some(heading) = heading {
            headings.push(heading);
            collect_body_elements(node, headings, articles, depth + 1)?;
            headings.pop();
        } else {
            collect_body_elements(node, headings, articles, depth + 1)?;
        }
    } else {
        if articles.len() >= MAX_SPEC_ROWS {
            return Err(format!("legal document exceeds {MAX_SPEC_ROWS} articles"));
        }
        articles.push(parse_akn_provision(node, headings)?);
    }
    Ok(())
}

fn parse_akn_provision(node: Node<'_, '_>, headings: &[String]) -> Result<LawArticle, String> {
    let eid = node
        .attribute("eId")
        .or_else(|| node.attribute("wId"))
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let raw_num = direct_child_text(node, "num").unwrap_or_default();
    let heading = direct_child_text(node, "heading");
    let subheading = direct_child_text(node, "subheading");
    let caption = match (heading, subheading) {
        (Some(h), Some(sub)) => format!("{h} — {sub}"),
        (Some(h), None) => h,
        (None, Some(sub)) => sub,
        (None, None) => String::new(),
    };
    let num = extract_short_num(&raw_num, eid.as_deref());

    let mut paragraphs = Vec::new();
    for child in node.children().filter(Node::is_element) {
        if matches!(
            child.tag_name().name(),
            "paragraph" | "subsection" | "clause"
        ) {
            paragraphs.push(parse_akn_paragraph(child)?);
        }
    }

    if paragraphs.is_empty() {
        let direct_text = collect_direct_prose(node);
        let direct_items = collect_child_items(node, 0)?;
        if !direct_text.is_empty() || !direct_items.is_empty() {
            paragraphs.push(LawParagraph {
                num_label: String::new(),
                text: direct_text,
                items: direct_items,
            });
        }
    }

    Ok(LawArticle {
        section_headings: headings.to_vec(),
        num,
        caption,
        title: raw_num,
        eid,
        paragraphs,
    })
}

fn parse_akn_paragraph(node: Node<'_, '_>) -> Result<LawParagraph, String> {
    let num_label = direct_child_text(node, "num").unwrap_or_default();
    let text = collect_direct_prose(node);
    let mut items = collect_child_items(node, 0)?;

    for child in node.children().filter(Node::is_element) {
        if matches!(child.tag_name().name(), "paragraph" | "clause") {
            let sub_num = direct_child_text(child, "num").unwrap_or_default();
            let sub_text = collect_direct_prose(child);
            let sub_items = collect_child_items(child, 1)?;
            items.push(LawItem {
                title: sub_num,
                text: sub_text,
                subitems: sub_items,
            });
        }
    }

    Ok(LawParagraph {
        num_label,
        text,
        items,
    })
}

fn collect_child_items(parent: Node<'_, '_>, depth: usize) -> Result<Vec<LawItem>, String> {
    if depth >= MAX_SUBITEM_DEPTH {
        return Err("Akoma Ntoso XML item nesting exceeds 16 levels".into());
    }
    let mut items = Vec::new();
    for child in parent.children().filter(Node::is_element) {
        let tag = child.tag_name().name();
        if tag == "list" {
            if let Some(intro) = direct_child_text(child, "intro") {
                items.push(LawItem {
                    title: String::new(),
                    text: intro,
                    subitems: Vec::new(),
                });
            }
            for item_child in child.children().filter(Node::is_element) {
                if LIST_ITEM_TAGS.contains(&item_child.tag_name().name()) {
                    items.push(parse_akn_item(item_child, depth)?);
                }
            }
        } else if matches!(tag, "point" | "subparagraph" | "item" | "indent" | "alinea") {
            items.push(parse_akn_item(child, depth)?);
        }
    }
    Ok(items)
}

fn parse_akn_item(node: Node<'_, '_>, depth: usize) -> Result<LawItem, String> {
    if depth >= MAX_SUBITEM_DEPTH {
        return Err("Akoma Ntoso XML item nesting exceeds 16 levels".into());
    }
    let title = direct_child_text(node, "num").unwrap_or_default();
    let text = collect_direct_prose(node);
    let subitems = collect_child_items(node, depth + 1)?;
    Ok(LawItem {
        title,
        text,
        subitems,
    })
}

fn collect_direct_prose(node: Node<'_, '_>) -> String {
    let mut parts = Vec::new();
    if node.tag_name().name() == "subsection"
        && let Some(h) = direct_child_text(node, "heading")
    {
        parts.push(format!("{h}."));
    }
    for child in node.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "intro" | "content" | "wrapUp" | "p" | "block" => {
                let text = collect_clean_text(child);
                if !text.is_empty() {
                    parts.push(text);
                }
            }
            _ => {}
        }
    }
    parts.join(" ")
}

fn combined_heading(node: Node<'_, '_>) -> Option<String> {
    let num = direct_child_text(node, "num");
    let heading = direct_child_text(node, "heading");
    match (num, heading) {
        (Some(n), Some(h)) => Some(format!("{n} {h}")),
        (Some(n), None) => Some(n),
        (None, Some(h)) => Some(h),
        (None, None) => None,
    }
}

fn direct_child_text(parent: Node<'_, '_>, tag: &str) -> Option<String> {
    parent
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
        .map(collect_clean_text)
        .filter(|s| !s.is_empty())
}

fn extract_short_num(raw_num: &str, eid: Option<&str>) -> String {
    let mut s = raw_num.trim();
    for prefix in [
        "Article ", "article ", "Art. ", "Section ", "section ", "Sec. ", "§",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim();
            break;
        }
    }
    let s = s.trim_end_matches(['.', ':', ')']).trim();
    if !s.is_empty() {
        return s.to_owned();
    }
    if let Some(eid) = eid {
        if let Some((_, tail)) = eid.rsplit_once('_') {
            return tail.to_owned();
        }
        return eid.to_owned();
    }
    String::new()
}
