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

pub(crate) fn render(source: &str, language: &str) -> Result<String, String> {
    let request = BibliographyRequest::new(&STYLE, None, &[]);
    let rendered = if language == "bibtex" {
        let library = from_biblatex_str(source).map_err(|_| "invalid BibTeX bibliography")?;
        validate_keys(library.keys())?;
        let mut driver = BibliographyDriver::new();
        for entry in &library {
            driver.citation(CitationRequest::from_items(
                vec![CitationItem::with_entry(entry)],
                &STYLE,
                &[],
            ));
        }
        driver.finish(request)
    } else {
        let entries: Vec<Item> =
            serde_json::from_str(source).map_err(|_| "invalid CSL-JSON bibliography")?;
        let ids: Vec<_> = entries.iter().filter_map(Item::id).collect();
        if ids.len() != entries.len() {
            return Err("CSL-JSON bibliography entries require an id".into());
        }
        validate_keys(ids.iter().map(|id| id.as_ref()))?;
        let mut driver = BibliographyDriver::new();
        for entry in &entries {
            driver.citation(CitationRequest::from_items(
                vec![CitationItem::with_entry(entry)],
                &STYLE,
                &[],
            ));
        }
        driver.finish(request)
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
        // Keep the same text when the native and Sites pipelines parse the list.
        let description = description
            .chars()
            .map(|ch| match ch {
                '\r' => '\n',
                '\0'..='\u{8}'
                | '\u{b}'..='\u{c}'
                | '\u{e}'..='\u{1f}'
                | '\u{fffe}'
                | '\u{ffff}' => '\u{fffd}',
                _ => ch,
            })
            .collect();
        entries.push((item.key, description));
    }
    Ok(bibliography::list_html(&entries, true))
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
