// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use roxmltree::Node;
use serde_json::Value;

use crate::{
    disclosure::{
        Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    },
    fence::{attribute, nonempty_attr, parse_xml},
    inline::escape,
};

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, SpecLayout, detect_source_lang, findings_section, repr,
    value_with_lang,
};

pub(super) const MAX_XML_NODES: u32 = 8_192;
pub(super) const MAX_SUBITEM_DEPTH: usize = 16;

pub(super) struct LawDoc {
    pub(super) title: Option<String>,
    pub(super) law_num: Option<String>,
    pub(super) metadata: Vec<(&'static str, String)>,
    pub(super) articles: Vec<LawArticle>,
    pub(super) findings: Vec<AuditFinding>,
}

pub(super) struct LawArticle {
    pub(super) section_headings: Vec<String>,
    pub(super) num: String,
    pub(super) caption: String,
    pub(super) title: String,
    pub(super) eid: Option<String>,
    pub(super) paragraphs: Vec<LawParagraph>,
}

pub(super) struct LawParagraph {
    pub(super) num_label: String,
    pub(super) text: String,
    pub(super) items: Vec<LawItem>,
}

pub(super) struct LawItem {
    pub(super) title: String,
    pub(super) text: String,
    pub(super) subitems: Vec<LawItem>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LawLayout {
    Provision,
    Table,
    Tree,
    Source,
}

pub(super) fn parse_law(source: &str) -> Result<LawDoc, String> {
    if source.trim_start().starts_with('<') {
        parse_egov_xml(source)
    } else {
        parse_structured(source)
    }
}

pub(super) fn stable_article_id(article: &LawArticle, index: usize) -> String {
    if let Some(eid) = article
        .eid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return eid.to_owned();
    }
    let num = article.num.trim();
    if !num.is_empty() {
        return format!(
            "art-{}",
            crate::analysis::spec_extract::sanitize_anchor_token(num)
        );
    }
    format!("art-{}", index + 1)
}

pub(super) fn render(source: &str, language: &str, attrs: &str) -> Rendered {
    let trimmed = source.trim_start();
    let is_xml = trimmed.starts_with('<');
    let doc = parse_law(source)?;
    let source_lang = if is_xml {
        "xml"
    } else {
        detect_source_lang(source)
    };
    render_law_doc(
        doc,
        source,
        source_lang,
        language,
        attrs,
        "Legal Provisions",
    )
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let doc = parse_law(source).ok()?;
    Some(summarize_law_plain_text(&doc, "Legal Provisions"))
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    match parse_law(source) {
        Ok(doc) => extract_law_doc(doc),
        Err(err) => crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    }
}

pub(super) fn extract_law_doc(doc: LawDoc) -> crate::analysis::spec_extract::SpecBlockExtraction {
    use serde_json::{Value, json};

    fn item_to_json(item: &LawItem) -> Value {
        json!({
            "title": item.title,
            "text": item.text,
            "subitems": item.subitems.iter().map(item_to_json).collect::<Vec<_>>(),
        })
    }

    let mut entities = Vec::with_capacity(doc.articles.len());
    let mut articles_json = Vec::with_capacity(doc.articles.len());
    for (idx, article) in doc.articles.iter().enumerate() {
        let id = stable_article_id(article, idx);
        let heading = format_article_heading(article);
        entities.push(crate::analysis::spec_extract::ExtractedEntity {
            kind: "article".into(),
            id: id.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "article", &id,
            )),
            label: (!heading.is_empty()).then_some(heading),
            references: Vec::new(),
        });
        let paragraphs: Vec<Value> = article
            .paragraphs
            .iter()
            .map(|p| {
                json!({
                    "num": p.num_label,
                    "text": p.text,
                    "items": p.items.iter().map(item_to_json).collect::<Vec<_>>(),
                })
            })
            .collect();
        articles_json.push(json!({
            "id": id,
            "eid": article.eid,
            "num": article.num,
            "caption": article.caption,
            "title": article.title,
            "section_headings": article.section_headings,
            "paragraphs": paragraphs,
        }));
    }
    let findings = doc
        .findings
        .iter()
        .map(|f| crate::analysis::spec_extract::ExtractedFinding {
            severity: f.severity.label().to_ascii_lowercase(),
            title: f.title.clone(),
            subject: f.subject.clone(),
            detail: f.detail.clone(),
        })
        .collect();
    let meta: serde_json::Map<String, Value> = doc
        .metadata
        .iter()
        .map(|(k, v)| ((*k).to_owned(), Value::String(v.clone())))
        .collect();
    let data = json!({
        "title": doc.title,
        "law_num": doc.law_num,
        "metadata": meta,
        "articles": articles_json,
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(doc.title, entities, findings, data)
}

pub(super) fn render_law_doc(
    mut doc: LawDoc,
    source: &str,
    source_lang: &'static str,
    language: &str,
    attrs: &str,
    default_title: &str,
) -> Rendered {
    let layout = match attribute(attrs, "layout").as_deref() {
        None | Some("provision") => LawLayout::Provision,
        Some("table") => LawLayout::Table,
        Some("tree") => LawLayout::Tree,
        Some("source") => LawLayout::Source,
        Some(_) => return Err("expected layout=provision, table, tree, or source".into()),
    };
    let include_source = parse_include_source(attrs)?;

    if let Some(filter) = attribute(attrs, "article") {
        let wanted: Vec<String> = filter
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        if wanted.is_empty() {
            return Err("article= filter is empty".into());
        }
        doc.articles.retain(|article| {
            let num = article.num.trim().to_ascii_lowercase();
            let title = article.title.trim().to_ascii_lowercase();
            let eid = article
                .eid
                .as_deref()
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            wanted
                .iter()
                .any(|w| num == *w || title == *w || (!eid.is_empty() && eid == *w))
        });
    }

    let mut row_budget = MAX_SPEC_ROWS;
    count_rows(&doc, &mut row_budget)?;

    let title = nonempty_attr(attrs, "title")
        .or_else(|| doc.title.clone())
        .unwrap_or_else(|| default_title.into());
    let spec_layout = SpecLayout {
        layout: match layout {
            LawLayout::Source => Layout::Source,
            LawLayout::Tree => Layout::Tree,
            LawLayout::Table | LawLayout::Provision => Layout::Table,
        },
        include_source,
    };
    let view = spec_layout.view(&title, source, source_lang, language);

    if layout == LawLayout::Provision {
        return Ok(render_provision_html(
            &doc,
            &title,
            &view.config,
            include_source,
        ));
    }

    view.render_with_table(
        |html| {
            let mut rows = Vec::new();
            let mut row_ids: Vec<Option<String>> = Vec::new();
            for (a_idx, article) in doc.articles.iter().enumerate() {
                let art_anchor = crate::analysis::spec_extract::entity_anchor_id(
                    "article",
                    &stable_article_id(article, a_idx),
                );
                let art_label = format_article_heading(article);
                if article.paragraphs.is_empty() {
                    rows.push(vec![art_label, String::new(), String::new(), String::new()]);
                    row_ids.push(Some(art_anchor));
                    continue;
                }
                let mut first_row_for_article = true;
                for (p_idx, para) in article.paragraphs.iter().enumerate() {
                    let p_label = if para.num_label.is_empty() {
                        format!("{}", p_idx + 1)
                    } else {
                        para.num_label.clone()
                    };
                    if !para.text.is_empty() || para.items.is_empty() {
                        rows.push(vec![
                            art_label.clone(),
                            p_label.clone(),
                            String::new(),
                            para.text.clone(),
                        ]);
                        row_ids.push(first_row_for_article.then(|| art_anchor.clone()));
                        first_row_for_article = false;
                    }
                    let before_items = rows.len();
                    push_item_rows(&art_label, &p_label, "", &para.items, &mut rows);
                    for _ in before_items..rows.len() {
                        row_ids.push(first_row_for_article.then(|| art_anchor.clone()));
                        first_row_for_article = false;
                    }
                }
            }
            *html = super::table_with_ids(
                &title,
                &["Article", "Paragraph", "Item", "Text"],
                rows,
                None,
                &row_ids,
            );
            if let Some(sec) = findings_section("Audit Findings", "Element", &doc.findings) {
                html.push_str(&crate::disclosure::render_section_table(
                    "Audit Findings",
                    &sec,
                ));
            }
            Ok(())
        },
        || {
            let mut overview = Vec::new();
            if let Some(law_num) = &doc.law_num {
                overview.push(("Law Number", law_num.as_str()));
            }
            for (k, v) in &doc.metadata {
                if !v.trim().is_empty() {
                    overview.push((*k, v.as_str()));
                }
            }
            let findings_count = super::findings_summary_count(doc.findings.len());
            if !findings_count.is_empty() {
                overview.push(("Audit Findings", findings_count.as_str()));
            }
            let mut sections: Vec<Section> = doc
                .articles
                .iter()
                .enumerate()
                .map(|(a_idx, article)| {
                    let heading = format_article_heading(article);
                    let art_anchor = crate::analysis::spec_extract::entity_anchor_id(
                        "article",
                        &stable_article_id(article, a_idx),
                    );
                    let entries = article
                        .paragraphs
                        .iter()
                        .enumerate()
                        .map(|(idx, para)| {
                            let label = if para.num_label.trim().is_empty() {
                                format!("Paragraph {}", idx + 1)
                            } else {
                                para.num_label.clone()
                            };
                            let mut cells = vec![Cell::Text(para.text.clone())];
                            if !para.items.is_empty() {
                                let mut item_lines = Vec::new();
                                append_tree_items(&para.items, 0, &mut item_lines);
                                cells.push(Cell::Text(item_lines.join("\n")));
                            }
                            Entry { name: label, cells }
                        })
                        .collect();
                    Section::new(heading, &["Paragraph", "Text", "Items"], entries)
                        .with_id(art_anchor)
                })
                .collect();
            if let Some(sec) = findings_section("Audit Findings", "Element", &doc.findings) {
                sections.push(sec);
            }
            Ok(view.render_tree(&overview, &sections))
        },
    )
}

pub(super) fn summarize_law_plain_text(doc: &LawDoc, kind_label: &str) -> String {
    let title = doc
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(kind_label);
    let mut out = format!("[{kind_label}] {title}");
    if let Some(num) = doc
        .law_num
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = write!(out, "\nNumber: {num}");
    }
    for (k, v) in &doc.metadata {
        let v = v.trim();
        if !v.is_empty() {
            let _ = write!(out, "\n{k}: {v}");
        }
    }
    let mut count = 0usize;
    'outer: for article in &doc.articles {
        let heading = format_article_heading(article);
        if article.paragraphs.is_empty() {
            let _ = write!(out, "\n・ {heading}");
            count += 1;
            if count >= 40 {
                break;
            }
            continue;
        }
        for para in &article.paragraphs {
            let p_text = para.text.trim();
            let line = if para.num_label.trim().is_empty() {
                format!("{heading}: {p_text}")
            } else {
                format!("{heading} ({}) {p_text}", para.num_label.trim())
            };
            let _ = write!(
                out,
                "\n・ {}",
                crate::util::truncate_single_line(&line, 180)
            );
            count += 1;
            if count >= 40 {
                break 'outer;
            }
        }
    }
    out
}

