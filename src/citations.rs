// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{HashMap, HashSet};

use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};

use crate::{
    Diagnostic, DiagnosticKind, Metadata, RenderOptions, bibliography,
    inline::{Span, SpannedEvent, TextRun, escape},
};

#[derive(Clone, Copy, Default, PartialEq)]
enum Style {
    #[default]
    Numeric,
    AuthorYear,
    Sist,
    Custom,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum BibSort {
    #[default]
    CitationOrder,
    Author,
}

pub(crate) struct Input {
    pub(crate) offset: usize,
    pub(crate) event_start: Option<usize>,
    pub(crate) info: String,
    pub(crate) source: String,
    external: bool,
}

#[derive(Default)]
pub(crate) struct Plan {
    pub(crate) inputs: Vec<Input>,
    style: Style,
    sort: BibSort,
    pub(crate) cited: Vec<String>,
    narrative_candidates: Vec<String>,
    preview: bool,
    missing_external: bool,
    missing_csl: bool,
    custom_csl: Option<String>,
}

impl Plan {
    // Both native rendering and the split Wasm loader use the selected event
    // stream. Raw examples and hidden editions must never trigger a module load.
    pub(crate) fn new(
        events: &[SpannedEvent<'_>],
        source: &str,
        metadata: Option<&Metadata>,
        options: &RenderOptions,
        original: impl Fn(usize) -> usize,
    ) -> Self {
        let field = |key| metadata?.values.get(key)?.as_str();
        let raw_style = field("citation_style").unwrap_or("").trim();
        let raw_csl = field("csl").map(str::trim).filter(|s| !s.is_empty());
        let (style, custom_csl, missing_csl) = if let Some(csl_key) = raw_csl {
            match options.csl_styles.get(csl_key) {
                Some(xml) => (Style::Custom, Some(xml.clone()), false),
                None => (Style::Custom, None, true),
            }
        } else if let Some(xml) = options.csl_styles.get(raw_style) {
            (Style::Custom, Some(xml.clone()), false)
        } else if raw_style.to_ascii_lowercase().ends_with(".csl") {
            (Style::Custom, None, true)
        } else {
            let st = match raw_style.to_ascii_lowercase().as_str() {
                "apa" => Style::AuthorYear,
                "sist02" | "sist-02" | "sist" => Style::Sist,
                _ => Style::Numeric,
            };
            (st, None, false)
        };
        let sort = match field("bibliography_sort")
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "author" | "author-year" | "alphabetical" => BibSort::Author,
            _ => BibSort::CitationOrder,
        };
        let mut plan = Self {
            style,
            sort,
            missing_csl,
            custom_csl,
            ..Self::default()
        };
        if source.contains('@') {
            let (bracket_cited, narrative_cited) = collect_citations(events, source);
            plan.cited = bracket_cited;
            plan.narrative_candidates = narrative_cited;
        }
        let has_any_cite = !plan.cited.is_empty() || !plan.narrative_candidates.is_empty();
        for (index, (event, range)) in events.iter().enumerate() {
            let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event else {
                continue;
            };
            let mut words = info.split_whitespace();
            let lang = words.next().unwrap_or_default();
            if lang == bibliography::LEGACY && source[..range.start].trim().is_empty() {
                return Self::default();
            }
            if !bibliography::is_academic_fence(lang) {
                continue;
            }
            let is_preview = match words.next() {
                Some("preview") if lang != "bib" && source[..range.start].trim().is_empty() => true,
                None if has_any_cite => false,
                _ => continue,
            };
            let mut content = String::new();
            for (event, _) in &events[index + 1..] {
                match event {
                    Event::Text(text) => content.push_str(text),
                    Event::End(TagEnd::CodeBlock) => break,
                    _ => {}
                }
            }
            if !is_preview
                && plan.cited.is_empty()
                && !plan
                    .narrative_candidates
                    .iter()
                    .any(|k| content.contains(k.as_str()))
            {
                continue;
            }
            let info = if is_preview {
                plan.preview = true;
                info.to_string()
            } else {
                preview_info(lang)
            };
            plan.inputs.push(Input {
                offset: original(range.start),
                event_start: Some(range.start),
                info,
                source: content,
                external: false,
            });
            if plan.preview {
                break;
            }
        }
        if !plan.preview
            && has_any_cite
            && let Some(path) = field("bibliography")
        {
            let language = match path
                .rsplit('.')
                .next()
                .map(str::to_ascii_lowercase)
                .as_deref()
            {
                Some("bib" | "bibtex") => Some("bibtex"),
                Some("json") => Some("csl-json"),
                _ => None,
            };
            if let (Some(lang), Some(text)) = (language, options.bibliographies.get(path)) {
                // Front matter precedes all real fences. Offset zero belongs to
                // the declaration and is never an offset in the host's file.
                plan.inputs.insert(
                    0,
                    Input {
                        offset: 0,
                        event_start: None,
                        info: preview_info(lang),
                        source: text.clone(),
                        external: true,
                    },
                );
            } else {
                plan.missing_external = true;
            }
        }
        if style == Style::AuthorYear {
            for input in &mut plan.inputs {
                input.info.push_str(" citation=apa");
            }
        }
        plan
    }

