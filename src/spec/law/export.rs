// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use crate::fence::parse_xml;
use crate::spec::akoma_ntoso;

use super::{
    LawArticle, LawDoc, LawItem, MAX_XML_NODES, format_article_heading, parse_egov_xml,
    parse_structured, stable_article_id,
};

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
            akoma_ntoso::parse_akoma_ntoso(source)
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