fn append_tree_items(items: &[LawItem], depth: usize, lines: &mut Vec<String>) {
    if depth >= 16 {
        return;
    }
    let indent = "  ".repeat(depth);
    for item in items {
        let label = if item.title.is_empty() {
            item.text.clone()
        } else if item.text.is_empty() {
            item.title.clone()
        } else {
            format!("{} {}", item.title, item.text)
        };
        if !label.is_empty() {
            lines.push(format!("{indent}{label}"));
        }
        append_tree_items(&item.subitems, depth + 1, lines);
    }
}

fn render_provision_html(
    doc: &LawDoc,
    title: &str,
    config: &RenderConfig<'_>,
    include_source: bool,
) -> String {
    let mut html = String::from("<section class=\"law-preview\">\n<header class=\"law-header\">");
    write!(html, "<h3 class=\"law-title\">{}</h3>", escape(title)).unwrap();
    if let Some(law_num) = &doc.law_num
        && !law_num.trim().is_empty()
    {
        write!(html, "<p class=\"law-num\">{}</p>", escape(law_num)).unwrap();
    }
    let non_empty_meta: Vec<_> = doc
        .metadata
        .iter()
        .filter(|(_, v)| !v.trim().is_empty())
        .collect();
    if !non_empty_meta.is_empty() {
        html.push_str("<dl class=\"law-meta\">");
        for (k, v) in non_empty_meta {
            write!(
                html,
                "<div><dt>{}</dt><dd>{}</dd></div>",
                escape(k),
                escape(v.trim())
            )
            .unwrap();
        }
        html.push_str("</dl>");
    }
    html.push_str("</header>\n");

    if doc.articles.is_empty() {
        html.push_str("<p>No matching articles.</p>\n");
    }

    let mut active_headings: Vec<String> = Vec::new();
    for (idx, article) in doc.articles.iter().enumerate() {
        let mut common = 0;
        while common < active_headings.len()
            && common < article.section_headings.len()
            && active_headings[common] == article.section_headings[common]
        {
            common += 1;
        }
        for heading in &article.section_headings[common..] {
            writeln!(html, "<h4 class=\"law-heading\">{}</h4>", escape(heading)).unwrap();
        }
        active_headings = article.section_headings.clone();

        let anchor = crate::analysis::spec_extract::entity_anchor_id(
            "article",
            &stable_article_id(article, idx),
        );
        if let Some(eid) = article
            .eid
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            writeln!(
                html,
                "<article class=\"law-article\" id=\"{}\" data-eid=\"{}\">",
                escape(&anchor),
                escape(eid)
            )
            .unwrap();
        } else {
            writeln!(
                html,
                "<article class=\"law-article\" id=\"{}\">",
                escape(&anchor)
            )
            .unwrap();
        }
        if !article.caption.trim().is_empty() {
            writeln!(
                html,
                "<p class=\"law-caption\">{}</p>",
                escape(article.caption.trim())
            )
            .unwrap();
        }
        html.push_str("<div class=\"law-body\">\n");
        if article.paragraphs.is_empty() {
            if !article.title.trim().is_empty() {
                writeln!(
                    html,
                    "<div class=\"law-paragraph\"><p><strong class=\"law-article-title\">{}</strong></p></div>",
                    escape(article.title.trim())
                )
                .unwrap();
            }
        } else {
            for (p_idx, para) in article.paragraphs.iter().enumerate() {
                html.push_str("<div class=\"law-paragraph\"><p>");
                if p_idx == 0 && !article.title.trim().is_empty() {
                    write!(
                        html,
                        "<strong class=\"law-article-title\">{}</strong> ",
                        escape(article.title.trim())
                    )
                    .unwrap();
                }
                if !para.num_label.trim().is_empty() {
                    write!(
                        html,
                        "<span class=\"law-paragraph-num\">{}</span> ",
                        escape(para.num_label.trim())
                    )
                    .unwrap();
                }
                html.push_str(&escape(para.text.trim()));
                html.push_str("</p>\n");
                if !para.items.is_empty() {
                    append_items_html(&mut html, &para.items, false);
                }
                html.push_str("</div>\n");
            }
        }
        html.push_str("</div>\n</article>\n");
    }

    if let Some(sec) = findings_section("Audit Findings", "Element", &doc.findings) {
        html.push_str(&crate::disclosure::render_section_table(
            "Audit Findings",
            &sec,
        ));
    }
    if include_source {
        append_source_disclosure(&mut html, config);
    }
    html.push_str("</section>\n");
    html
}