    pub(crate) fn load(
        self,
        mut render: impl FnMut(&Input) -> Option<Result<String, crate::FenceError>>,
        diagnostics: &mut Vec<Diagnostic>,
    ) -> Citations {
        let mut result = Citations {
            style: self.style,
            declared: self.missing_external || self.missing_csl || !self.inputs.is_empty(),
            auto_heading: !self.preview,
            ..Citations::default()
        };
        if self.missing_external {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::InvalidBibliography,
                offset: 0,
                message: Some(
                    "referenced bibliography file is missing from RenderOptions.bibliographies"
                        .into(),
                ),
            });
        }
        if self.missing_csl {
            diagnostics.push(Diagnostic {
                kind: DiagnosticKind::InvalidBibliography,
                offset: 0,
                message: Some(
                    "referenced CSL style is missing from RenderOptions.csl_styles".into(),
                ),
            });
        }
        let mut records = HashMap::new();
        let has_bracket_cite = !self.cited.is_empty();
        let mut order = self.cited;
        for cand in self.narrative_candidates {
            if !order.contains(&cand) {
                order.push(cand);
            }
        }
        let custom_csl = self.custom_csl.as_deref();
        let mut input_entries: Vec<(usize, Vec<String>)> = Vec::new();
        for input in self.inputs {
            let rendered_res = if let Some(csl_xml) = custom_csl {
                #[cfg(feature = "references")]
                {
                    let lang = input.info.split_whitespace().next().unwrap_or("bibtex");
                    Some(
                        crate::academic::render_with_csl(
                            &input.source,
                            lang,
                            &input.info,
                            Some(csl_xml),
                        )
                        .map_err(|msg| crate::FenceError {
                            language: lang.to_owned(),
                            message: msg,
                        }),
                    )
                }
                #[cfg(not(feature = "references"))]
                {
                    let _ = csl_xml;
                    render(&input)
                }
            } else {
                render(&input)
            };
            let rendered = match rendered_res {
                Some(Ok(html)) => bibliography::read_rendered(&html),
                Some(Err(err)) => {
                    diagnostics.push(Diagnostic {
                        kind: if input.external {
                            DiagnosticKind::InvalidBibliography
                        } else {
                            DiagnosticKind::InvalidFence
                        },
                        offset: input.offset,
                        message: Some(err.to_string()),
                    });
                    continue;
                }
                None => None,
            };
            let Some(entries) = rendered else {
                diagnostics.push(Diagnostic {
                    kind: if input.external {
                        DiagnosticKind::InvalidBibliography
                    } else {
                        DiagnosticKind::InvalidFence
                    },
                    offset: input.offset,
                    message: Some("bibliography source produced no entries".into()),
                });
                continue;
            };
            let entry_ids: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
            if let Some(pos) = input.event_start {
                input_entries.push((pos, entry_ids.clone()));
            }
            if self.preview {
                order = entry_ids;
            }
            for entry in entries {
                let id = entry.id.clone();
                if records.insert(id.clone(), Some(entry)).is_some() {
                    records.insert(id.clone(), None);
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::InvalidBibliography,
                        offset: input.offset,
                        message: Some(format!("duplicate bibliography entry {id:?}")),
                    });
                }
            }
        }
        let mut selected: Vec<(String, bibliography::Entry)> = Vec::new();
        let mut seen_ids = HashSet::new();
        for id in order {
            if !seen_ids.insert(id.clone()) {
                continue;
            }
            let Some(Some(entry)) = records.remove(&id) else {
                continue;
            };
            selected.push((id, entry));
        }
        let selected_ids: HashSet<&str> = selected.iter().map(|(id, _)| id.as_str()).collect();
        for (pos, entry_ids) in input_entries {
            if self.preview
                || has_bracket_cite
                || entry_ids
                    .iter()
                    .any(|id| selected_ids.contains(id.as_str()))
            {
                result.consumed.insert(pos);
            }
        }
        if self.sort == BibSort::Author {
            selected.sort_by(|(id_a, a), (id_b, b)| {
                let ka = a
                    .author_year
                    .as_deref()
                    .unwrap_or(id_a.as_str())
                    .to_ascii_lowercase();
                let kb = b
                    .author_year
                    .as_deref()
                    .unwrap_or(id_b.as_str())
                    .to_ascii_lowercase();
                ka.cmp(&kb).then_with(|| id_a.cmp(id_b))
            });
        }
        // Disambiguate identical author-year labels (e.g. "Smith, 2024a", "Smith, 2024b").
        let mut ay_counts: HashMap<String, usize> = HashMap::new();
        if self.style == Style::AuthorYear {
            for (_, entry) in &selected {
                if let Some(ay) = entry.author_year.as_deref() {
                    *ay_counts.entry(ay.to_owned()).or_insert(0) += 1;
                }
            }
        }
        let mut ay_seen: HashMap<String, usize> = HashMap::new();
        for (id, entry) in selected {
            let n = result.entries.len() + 1;
            let mut year = entry.year.clone().unwrap_or_else(|| "n.d.".to_owned());
            let author = entry.author.clone().unwrap_or_default();
            let label = match self.style {
                Style::Numeric | Style::Custom => n.to_string(),
                Style::Sist => format!("{n})"),
                Style::AuthorYear => {
                    let base = entry.author_year.unwrap_or_else(|| format!("{id}, n.d."));
                    if ay_counts.get(&base).copied().unwrap_or(0) > 1 {
                        let occ = ay_seen.entry(base.clone()).or_insert(0);
                        let suffix = disambig_suffix(*occ);
                        *occ += 1;
                        year.push_str(&suffix);
                        format!("{base}{suffix}")
                    } else {
                        base
                    }
                }
            };
            result.numbers.insert(id.clone(), n);
            result.labels.insert(id.clone(), label);
            if !author.is_empty() {
                result.authors.insert(id.clone(), author);
            }
            result.years.insert(id.clone(), year);
            result.entries.push((id, entry.description));
        }
        result
    }
}

