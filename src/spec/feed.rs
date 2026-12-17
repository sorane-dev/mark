// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};
use crate::fence::parse_xml;

use super::{Rendered, attribute, nonempty_attr, render_disclosure_view};

struct FeedEntry {
    title: String,
    link: String,
    published: String,
    categories: String,
    summary: String,
}

pub(super) fn render(source: &str, language: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let custom_title = nonempty_attr(attrs, "title");
    let category_filter = attribute(attrs, "category");
    let limit = match attribute(attrs, "limit") {
        Some(raw) => {
            let n: usize = raw
                .trim()
                .parse()
                .map_err(|_| format!("invalid feed limit {raw}"))?;
            if !(1..=200).contains(&n) {
                return Err("expected feed limit between 1 and 200".into());
            }
            n
        }
        None => 50,
    };

    let doc = parse_xml(source, 32_768).map_err(|error| format!("invalid XML feed: {error}"))?;
    let root = doc.root_element();
    let root_name = root.tag_name().name();

    let (format_name, feed_title, feed_link, feed_updated, items) = match root_name {
        "rss" => parse_rss_20(root)?,
        "RDF" => parse_rss_10(root)?,
        "feed" => parse_atom(root)?,
        _ => return Err("expected an RSS (<rss> / <RDF>) or Atom (<feed>) XML document".into()),
    };

    let filtered: Vec<Entry> = items
        .iter()
        .filter(|item| {
            category_filter.as_deref().is_none_or(|want| {
                item.categories
                    .to_ascii_lowercase()
                    .contains(&want.to_ascii_lowercase())
            })
        })
        .take(limit)
        .map(|item| Entry {
            name: item.title.clone(),
            cells: vec![
                Cell::Text(item.published.clone()),
                Cell::Text(item.categories.clone()),
                Cell::Text(item.link.clone()),
                Cell::Text(item.summary.clone()),
            ],
        })
        .collect();

    let mut sections = Vec::new();
    if !filtered.is_empty() {
        sections.push(Section {
            title: "Feed entries".into(),
            columns: vec![
                "Title".into(),
                "Published".into(),
                "Categories".into(),
                "Link".into(),
                "Summary".into(),
            ],
            entries: filtered,
        });
    }

    let heading = custom_title.unwrap_or_else(|| {
        if feed_title.is_empty() {
            format!("{format_name} feed")
        } else {
            feed_title.clone()
        }
    });
    let total_str = items.len().to_string();
    let config = RenderConfig {
        prefix: "spec",
        title: &heading,
        source,
        source_lang: language,
        source_label: source_label_for_lang(language),
        include_source,
    };

    let overview = [
        ("Format", format_name),
        ("Feed title", feed_title.as_str()),
        ("Link", feed_link.as_str()),
        ("Updated", feed_updated.as_str()),
        ("Entries", total_str.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

type ParsedFeedTuple = (&'static str, String, String, String, Vec<FeedEntry>);

fn parse_rss_20(root: roxmltree::Node<'_, '_>) -> Result<ParsedFeedTuple, String> {
    let channel = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "channel")
        .ok_or("RSS 2.0 document missing <channel> element")?;
    let title = child_text(channel, "title");
    let link = child_text(channel, "link");
    let updated =
        child_text(channel, "lastBuildDate").if_empty_then(|| child_text(channel, "pubDate"));

    let mut items = Vec::new();
    for node in channel
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        items.push(parse_rss_item(node));
        if items.len() > 512 {
            return Err("feed preview exceeds 512 items".into());
        }
    }
    Ok(("RSS 2.0", title, link, updated, items))
}

fn parse_rss_10(root: roxmltree::Node<'_, '_>) -> Result<ParsedFeedTuple, String> {
    let channel = root
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == "channel")
        .ok_or("RSS 1.0 RDF document missing <channel> element")?;
    let title = child_text(channel, "title");
    let link = child_text(channel, "link");
    let updated = child_text(channel, "date");

    let mut items = Vec::new();
    for node in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "item")
    {
        items.push(parse_rss_item(node));
        if items.len() > 512 {
            return Err("feed preview exceeds 512 items".into());
        }
    }
    Ok(("RSS 1.0", title, link, updated, items))
}

fn parse_rss_item(node: roxmltree::Node<'_, '_>) -> FeedEntry {
    let title = child_text(node, "title").if_empty_then(|| "(untitled)".into());
    let link = child_text(node, "link");
    let published = child_text(node, "pubDate").if_empty_then(|| child_text(node, "date"));
    let categories = node
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "category")
        .filter_map(|n| n.text().map(str::trim).filter(|t| !t.is_empty()))
        .collect::<Vec<_>>()
        .join(", ");
    let raw_summary = child_text(node, "description").if_empty_then(|| child_text(node, "encoded"));
    let summary = crate::util::truncate_within(&strip_html_tags(&raw_summary), 240);

    FeedEntry {
        title,
        link,
        published,
        categories,
        summary,
    }
}