fn append_items_html(html: &mut String, items: &[LawItem], sub: bool) {
    let class = if sub { "law-subitems" } else { "law-items" };
    writeln!(html, "<ol class=\"{class}\">").unwrap();
    for item in items {
        html.push_str("<li>");
        if !item.title.trim().is_empty() {
            write!(
                html,
                "<span class=\"law-item-title\">{}</span> ",
                escape(item.title.trim())
            )
            .unwrap();
        }
        html.push_str(&escape(item.text.trim()));
        if !item.subitems.is_empty() {
            append_items_html(html, &item.subitems, true);
        }
        html.push_str("</li>\n");
    }
    html.push_str("</ol>\n");
}

fn push_item_rows(
    article: &str,
    para: &str,
    prefix: &str,
    items: &[LawItem],
    rows: &mut Vec<Vec<String>>,
) {
    for item in items {
        let label = if prefix.is_empty() {
            item.title.clone()
        } else if item.title.is_empty() {
            prefix.to_owned()
        } else {
            format!("{prefix} {}", item.title)
        };
        rows.push(vec![
            article.to_owned(),
            para.to_owned(),
            label.clone(),
            item.text.clone(),
        ]);
        push_item_rows(article, para, &label, &item.subitems, rows);
    }
}

fn format_article_heading(article: &LawArticle) -> String {
    match (article.title.trim(), article.caption.trim()) {
        ("", "") if !article.num.trim().is_empty() => format!("Article {}", article.num.trim()),
        ("", cap) => cap.to_owned(),
        (t, "") => t.to_owned(),
        (t, cap) => format!("{t} {cap}"),
    }
}