fn disambig_suffix(index: usize) -> String {
    let mut n = index;
    let mut chars = Vec::new();
    loop {
        chars.push((b'a' + (n % 26) as u8) as char);
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    chars.into_iter().rev().collect()
}

fn preview_info(language: &str) -> String {
    if language == "csl-json" {
        "csl-json preview"
    } else {
        "bibtex preview"
    }
    .into()
}

fn collect_citations(mut events: &[SpannedEvent<'_>], source: &str) -> (Vec<String>, Vec<String>) {
    let mut bracket_keys = Vec::new();
    let mut narrative_keys = Vec::new();
    let mut literal = 0usize;
    while let Some(((event, _), rest)) = events.split_first() {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. } | Tag::Link { .. }) => literal += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::Image | TagEnd::Link) => literal -= 1,
            Event::Text(_) if literal == 0 => {
                let (run, count) = TextRun::read(events, source);
                for span in run.spans() {
                    match span {
                        Span::Citation(raw, _) => {
                            bracket_keys.extend(items(raw).map(|it| it.key.to_owned()));
                        }
                        Span::NarrativeCitation(raw) => {
                            narrative_keys.push(raw[1..].to_owned());
                        }
                        _ => {}
                    }
                }
                events = &events[count..];
                continue;
            }
            _ => {}
        }
        events = rest;
    }
    (bracket_keys, narrative_keys)
}

pub(crate) struct CitationItemParts<'a> {
    pub(crate) prefix: &'a str,
    pub(crate) suppress_author: bool,
    pub(crate) key: &'a str,
    pub(crate) locator: &'a str,
}

// Only called with the bracketed groups recognized by inline::TextRun.
fn items(raw: &str) -> impl Iterator<Item = CitationItemParts<'_>> {
    raw[1..raw.len() - 1].split(';').map(|part| {
        let trimmed = part.trim();
        let Some(at_pos) = trimmed.find('@') else {
            return CitationItemParts {
                prefix: "",
                suppress_author: false,
                key: trimmed,
                locator: "",
            };
        };
        let (before_at, from_at) = trimmed.split_at(at_pos);
        let (prefix, suppress_author) = if let Some(stripped) = before_at.strip_suffix('-') {
            (stripped, true)
        } else {
            (before_at, false)
        };
        let after_at = &from_at[1..];
        let (key, locator) = after_at.split_at(after_at.find(',').unwrap_or(after_at.len()));
        CitationItemParts {
            prefix,
            suppress_author,
            key,
            locator,
        }
    })
}

pub(crate) fn citation_keys(raw: &str) -> Vec<String> {
    items(raw).map(|it| it.key.to_owned()).collect()
}

#[derive(Default)]
pub(crate) struct Citations {
    style: Style,
    labels: HashMap<String, String>,
    numbers: HashMap<String, usize>,
    authors: HashMap<String, String>,
    years: HashMap<String, String>,
    pub(crate) declared: bool,
    pub(crate) entries: Vec<(String, String)>,
    pub(crate) consumed: HashSet<usize>,
    pub(crate) auto_heading: bool,
}