fn parse_atom(root: roxmltree::Node<'_, '_>) -> Result<ParsedFeedTuple, String> {
    let title = child_text(root, "title");
    let link = atom_link(root);
    let updated = child_text(root, "updated");

    let mut items = Vec::new();
    for node in root
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "entry")
    {
        let entry_title = child_text(node, "title").if_empty_then(|| "(untitled)".into());
        let entry_link = atom_link(node);
        let published = child_text(node, "published").if_empty_then(|| child_text(node, "updated"));
        let categories = node
            .children()
            .filter(|n| n.is_element() && n.tag_name().name() == "category")
            .filter_map(|n| {
                n.attribute("label")
                    .or_else(|| n.attribute("term"))
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
            })
            .collect::<Vec<_>>()
            .join(", ");
        let (raw_summary, summary_is_html) = atom_summary(node);
        let summary_clean = if summary_is_html {
            strip_html_tags(&raw_summary)
        } else {
            raw_summary.split_whitespace().collect::<Vec<_>>().join(" ")
        };
        let summary = crate::util::truncate_within(&summary_clean, 240);

        items.push(FeedEntry {
            title: entry_title,
            link: entry_link,
            published,
            categories,
            summary,
        });
        if items.len() > 512 {
            return Err("feed preview exceeds 512 entries".into());
        }
    }
    Ok(("Atom 1.0", title, link, updated, items))
}

fn node_descendant_text(node: roxmltree::Node<'_, '_>) -> String {
    node.descendants()
        .filter(roxmltree::Node::is_text)
        .filter_map(|d| d.text())
        .collect::<String>()
        .trim()
        .to_owned()
}

fn atom_summary(parent: roxmltree::Node<'_, '_>) -> (String, bool) {
    for name in ["summary", "content"] {
        if let Some(el) = parent
            .children()
            .find(|n| n.is_element() && n.tag_name().name() == name)
        {
            let text = node_descendant_text(el);
            if !text.is_empty() {
                let is_html = el
                    .attribute("type")
                    .is_some_and(|t| t.trim().eq_ignore_ascii_case("html"));
                return (text, is_html);
            }
        }
    }
    (String::new(), false)
}

fn child_text(parent: roxmltree::Node<'_, '_>, name: &str) -> String {
    parent
        .children()
        .find(|n| n.is_element() && n.tag_name().name() == name)
        .map(node_descendant_text)
        .unwrap_or_default()
}

fn atom_link(parent: roxmltree::Node<'_, '_>) -> String {
    let mut fallback = String::new();
    for node in parent
        .children()
        .filter(|n| n.is_element() && n.tag_name().name() == "link")
    {
        let Some(href) = node
            .attribute("href")
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        if node.attribute("rel").is_none_or(|rel| rel == "alternate") {
            return href.to_owned();
        }
        if fallback.is_empty() {
            fallback = href.to_owned();
        }
    }
    fallback
}

fn strip_html_tags(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut plain = String::with_capacity(raw.len());
    let mut prev_space = true;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && bytes
                .get(i + 1)
                .is_some_and(|&b| b.is_ascii_alphabetic() || matches!(b, b'/' | b'!' | b'?'))
            && let Some(tag_end) = find_html_tag_end(raw, i)
        {
            i = tag_end;
            if !prev_space {
                plain.push(' ');
                prev_space = true;
            }
            continue;
        }
        let ch = raw[i..].chars().next().expect("valid utf-8 boundary");
        i += ch.len_utf8();
        if ch.is_whitespace() {
            if !prev_space {
                plain.push(' ');
                prev_space = true;
            }
        } else {
            plain.push(ch);
            prev_space = false;
        }
    }
    plain.trim().to_owned()
}

fn find_html_tag_end(raw: &str, start: usize) -> Option<usize> {
    if raw[start..].starts_with("<!--") {
        return raw[start + 4..].find("-->").map(|rel| start + 4 + rel + 3);
    }
    let bytes = raw.as_bytes();
    let mut quote: Option<u8> = None;
    let mut pos = start + 1;
    while pos < bytes.len() {
        let b = bytes[pos];
        if let Some(q) = quote {
            if b == q {
                quote = None;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b == b'>' {
            return Some(pos + 1);
        }
        pos += 1;
    }
    None
}

trait EmptyFallback {
    fn if_empty_then(self, f: impl FnOnce() -> String) -> String;
}

impl EmptyFallback for String {
    fn if_empty_then(self, f: impl FnOnce() -> String) -> String {
        if self.trim().is_empty() { f() } else { self }
    }
}