fn count_rows(doc: &LawDoc, budget: &mut usize) -> Result<(), String> {
    if doc.articles.len() > MAX_SPEC_ROWS {
        return Err(format!("legal document exceeds {MAX_SPEC_ROWS} articles"));
    }
    for article in &doc.articles {
        if article.paragraphs.is_empty() {
            *budget = budget
                .checked_sub(1)
                .ok_or_else(|| format!("legal document exceeds {MAX_SPEC_ROWS} rows"))?;
            continue;
        }
        for para in &article.paragraphs {
            *budget = budget
                .checked_sub(1)
                .ok_or_else(|| format!("legal document exceeds {MAX_SPEC_ROWS} rows"))?;
            count_items(&para.items, budget)?;
        }
    }
    Ok(())
}

fn count_items(items: &[LawItem], budget: &mut usize) -> Result<(), String> {
    for item in items {
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| format!("legal document exceeds {MAX_SPEC_ROWS} rows"))?;
        count_items(&item.subitems, budget)?;
    }
    Ok(())
}

fn parse_egov_xml(source: &str) -> Result<LawDoc, String> {
    let xml =
        parse_xml(source, MAX_XML_NODES).map_err(|error| format!("invalid e-Gov XML: {error}"))?;
    let root = xml.root_element();
    let title = find_first_text(root, "LawTitle");
    let law_num = find_first_text(root, "LawNum");
    let mut articles = Vec::new();
    let mut headings = Vec::new();

    match root.tag_name().name() {
        "Article" => articles.push(parse_xml_article(root, &headings)?),
        "Paragraph" => articles.push(LawArticle {
            section_headings: Vec::new(),
            num: String::new(),
            caption: String::new(),
            title: String::new(),
            eid: None,
            paragraphs: vec![parse_xml_paragraph(root)?],
        }),
        _ => collect_xml_articles(root, &mut headings, &mut articles, 0)?,
    }

    if articles.is_empty() {
        return Err("e-Gov XML contains no Article or Paragraph elements".into());
    }

    Ok(LawDoc {
        title,
        law_num,
        metadata: Vec::new(),
        articles,
        findings: Vec::new(),
    })
}