impl Citations {
    pub(crate) fn contains_key(&self, key: &str) -> bool {
        self.labels.contains_key(key)
    }

    pub(crate) fn format_narrative(&self, key: &str, links: bool) -> String {
        let Some(label) = self.labels.get(key) else {
            return if links {
                escape(&format!("@{key}"))
            } else {
                format!("@{key}")
            };
        };
        let author = self.authors.get(key).map(String::as_str).unwrap_or("");
        let year = self.years.get(key).map(String::as_str).unwrap_or(label);
        let link = |text: &str| {
            if links {
                format!("<a href=\"#sorane-bib-{key}\">{}</a>", escape(text))
            } else {
                text.to_owned()
            }
        };
        match self.style {
            Style::AuthorYear => {
                if !author.is_empty() {
                    let prefix = if links {
                        escape(author)
                    } else {
                        author.to_owned()
                    };
                    format!("{prefix} ({})", link(year))
                } else {
                    format!("({})", link(label))
                }
            }
            Style::Numeric | Style::Custom => {
                if !author.is_empty() {
                    let prefix = if links {
                        escape(author)
                    } else {
                        author.to_owned()
                    };
                    format!("{prefix} [{}]", link(label))
                } else {
                    format!("[{}]", link(label))
                }
            }
            Style::Sist => {
                if !author.is_empty() {
                    let prefix = if links {
                        escape(author)
                    } else {
                        author.to_owned()
                    };
                    format!("{prefix} {}", link(label))
                } else {
                    link(label)
                }
            }
        }
    }

    pub(crate) fn format(&self, raw: &str, links: bool) -> (String, bool) {
        let mut unresolved = false;
        let mut matched = false;
        let parsed: Vec<CitationItemParts<'_>> = items(raw).collect();
        if matches!(self.style, Style::Numeric | Style::Custom) {
            let resolved: Vec<Option<(usize, String)>> = parsed
                .iter()
                .map(|it| {
                    let num = *self.numbers.get(it.key)?;
                    if !it.prefix.is_empty() || !it.locator.is_empty() {
                        return None;
                    }
                    Some((num, it.key.to_owned()))
                })
                .collect();
            if parsed.len() >= 3 && resolved.iter().all(Option::is_some) {
                let mut pairs: Vec<(usize, String)> = resolved.into_iter().flatten().collect();
                pairs.sort_by_key(|(n, _)| *n);
                pairs.dedup_by_key(|(n, _)| *n);
                let mut groups: Vec<String> = Vec::new();
                let mut i = 0;
                while i < pairs.len() {
                    let mut j = i;
                    while j + 1 < pairs.len() && pairs[j + 1].0 == pairs[j].0 + 1 {
                        j += 1;
                    }
                    let fmt_item = |(n, k): &(usize, String)| {
                        if links {
                            format!("<a href=\"#sorane-bib-{k}\">{n}</a>")
                        } else {
                            n.to_string()
                        }
                    };
                    if j - i >= 2 {
                        groups.push(format!("{}–{}", fmt_item(&pairs[i]), fmt_item(&pairs[j])));
                    } else {
                        for pair in &pairs[i..=j] {
                            groups.push(fmt_item(pair));
                        }
                    }
                    i = j + 1;
                }
                return (format!("[{}]", groups.join(", ")), false);
            }
        }
        let parts: Vec<_> = parsed
            .into_iter()
            .map(|it| {
                let Some(full_label) = self.labels.get(it.key) else {
                    unresolved = true;
                    let literal = format!(
                        "{}{}@{}{}",
                        it.prefix,
                        if it.suppress_author { "-" } else { "" },
                        it.key,
                        it.locator
                    );
                    return if links { escape(&literal) } else { literal };
                };
                matched = true;
                let label = if it.suppress_author && self.style == Style::AuthorYear {
                    self.years
                        .get(it.key)
                        .map(String::as_str)
                        .unwrap_or(full_label)
                } else {
                    full_label.as_str()
                };
                let text = format!("{label}{}", it.locator);
                let prefix = if links {
                    escape(it.prefix)
                } else {
                    it.prefix.to_owned()
                };
                let linked = if links {
                    format!("<a href=\"#sorane-bib-{}\">{}</a>", it.key, escape(&text))
                } else {
                    text
                };
                format!("{prefix}{linked}")
            })
            .collect();
        if !matched {
            return (if links { escape(raw) } else { raw.to_owned() }, true);
        }
        let text = match self.style {
            Style::Numeric | Style::Custom => format!("[{}]", parts.join(", ")),
            Style::AuthorYear => format!("({})", parts.join("; ")),
            Style::Sist => parts.join(", "),
        };
        (text, unresolved)
    }
}
