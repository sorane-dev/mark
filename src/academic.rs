// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, sync::LazyLock};

use hayagriva::{
    BibliographyDriver, BibliographyRequest, CitationItem, CitationRequest, ElemChild,
    ElemChildren,
    citationberg::{
        FontStyle, FontVariant, FontWeight, IndependentStyle, TextDecoration, VerticalAlign,
        json::Item,
    },
    io::from_biblatex_str,
};

use crate::{
    bibliography,
    inline::{escape_into, safe_url},
};

const MAX_BIBLIOGRAPHY_ENTRIES: usize = 2_048;
const MAX_CSL_BYTES: usize = 256 * 1024;

static STYLE: LazyLock<IndependentStyle> = LazyLock::new(|| {
    IndependentStyle::from_xml(include_str!("bibliography.csl"))
        .expect("the bundled Sorane bibliography style is valid CSL")
});

static AUTHOR_YEAR: LazyLock<IndependentStyle> = LazyLock::new(|| {
    IndependentStyle::from_xml(include_str!("author-year.csl"))
        .expect("the bundled author-year style is valid CSL")
});

pub(crate) fn render(source: &str, language: &str, attrs: &str) -> Result<String, String> {
    render_with_csl(source, language, attrs, None)
}

pub(crate) fn render_with_csl(
    source: &str,
    language: &str,
    attrs: &str,
    custom_csl: Option<&str>,
) -> Result<String, String> {
    let custom_style = match custom_csl {
        Some(xml) => {
            if xml.len() > MAX_CSL_BYTES {
                return Err("CSL stylesheet exceeds 256 KiB limit".into());
            }
            Some(IndependentStyle::from_xml(xml).map_err(|_| "invalid CSL stylesheet".to_owned())?)
        }
        None => None,
    };
    let author_year_mode = custom_style.is_none()
        && crate::fence::attribute(attrs, "citation").as_deref() == Some("apa");
    let style = custom_style.as_ref().unwrap_or(if author_year_mode {
        &*AUTHOR_YEAR
    } else {
        &*STYLE
    });
    let request = BibliographyRequest::new(style, None, &[]);
    let ay_request = BibliographyRequest::new(&AUTHOR_YEAR, None, &[]);
    macro_rules! drive {
        ($entries:expr, $style:expr, $req:expr) => {{
            let mut driver = BibliographyDriver::new();
            for entry in $entries {
                driver.citation(CitationRequest::from_items(
                    vec![CitationItem::with_entry(entry)],
                    $style,
                    &[],
                ));
            }
            driver.finish($req)
        }};
    }
    let (rendered, ay_rendered) = if language == "bibtex" {
        let library = from_biblatex_str(source).map_err(|_| "invalid BibTeX bibliography")?;
        validate_keys(library.keys())?;
        let main = drive!(&library, style, request);
        let ay = if author_year_mode {
            None
        } else {
            Some(drive!(&library, &AUTHOR_YEAR, ay_request))
        };
        (main, ay)
    } else {
        let entries: Vec<Item> =
            serde_json::from_str(source).map_err(|_| "invalid CSL-JSON bibliography")?;
        let ids: Vec<_> = entries.iter().filter_map(Item::id).collect();
        if ids.len() != entries.len() {
            return Err("CSL-JSON bibliography entries require an id".into());
        }
        validate_keys(ids.iter().map(|id| id.as_ref()))?;
        let main = drive!(&entries, style, request);
        let ay = if author_year_mode {
            None
        } else {
            Some(drive!(&entries, &AUTHOR_YEAR, ay_request))
        };
        (main, ay)
    };
    let mut entries = Vec::new();
    for item in rendered
        .bibliography
        .as_ref()
        .ok_or("CSL style produced no bibliography")?
        .items
        .iter()
    {
        let mut description = String::new();
        write_elem_children_html(&item.content, &mut description);
        entries.push((item.key.clone(), description));
    }
    let ay_source = ay_rendered.as_ref().unwrap_or(&rendered);
    let mut labels = Vec::with_capacity(entries.len());
    let mut authors = Vec::with_capacity(entries.len());
    let mut years = Vec::with_capacity(entries.len());
    for item in &ay_source.citations {
        let mut raw_text = String::new();
        write_elem_children_plain(&item.citation, &mut raw_text);
        let label = clean_text(&raw_text);
        let (author, year) = split_author_year(&label);
        labels.push(label);
        authors.push(author);
        years.push(year);
    }
    Ok(bibliography::list_academic_rich(
        &entries, &labels, &authors, &years,
    ))
}