fn collect_xml_articles(
    node: Node<'_, '_>,
    headings: &mut Vec<String>,
    articles: &mut Vec<LawArticle>,
    depth: usize,
) -> Result<(), String> {
    if depth > MAX_SUBITEM_DEPTH {
        return Err("e-Gov XML nesting exceeds 16 levels".into());
    }
    for child in node.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "Part" | "Chapter" | "Section" | "Subsection" | "Division" | "SupplProvision" => {
                let heading = child_element_text(
                    child,
                    &[
                        "PartTitle",
                        "ChapterTitle",
                        "SectionTitle",
                        "SubsectionTitle",
                        "DivisionTitle",
                        "SupplProvisionLabel",
                    ],
                );
                if let Some(heading) = heading {
                    headings.push(heading);
                    collect_xml_articles(child, headings, articles, depth + 1)?;
                    headings.pop();
                } else {
                    collect_xml_articles(child, headings, articles, depth + 1)?;
                }
            }
            "Article" => articles.push(parse_xml_article(child, headings)?),
            "Paragraph" => articles.push(LawArticle {
                section_headings: headings.clone(),
                num: String::new(),
                caption: String::new(),
                title: String::new(),
                eid: None,
                paragraphs: vec![parse_xml_paragraph(child)?],
            }),
            "LawBody" | "MainProvision" => {
                collect_xml_articles(child, headings, articles, depth + 1)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn parse_xml_article(node: Node<'_, '_>, headings: &[String]) -> Result<LawArticle, String> {
    let num = node.attribute("Num").unwrap_or_default().to_owned();
    let caption = child_element_text(node, &["ArticleCaption"]).unwrap_or_default();
    let title = child_element_text(node, &["ArticleTitle"]).unwrap_or_default();
    let mut paragraphs = Vec::new();
    for child in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Paragraph")
    {
        paragraphs.push(parse_xml_paragraph(child)?);
    }
    Ok(LawArticle {
        section_headings: headings.to_vec(),
        num,
        caption,
        title,
        eid: None,
        paragraphs,
    })
}

fn parse_xml_paragraph(node: Node<'_, '_>) -> Result<LawParagraph, String> {
    let num_label = child_element_text(node, &["ParagraphNum"]).unwrap_or_default();
    let text = child_sentence_text(node, "ParagraphSentence");
    let mut items = Vec::new();
    for child in node
        .children()
        .filter(|c| c.is_element() && c.tag_name().name() == "Item")
    {
        items.push(parse_xml_item(child, 0)?);
    }
    Ok(LawParagraph {
        num_label,
        text,
        items,
    })
}

fn parse_xml_item(node: Node<'_, '_>, depth: usize) -> Result<LawItem, String> {
    if depth >= MAX_SUBITEM_DEPTH {
        return Err("e-Gov XML subitem nesting exceeds 16 levels".into());
    }
    let tag = node.tag_name().name();
    let (title_tag, sentence_tag, child_tag) = match tag {
        "Item" => ("ItemTitle", "ItemSentence", Some("Subitem1")),
        "Subitem1" => ("Subitem1Title", "Subitem1Sentence", Some("Subitem2")),
        "Subitem2" => ("Subitem2Title", "Subitem2Sentence", Some("Subitem3")),
        "Subitem3" => ("Subitem3Title", "Subitem3Sentence", Some("Subitem4")),
        _ => ("Subitem4Title", "Subitem4Sentence", None),
    };
    let title = child_element_text(node, &[title_tag]).unwrap_or_default();
    let text = child_sentence_text(node, sentence_tag);
    let mut subitems = Vec::new();
    if let Some(child_tag) = child_tag {
        for child in node
            .children()
            .filter(|c| c.is_element() && c.tag_name().name() == child_tag)
        {
            subitems.push(parse_xml_item(child, depth + 1)?);
        }
    }
    Ok(LawItem {
        title,
        text,
        subitems,
    })
}

fn find_first_text(root: Node<'_, '_>, tag: &str) -> Option<String> {
    root.descendants()
        .find(|n| n.is_element() && n.tag_name().name() == tag)
        .map(collect_clean_text)
        .filter(|s| !s.is_empty())
}

fn child_element_text(parent: Node<'_, '_>, tags: &[&str]) -> Option<String> {
    parent
        .children()
        .find(|n| n.is_element() && tags.contains(&n.tag_name().name()))
        .map(collect_clean_text)
        .filter(|s| !s.is_empty())
}

fn child_sentence_text(parent: Node<'_, '_>, sentence_tag: &str) -> String {
    let mut out = String::new();
    for child in parent
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == sentence_tag)
    {
        out.push_str(&collect_clean_text(child));
    }
    out.trim().to_owned()
}

pub(super) fn collect_clean_text(node: Node<'_, '_>) -> String {
    const MAX_XML_DEPTH: usize = 64;
    let mut out = String::new();
    let mut stack = vec![(node, 0usize)];
    while let Some((current, depth)) = stack.pop() {
        if current.is_element() && matches!(current.tag_name().name(), "Rt" | "Rp") {
            continue;
        }
        if current.is_text()
            && let Some(text) = current.text()
        {
            out.push_str(text);
        }
        if depth >= MAX_XML_DEPTH {
            continue;
        }
        let mut children: Vec<_> = current.children().collect();
        while let Some(child) = children.pop() {
            stack.push((child, depth + 1));
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn parse_structured(source: &str) -> Result<LawDoc, String> {
    let (parsed, _) = value_with_lang(source)?;
    let mut title = None;
    let mut law_num = None;
    let mut articles = Vec::new();

    match &parsed {
        Value::Array(arr) => {
            for (idx, item) in arr.iter().enumerate() {
                articles.push(parse_structured_article(item, &[], idx)?);
            }
        }
        Value::Object(map) => {
            title = map
                .get("title")
                .or_else(|| map.get("law_title"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            law_num = map
                .get("law_num")
                .or_else(|| map.get("number"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);

            if let Some(chapters) = map.get("chapters").and_then(Value::as_array) {
                for chapter in chapters {
                    let obj = chapter
                        .as_object()
                        .ok_or("each chapter entry must be an object")?;
                    let heading = obj
                        .get("title")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned);
                    let headings: Vec<String> = heading.into_iter().collect();
                    let list = obj
                        .get("articles")
                        .or_else(|| obj.get("provisions"))
                        .and_then(Value::as_array)
                        .ok_or("each chapter requires an 'articles' list")?;
                    for (idx, item) in list.iter().enumerate() {
                        articles.push(parse_structured_article(item, &headings, idx)?);
                    }
                }
            } else if let Some(list) = map
                .get("articles")
                .or_else(|| map.get("provisions"))
                .and_then(Value::as_array)
            {
                for (idx, item) in list.iter().enumerate() {
                    articles.push(parse_structured_article(item, &[], idx)?);
                }
            } else if map.contains_key("paragraphs") || map.contains_key("text") {
                articles.push(parse_structured_article(&parsed, &[], 0)?);
            } else {
                return Err(
                    "expected legal document with 'articles', 'chapters', or 'paragraphs'".into(),
                );
            }
        }
        _ => return Err("expected legal document mapping or list".into()),
    }

    if articles.is_empty() {
        return Err("legal document contains no articles".into());
    }

    Ok(LawDoc {
        title,
        law_num,
        metadata: Vec::new(),
        articles,
        findings: Vec::new(),
    })
}

fn parse_structured_article(
    value: &Value,
    headings: &[String],
    idx: usize,
) -> Result<LawArticle, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| format!("article #{} must be an object", idx + 1))?;
    let num = obj
        .get("num")
        .or_else(|| obj.get("number"))
        .map(repr)
        .unwrap_or_default();
    let caption = obj.get("caption").map(repr).unwrap_or_default();
    let title = obj
        .get("title")
        .or_else(|| obj.get("heading"))
        .map(repr)
        .unwrap_or_default();
    let eid = obj
        .get("eid")
        .or_else(|| obj.get("eId"))
        .or_else(|| obj.get("id"))
        .map(repr)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let mut paragraphs = Vec::new();
    if let Some(list) = obj
        .get("paragraphs")
        .or_else(|| obj.get("clauses"))
        .and_then(Value::as_array)
    {
        for (p_idx, raw_para) in list.iter().enumerate() {
            paragraphs.push(parse_structured_paragraph(raw_para, p_idx)?);
        }
    } else if let Some(text) = obj.get("text") {
        let mut items = Vec::new();
        if let Some(raw_items) = obj.get("items").and_then(Value::as_array) {
            for (i_idx, raw_item) in raw_items.iter().enumerate() {
                items.push(parse_structured_item(raw_item, i_idx, 0)?);
            }
        }
        paragraphs.push(LawParagraph {
            num_label: String::new(),
            text: repr(text),
            items,
        });
    } else {
        return Err(format!(
            "article #{} requires 'paragraphs' or 'text'",
            idx + 1
        ));
    }

    Ok(LawArticle {
        section_headings: headings.to_vec(),
        num,
        caption,
        title,
        eid,
        paragraphs,
    })
}

fn parse_structured_paragraph(value: &Value, idx: usize) -> Result<LawParagraph, String> {
    if let Some(text) = value.as_str() {
        return Ok(LawParagraph {
            num_label: String::new(),
            text: text.to_owned(),
            items: Vec::new(),
        });
    }
    let obj = value
        .as_object()
        .ok_or_else(|| format!("paragraph #{} must be a string or object", idx + 1))?;
    let num_label = obj
        .get("num")
        .or_else(|| obj.get("label"))
        .map(repr)
        .unwrap_or_default();
    let text = obj
        .get("text")
        .or_else(|| obj.get("sentence"))
        .or_else(|| obj.get("body"))
        .map(repr)
        .unwrap_or_default();
    let mut items = Vec::new();
    if let Some(raw_items) = obj.get("items").and_then(Value::as_array) {
        for (i_idx, raw_item) in raw_items.iter().enumerate() {
            items.push(parse_structured_item(raw_item, i_idx, 0)?);
        }
    }
    Ok(LawParagraph {
        num_label,
        text,
        items,
    })
}

fn parse_structured_item(value: &Value, idx: usize, depth: usize) -> Result<LawItem, String> {
    if depth >= MAX_SUBITEM_DEPTH {
        return Err("legal item nesting exceeds 16 levels".into());
    }
    if let Some(text) = value.as_str() {
        return Ok(LawItem {
            title: String::new(),
            text: text.to_owned(),
            subitems: Vec::new(),
        });
    }
    let obj = value
        .as_object()
        .ok_or_else(|| format!("item #{} must be a string or object", idx + 1))?;
    let title = obj
        .get("title")
        .or_else(|| obj.get("label"))
        .map(repr)
        .unwrap_or_default();
    let text = obj
        .get("text")
        .or_else(|| obj.get("sentence"))
        .map(repr)
        .unwrap_or_default();
    let mut subitems = Vec::new();
    if let Some(raw_subs) = obj
        .get("subitems")
        .or_else(|| obj.get("children"))
        .and_then(Value::as_array)
    {
        for (s_idx, raw_sub) in raw_subs.iter().enumerate() {
            subitems.push(parse_structured_item(raw_sub, s_idx, depth + 1)?);
        }
    }
    Ok(LawItem {
        title,
        text,
        subitems,
    })
}

// ---------------------------------------------------------------------------
// Cross-format conversion (e-Gov XML / Akoma Ntoso XML) and amendment diff
// ---------------------------------------------------------------------------

/// Target XML standard for exporting legal documents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LawXmlFormat {
    /// Japanese e-Gov Law XML schema.
    EGov,
    /// OASIS Akoma Ntoso 3.0 XML schema.
    AkomaNtoso,
}

impl std::str::FromStr for LawXmlFormat {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "egov" | "e-gov" | "jp-law" => Ok(Self::EGov),
            "akoma-ntoso" | "akn" => Ok(Self::AkomaNtoso),
            other => Err(format!(
                "unknown law XML format {other:?} (expected egov or akoma-ntoso)"
            )),
        }
    }
}

fn parse_any_law(source: &str) -> Result<LawDoc, String> {
    let trimmed = source.trim_start();
    if trimmed.starts_with('<') {
        let xml = parse_xml(source, MAX_XML_NODES)
            .map_err(|error| format!("invalid legal XML: {error}"))?;
        let root_name = xml.root_element().tag_name().name();
        if matches!(
            root_name,
            "akomaNtoso"
                | "act"
                | "bill"
                | "debate"
                | "judgment"
                | "doc"
                | "statement"
                | "amendment"
                | "amendmentList"
                | "officialGazette"
                | "portion"
                | "body"
                | "mainBody"
                | "judgmentBody"
                | "debateBody"
                | "portionBody"
                | "article"
                | "section"
        ) {
            super::akoma_ntoso::parse_akoma_ntoso(source)
        } else {
            parse_egov_xml(source)
        }
    } else {
        parse_structured(source)
    }
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

fn write_egov_items(out: &mut String, items: &[LawItem], depth: usize) {
    for (idx, item) in items.iter().enumerate() {
        let (tag, title_tag, sentence_tag) = match depth {
            0 => ("Item", "ItemTitle", "ItemSentence"),
            1 => ("Subitem1", "Subitem1Title", "Subitem1Sentence"),
            2 => ("Subitem2", "Subitem2Title", "Subitem2Sentence"),
            3 => ("Subitem3", "Subitem3Title", "Subitem3Sentence"),
            _ => ("Subitem4", "Subitem4Title", "Subitem4Sentence"),
        };
        let _ = writeln!(out, "<{tag} Num=\"{}\">", idx + 1);
        if !item.title.trim().is_empty() {
            let _ = writeln!(
                out,
                "<{title_tag}>{}</{title_tag}>",
                escape_xml(item.title.trim())
            );
        }
        let _ = writeln!(
            out,
            "<{sentence_tag}><Sentence>{}</Sentence></{sentence_tag}>",
            escape_xml(item.text.trim())
        );
        if !item.subitems.is_empty() {
            write_egov_items(out, &item.subitems, (depth + 1).min(4));
        }
        let _ = writeln!(out, "</{tag}>");
    }
}

/// Export any supported legal document (e-Gov XML, Akoma Ntoso XML, or YAML/JSON) to e-Gov XML.
pub fn export_law_egov_xml(source: &str) -> Result<String, String> {
    let doc = parse_any_law(source)?;
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Law>\n");
    if let Some(law_num) = doc
        .law_num
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(out, "<LawNum>{}</LawNum>", escape_xml(law_num));
    }
    out.push_str("<LawBody>\n");
    if let Some(title) = doc
        .title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = writeln!(out, "<LawTitle>{}</LawTitle>", escape_xml(title));
    }
    out.push_str("<MainProvision>\n");

    let mut active_chapter: Option<&str> = None;
    for (a_idx, article) in doc.articles.iter().enumerate() {
        let chapter = article
            .section_headings
            .last()
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty());
        if chapter != active_chapter {
            if active_chapter.is_some() {
                out.push_str("</Chapter>\n");
            }
            if let Some(ch) = chapter {
                out.push_str("<Chapter>\n");
                let _ = writeln!(
                    out,
                    "<ChapterTitle>{}</ChapterTitle>",
                    escape_xml(ch.trim())
                );
            }
            active_chapter = chapter;
        }
        let num = if article.num.trim().is_empty() {
            (a_idx + 1).to_string()
        } else {
            article.num.trim().to_owned()
        };
        let _ = writeln!(out, "<Article Num=\"{}\">", escape_xml(&num));
        if !article.caption.trim().is_empty() {
            let _ = writeln!(
                out,
                "<ArticleCaption>{}</ArticleCaption>",
                escape_xml(article.caption.trim())
            );
        }
        let art_title = if article.title.trim().is_empty() {
            format!("Article {num}")
        } else {
            article.title.trim().to_owned()
        };
        let _ = writeln!(
            out,
            "<ArticleTitle>{}</ArticleTitle>",
            escape_xml(&art_title)
        );
        for (p_idx, para) in article.paragraphs.iter().enumerate() {
            let _ = writeln!(out, "<Paragraph Num=\"{}\">", p_idx + 1);
            if !para.num_label.trim().is_empty() {
                let _ = writeln!(
                    out,
                    "<ParagraphNum>{}</ParagraphNum>",
                    escape_xml(para.num_label.trim())
                );
            }
            let _ = writeln!(
                out,
                "<ParagraphSentence><Sentence>{}</Sentence></ParagraphSentence>",
                escape_xml(para.text.trim())
            );
            if !para.items.is_empty() {
                write_egov_items(&mut out, &para.items, 0);
            }
            out.push_str("</Paragraph>\n");
        }
        out.push_str("</Article>\n");
    }
    if active_chapter.is_some() {
        out.push_str("</Chapter>\n");
    }
    out.push_str("</MainProvision>\n</LawBody>\n</Law>\n");
    Ok(out)
}

