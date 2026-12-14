// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, sync::LazyLock};

use hayagriva::{
    BibliographyDriver, BibliographyRequest, BufWriteFormat, CitationItem, CitationRequest,
    citationberg::{IndependentStyle, json::Item},
    io::from_biblatex_str,
};

use crate::bibliography;

static STYLE: LazyLock<IndependentStyle> = LazyLock::new(|| {
    IndependentStyle::from_xml(include_str!("bibliography.csl"))
        .expect("the bundled Sorane bibliography style is valid CSL")
});

static AUTHOR_YEAR: LazyLock<IndependentStyle> = LazyLock::new(|| {
    IndependentStyle::from_xml(include_str!("author-year.csl"))
        .expect("the bundled author-year style is valid CSL")
});

pub(crate) fn render(source: &str, language: &str, attrs: &str) -> Result<String, String> {
    let author_year = crate::fence::attribute(attrs, "citation").as_deref() == Some("apa");
    let style = if author_year { &*AUTHOR_YEAR } else { &*STYLE };
    let request = BibliographyRequest::new(style, None, &[]);
    macro_rules! drive {
        ($entries:expr) => {{
            let mut driver = BibliographyDriver::new();
            for entry in $entries {
                driver.citation(CitationRequest::from_items(
                    vec![CitationItem::with_entry(entry)],
                    style,
                    &[],
                ));
            }
            driver.finish(request)
        }};
    }
    let rendered = if language == "bibtex" {
        let library = from_biblatex_str(source).map_err(|_| "invalid BibTeX bibliography")?;
        validate_keys(library.keys())?;
        drive!(&library)
    } else {
        let entries: Vec<Item> =
            serde_json::from_str(source).map_err(|_| "invalid CSL-JSON bibliography")?;
        let ids: Vec<_> = entries.iter().filter_map(Item::id).collect();
        if ids.len() != entries.len() {
            return Err("CSL-JSON bibliography entries require an id".into());
        }
        validate_keys(ids.iter().map(|id| id.as_ref()))?;
        drive!(&entries)
    };
    let mut entries = Vec::new();
    for item in rendered
        .bibliography
        .ok_or("CSL style produced no bibliography")?
        .items
    {
        let mut description = String::new();
        item.content
            .write_buf(&mut description, BufWriteFormat::Plain)
            .expect("writing to String cannot fail");
        entries.push((item.key, clean_text(&description)));
    }
    // Both bundled styles preserve the input order and issue exactly one
    // citation per record. Pass the author-year labels through the lazy module.
    let mut labels = Vec::new();
    if author_year {
        for item in rendered.citations {
            let mut text = String::new();
            item.citation
                .write_buf(&mut text, BufWriteFormat::Plain)
                .expect("writing to String cannot fail");
            labels.push(clean_text(&text));
        }
    }
    Ok(bibliography::list_with_labels(&entries, true, &labels))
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
        if seen.len() > 128 {
            return Err("bibliography exceeds 128 entries".into());
        }
    }
    if seen.is_empty() {
        return Err("expected at least one bibliography entry".into());
    }
    Ok(())
}