fn split_author_year(label: &str) -> (String, String) {
    if let Some((author, year)) = label.rsplit_once(", ") {
        (author.trim().to_owned(), year.trim().to_owned())
    } else {
        (String::new(), label.trim().to_owned())
    }
}

fn write_elem_children_plain(children: &ElemChildren, out: &mut String) {
    for child in &children.0 {
        match child {
            ElemChild::Text(t) => out.push_str(&t.text),
            ElemChild::Elem(e) => write_elem_children_plain(&e.children, out),
            ElemChild::Markup(m) => out.push_str(m),
            ElemChild::Link { text, .. } => out.push_str(&text.text),
            ElemChild::Transparent { .. } => {}
        }
    }
}

fn write_formatted_html(formatting: &hayagriva::Formatting, text: &str, out: &mut String) {
    let mut close: Vec<&str> = Vec::new();
    if formatting.font_style == FontStyle::Italic {
        out.push_str("<i>");
        close.push("</i>");
    }
    if formatting.font_weight == FontWeight::Bold {
        out.push_str("<b>");
        close.push("</b>");
    }
    if formatting.text_decoration == TextDecoration::Underline {
        out.push_str("<u>");
        close.push("</u>");
    }
    match formatting.vertical_align {
        VerticalAlign::Sup => {
            out.push_str("<sup>");
            close.push("</sup>");
        }
        VerticalAlign::Sub => {
            out.push_str("<sub>");
            close.push("</sub>");
        }
        _ => {}
    }
    if formatting.font_variant == FontVariant::SmallCaps {
        out.push_str("<span class=\"sorane-smallcaps\">");
        close.push("</span>");
    }
    escape_into(out, &clean_text(text));
    for tag in close.into_iter().rev() {
        out.push_str(tag);
    }
}

fn write_elem_children_html(children: &ElemChildren, out: &mut String) {
    for child in &children.0 {
        match child {
            ElemChild::Text(t) => write_formatted_html(&t.formatting, &t.text, out),
            ElemChild::Elem(e) => write_elem_children_html(&e.children, out),
            ElemChild::Markup(m) => escape_into(out, &clean_text(m)),
            ElemChild::Link { text, url } => {
                if safe_url(url, false) {
                    out.push_str("<a href=\"");
                    escape_into(out, &clean_text(url));
                    out.push_str("\">");
                    write_formatted_html(&text.formatting, &text.text, out);
                    out.push_str("</a>");
                } else {
                    write_formatted_html(&text.formatting, &text.text, out);
                }
            }
            ElemChild::Transparent { .. } => {}
        }
    }
}

fn clean_text(text: &str) -> String {
    // Keep the same text when the native and Sites pipelines parse the list.
    text.chars()
        .map(|ch| match ch {
            '\r' => '\n',
            '\0'..='\u{8}' | '\u{b}'..='\u{c}' | '\u{e}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {
                '\u{fffd}'
            }
            _ => ch,
        })
        .collect()
}

fn validate_keys<'a>(keys: impl Iterator<Item = &'a str>) -> Result<(), String> {
    let mut seen = HashSet::new();
    for id in keys {
        if !bibliography::valid_id(id) || !seen.insert(id) {
            return Err(
                "expected distinct bibliography ids using letters, digits, _, . or -".into(),
            );
        }
        if seen.len() > MAX_BIBLIOGRAPHY_ENTRIES {
            return Err(format!(
                "bibliography exceeds {MAX_BIBLIOGRAPHY_ENTRIES} entries"
            ));
        }
    }
    if seen.is_empty() {
        return Err("expected at least one bibliography entry".into());
    }
    Ok(())
}