fn write_akn_items(out: &mut String, items: &[LawItem], parent_eid: &str) {
    for (idx, item) in items.iter().enumerate() {
        let eid = format!("{parent_eid}_point_{}", idx + 1);
        let _ = writeln!(out, "<point eId=\"{}\">", escape_xml(&eid));
        if !item.title.trim().is_empty() {
            let _ = writeln!(out, "<num>{}</num>", escape_xml(item.title.trim()));
        }
        if item.subitems.is_empty() {
            let _ = writeln!(
                out,
                "<content><p>{}</p></content>",
                escape_xml(item.text.trim())
            );
        } else {
            if !item.text.trim().is_empty() {
                let _ = writeln!(
                    out,
                    "<intro><p>{}</p></intro>",
                    escape_xml(item.text.trim())
                );
            }
            write_akn_items(out, &item.subitems, &eid);
        }
        out.push_str("</point>\n");
    }
}

/// Export any supported legal document (e-Gov XML, Akoma Ntoso XML, or YAML/JSON) to Akoma Ntoso 3.0 XML.
pub fn export_law_akoma_ntoso_xml(source: &str) -> Result<String, String> {
    let doc = parse_any_law(source)?;
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<akomaNtoso xmlns=\"http://docs.oasis-open.org/legaldocml/ns/akn/3.0\">\n<act name=\"law\">\n",
    );
    out.push_str("<meta><identification source=\"#sorane-mark\">\n<FRBRWork>");
    out.push_str("<FRBRthis value=\"/akn/law\"/><FRBRuri value=\"/akn/law\"/>");
    if let Some(law_num) = doc
        .law_num
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let _ = write!(out, "<FRBRnumber value=\"{}\"/>", escape_xml(law_num));
    }
    out.push_str("</FRBRWork>\n<FRBRExpression>");
    out.push_str("<FRBRthis value=\"/akn/law/main\"/><FRBRuri value=\"/akn/law/main\"/>");
    out.push_str("</FRBRExpression>\n<FRBRManifestation>");
    out.push_str("<FRBRthis value=\"/akn/law/main.xml\"/><FRBRuri value=\"/akn/law/main.xml\"/>");
    out.push_str("</FRBRManifestation>\n</identification></meta>\n");

    if doc.title.is_some() || doc.law_num.is_some() {
        out.push_str("<preface><p>");
        if let Some(title) = doc
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let _ = write!(out, "<docTitle>{}</docTitle>", escape_xml(title));
        }
        if let Some(law_num) = doc
            .law_num
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let _ = write!(out, "<docNumber>{}</docNumber>", escape_xml(law_num));
        }
        out.push_str("</p></preface>\n");
    }

    out.push_str("<body>\n");
    let mut used_eids = std::collections::BTreeSet::new();
    let mut active_chapter: Option<&str> = None;
    for (a_idx, article) in doc.articles.iter().enumerate() {
        let chapter = article
            .section_headings
            .last()
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty());
        if chapter != active_chapter {
            if active_chapter.is_some() {
                out.push_str("</chapter>\n");
            }
            if let Some(ch) = chapter {
                let ch_eid = format!("chp_{}", a_idx + 1);
                let _ = writeln!(out, "<chapter eId=\"{ch_eid}\">");
                let _ = writeln!(out, "<heading>{}</heading>", escape_xml(ch.trim()));
            }
            active_chapter = chapter;
        }
        let base_eid = stable_article_id(article, a_idx);
        let mut eid = base_eid.clone();
        let mut suffix = 2usize;
        while !used_eids.insert(eid.clone()) {
            eid = format!("{base_eid}_{suffix}");
            suffix += 1;
        }
        let _ = writeln!(out, "<article eId=\"{}\">", escape_xml(&eid));
        let num_text = if !article.title.trim().is_empty() {
            article.title.trim().to_owned()
        } else if !article.num.trim().is_empty() {
            article.num.trim().to_owned()
        } else {
            format!("Article {}", a_idx + 1)
        };
        let _ = writeln!(out, "<num>{}</num>", escape_xml(&num_text));
        if !article.caption.trim().is_empty() {
            let _ = writeln!(
                out,
                "<heading>{}</heading>",
                escape_xml(article.caption.trim())
            );
        }
        for (p_idx, para) in article.paragraphs.iter().enumerate() {
            let p_eid = format!("{eid}_para_{}", p_idx + 1);
            let _ = writeln!(out, "<paragraph eId=\"{}\">", escape_xml(&p_eid));
            if !para.num_label.trim().is_empty() {
                let _ = writeln!(out, "<num>{}</num>", escape_xml(para.num_label.trim()));
            }
            if para.items.is_empty() {
                let _ = writeln!(
                    out,
                    "<content><p>{}</p></content>",
                    escape_xml(para.text.trim())
                );
            } else {
                if !para.text.trim().is_empty() {
                    let _ = writeln!(
                        out,
                        "<intro><p>{}</p></intro>",
                        escape_xml(para.text.trim())
                    );
                }
                write_akn_items(&mut out, &para.items, &p_eid);
            }
            out.push_str("</paragraph>\n");
        }
        out.push_str("</article>\n");
    }
    if active_chapter.is_some() {
        out.push_str("</chapter>\n");
    }
    out.push_str("</body>\n</act>\n</akomaNtoso>\n");
    Ok(out)
}

/// Export a legal document to the requested XML standard.
pub fn export_law_xml(source: &str, format: LawXmlFormat) -> Result<String, String> {
    match format {
        LawXmlFormat::EGov => export_law_egov_xml(source),
        LawXmlFormat::AkomaNtoso => export_law_akoma_ntoso_xml(source),
    }
}

fn flatten_item_text(out: &mut String, items: &[LawItem], depth: usize) {
    let indent = "  ".repeat(depth + 1);
    for item in items {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&indent);
        if !item.title.trim().is_empty() {
            out.push_str(item.title.trim());
            out.push(' ');
        }
        out.push_str(item.text.trim());
        if !item.subitems.is_empty() {
            flatten_item_text(out, &item.subitems, depth + 1);
        }
    }
}

fn article_plain_text(article: &LawArticle) -> String {
    let mut out = String::new();
    for para in &article.paragraphs {
        if !out.is_empty() {
            out.push('\n');
        }
        if !para.num_label.trim().is_empty() {
            out.push_str(para.num_label.trim());
            out.push(' ');
        }
        out.push_str(para.text.trim());
        if !para.items.is_empty() {
            flatten_item_text(&mut out, &para.items, 0);
        }
    }
    out
}

/// Compare two legal documents (e-Gov XML, Akoma Ntoso XML, or YAML/JSON) and emit
/// YAML compatible with the `amendment` (新旧対照表) fenced block.
///
/// Returns an empty string when both documents have identical article text.
pub fn diff_laws_to_amendment(before_source: &str, after_source: &str) -> Result<String, String> {
    let before = parse_any_law(before_source)?;
    let after = parse_any_law(after_source)?;

    let key_for = |art: &LawArticle, idx: usize| -> String {
        let id = stable_article_id(art, idx);
        if !art.num.trim().is_empty() {
            format!(
                "num:{}",
                crate::analysis::spec_extract::sanitize_anchor_token(&art.num)
            )
        } else {
            id
        }
    };

    let mut before_order: Vec<String> = Vec::with_capacity(before.articles.len());
    let mut before_map: std::collections::BTreeMap<String, (&LawArticle, String)> =
        std::collections::BTreeMap::new();
    for (idx, art) in before.articles.iter().enumerate() {
        let k = key_for(art, idx);
        if let std::collections::btree_map::Entry::Vacant(e) = before_map.entry(k) {
            before_order.push(e.key().clone());
            e.insert((art, article_plain_text(art)));
        }
    }

    let mut after_order: Vec<String> = Vec::with_capacity(after.articles.len());
    let mut after_map: std::collections::BTreeMap<String, (&LawArticle, String)> =
        std::collections::BTreeMap::new();
    for (idx, art) in after.articles.iter().enumerate() {
        let k = key_for(art, idx);
        if let std::collections::btree_map::Entry::Vacant(e) = after_map.entry(k) {
            after_order.push(e.key().clone());
            e.insert((art, article_plain_text(art)));
        }
    }

    let mut items: Vec<(String, String, String, &'static str)> = Vec::new();
    for k in &before_order {
        let (b_art, b_text) = &before_map[k];
        let heading = format_article_heading(b_art);
        match after_map.get(k) {
            Some((a_art, a_text)) => {
                let a_heading = format_article_heading(a_art);
                if b_text != a_text || heading != a_heading {
                    items.push((
                        if a_heading.is_empty() {
                            heading
                        } else {
                            a_heading
                        },
                        b_text.clone(),
                        a_text.clone(),
                        "modified",
                    ));
                }
            }
            None => {
                items.push((heading, b_text.clone(), String::new(), "removed"));
            }
        }
    }
    for k in &after_order {
        if before_map.contains_key(k) {
            continue;
        }
        let (a_art, a_text) = &after_map[k];
        items.push((
            format_article_heading(a_art),
            String::new(),
            a_text.clone(),
            "added",
        ));
    }

    if items.is_empty() {
        return Ok(String::new());
    }

    let title = after
        .title
        .as_deref()
        .or(before.title.as_deref())
        .unwrap_or("Amendment Comparison");
    let mut yaml = String::new();
    let _ = writeln!(
        yaml,
        "title: {}",
        serde_json::to_string(title).map_err(|e| e.to_string())?
    );
    yaml.push_str("order: after-first\nitems:\n");
    for (article, before_text, after_text, note) in items {
        let _ = writeln!(
            yaml,
            "  - article: {}",
            serde_json::to_string(&article).map_err(|e| e.to_string())?
        );
        let _ = writeln!(
            yaml,
            "    before: {}",
            serde_json::to_string(&before_text).map_err(|e| e.to_string())?
        );
        let _ = writeln!(
            yaml,
            "    after: {}",
            serde_json::to_string(&after_text).map_err(|e| e.to_string())?
        );
        let _ = writeln!(
            yaml,
            "    note: {}",
            serde_json::to_string(note).map_err(|e| e.to_string())?
        );
    }
    Ok(yaml)
}
