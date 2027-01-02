// SPDX-License-Identifier: MIT OR Apache-2.0

//! Unified internal intermediate representation for prepared Markdown documents.
//!
//! Centralizes publication preparation, MyST normalization, CommonMark event
//! parsing, citation planning, cross-references, policy collection, heading and
//! directive anchor allocation, and footnote numbering so `render`, `analyze`,
//! `chunk`, split-Wasm fence scanning, and traceability checks stay consistent.

use std::{
    collections::{BTreeMap, HashSet},
    ops::Range,
};

use pulldown_cmark::{CodeBlockKind, Event, Tag, TagEnd};

use crate::{
    Diagnostic, FenceError, Metadata, MetadataError, RenderOptions, SelectedBody,
    analysis::policy::PolicyItem,
    citations::{Citations, Input, Plan},
    crossrefs::CrossRefs,
    inline::SpannedEvent,
    local_links, myst,
    notes::Footnotes,
    publication::Review,
    render::{Anchors, document_events, heading_text, valid_id},
};

pub(crate) struct PreparedSource<'src> {
    pub(crate) raw_source: &'src str,
    pub(crate) metadata: Option<Metadata>,
    pub(crate) body: SelectedBody<'src>,
    pub(crate) review: Review,
}

impl<'src> PreparedSource<'src> {
    pub(crate) fn prepare(
        source: &'src str,
        options: &RenderOptions,
    ) -> Result<Self, MetadataError> {
        let (metadata, body, review) = crate::publication::prepare(source, options, true)?;
        Ok(Self {
            raw_source: source,
            metadata,
            body,
            review,
        })
    }

    pub(crate) fn from_body(
        body: SelectedBody<'src>,
        metadata: Option<Metadata>,
        review: Review,
    ) -> Self {
        let raw_source = match &body.text {
            std::borrow::Cow::Borrowed(s) => *s,
            std::borrow::Cow::Owned(_) => "",
        };
        Self {
            raw_source,
            metadata,
            body,
            review,
        }
    }

    pub(crate) fn normalize(&self) -> NormalizedSource<'_, 'src> {
        NormalizedSource {
            body: &self.body,
            normalized: myst::normalize(&self.body.text),
        }
    }
}

pub(crate) struct NormalizedSource<'n, 'src> {
    pub(crate) body: &'n SelectedBody<'src>,
    pub(crate) normalized: myst::Normalized<'n>,
}

impl<'n, 'src> NormalizedSource<'n, 'src> {
    pub(crate) fn text(&self) -> &str {
        self.normalized.text.as_ref()
    }

    pub(crate) fn original_offset(&self, norm_offset: usize) -> usize {
        self.body.original(self.normalized.original(norm_offset))
    }

    pub(crate) fn original_range(&self, range: &Range<usize>) -> (usize, usize) {
        let body_start = self.normalized.original(range.start);
        let body_end = self.normalized.original_end(range.start, range.end);
        let start = self.body.original(body_start);
        let end = self.body.original_end(body_start, body_end);
        (start, end)
    }

    pub(crate) fn parse_events(&self, review: &Review) -> Result<Vec<SpannedEvent<'_>>, usize> {
        let mut events = document_events(self.text());
        review.mark_events(&mut events, &self.normalized)?;
        Ok(events)
    }
}

pub(crate) struct ResolvedHeading {
    pub(crate) event_start: usize,
    pub(crate) level: u8,
    pub(crate) id: String,
    pub(crate) classes: Vec<String>,
    pub(crate) hidden: bool,
    pub(crate) explicit_id: Option<String>,
    pub(crate) has_heading_attr_id: bool,
    pub(crate) crossref_prefix: Option<String>,
    pub(crate) text: String,
    pub(crate) norm_range: Range<usize>,
}

pub(crate) struct ResolvedDirective {
    pub(crate) event_start: usize,
    pub(crate) id: String,
}

pub(crate) struct AutoReferencesHeading {
    pub(crate) id: String,
    pub(crate) title: &'static str,
}

pub(crate) struct SpecEntityTarget {
    pub(crate) anchor: String,
    pub(crate) label: Option<String>,
}

pub(crate) enum PreparedOutcome<'a> {
    Ready(Box<PreparedDocument<'a>>),
    ReviewSourceFallback { offset: usize },
}

pub(crate) struct PreparedDocument<'a> {
    pub(crate) events: Vec<SpannedEvent<'a>>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) cited_keys: HashSet<String>,
    pub(crate) citations: Citations,
    pub(crate) crossrefs: CrossRefs,
    pub(crate) policies: Vec<(PolicyItem, Range<usize>)>,
    pub(crate) policy_titles: BTreeMap<String, String>,
    pub(crate) spec_entities: BTreeMap<(String, String), SpecEntityTarget>,
    pub(crate) anchors: Anchors,
    pub(crate) footnotes: Footnotes,
    pub(crate) headings: Vec<ResolvedHeading>,
    pub(crate) directives: Vec<ResolvedDirective>,
    pub(crate) auto_references_heading: Option<AutoReferencesHeading>,
}

impl<'a> PreparedDocument<'a> {
    pub(crate) fn build<'src>(
        normalized_source: &'a NormalizedSource<'a, 'src>,
        metadata: Option<&Metadata>,
        review: &Review,
        options: &RenderOptions,
        collect_policy_items: bool,
        load_citation_fence: impl FnMut(&Input) -> Option<Result<String, FenceError>>,
    ) -> PreparedOutcome<'a> {
        let mut events = match normalized_source.parse_events(review) {
            Ok(events) => events,
            Err(offset) => return PreparedOutcome::ReviewSourceFallback { offset },
        };

        let source = normalized_source.text();
        let mut diagnostics = Vec::new();
        let plan = Plan::new(&events, source, metadata, options, |offset| {
            normalized_source.original_offset(offset)
        });
        let cited_keys: HashSet<String> = plan.cited.iter().cloned().collect();
        let citations = plan.load(load_citation_fence, &mut diagnostics);
        let mut crossrefs = CrossRefs::collect(&mut events, source, metadata);
        for algo in &normalized_source.normalized.algorithms {
            crossrefs.register_directive_label("algo", &algo.id, algo.title.as_deref());
        }
        for ex in &normalized_source.normalized.examples {
            crossrefs.register_directive_label("ex", &ex.id, ex.title.as_deref());
        }
        for thm in &normalized_source.normalized.theorems {
            let prefix = match thm.kind {
                "lemma" => "lem",
                "proposition" => "prop",
                "corollary" => "cor",
                _ => "thm",
            };
            crossrefs.register_directive_label(prefix, &thm.id, thm.title.as_deref());
        }
        for (idx, (event, range)) in events.iter().enumerate() {
            if let Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) = event
                && info.split_whitespace().next() == Some(crate::myst::MATH)
                && normalized_source.normalized.is_generated_fence(range.start)
            {
                let mut content = String::new();
                for (inner, _) in &events[idx + 1..] {
                    match inner {
                        Event::Text(t) => content.push_str(t),
                        Event::End(TagEnd::CodeBlock) => break,
                        _ => {}
                    }
                }
                let opts = crate::myst::Options::read(&content);
                if let Some(label) = opts.label
                    && label.starts_with("eq:")
                {
                    crossrefs.register_directive_label("eq", label, None);
                }
            }
        }

        let mut policies = Vec::new();
        let mut policy_titles = BTreeMap::new();
        crate::analysis::policy::for_each_policy_fence(&events, |items, range| {
            for item in items {
                policy_titles
                    .entry(item.id.clone())
                    .or_insert_with(|| item.title.clone());
                if collect_policy_items {
                    policies.push((item, range.clone()));
                }
            }
        });
        let mut spec_entities = collect_spec_entities(&events);
        for ((prefix, id), target) in &spec_entities {
            if prefix == "algo" {
                crossrefs.register_directive_label("algo", id, target.label.as_deref());
            }
        }
        for req in &normalized_source.normalized.requirements {
            let anchor = crate::analysis::spec_extract::entity_anchor_id("requirement", &req.id);
            spec_entities
                .entry(("req".to_owned(), req.id.clone()))
                .or_insert(SpecEntityTarget {
                    anchor,
                    label: req.title.clone(),
                });
        }
        for issue in &normalized_source.normalized.issues {
            let anchor = crate::analysis::spec_extract::entity_anchor_id("issue", &issue.id);
            spec_entities
                .entry(("issue".to_owned(), issue.id.clone()))
                .or_insert(SpecEntityTarget {
                    anchor,
                    label: issue.title.clone(),
                });
        }
        for algo in &normalized_source.normalized.algorithms {
            let anchor = crate::analysis::spec_extract::entity_anchor_id("algorithm", &algo.id);
            spec_entities
                .entry(("algo".to_owned(), algo.id.clone()))
                .or_insert(SpecEntityTarget {
                    anchor,
                    label: algo.title.clone(),
                });
        }

        let mut anchors = Anchors::new(
            &events,
            source,
            &normalized_source.normalized,
            options.heading_ids,
        );
        anchors.explicit.extend(crossrefs.ids().cloned());
        for id in policy_titles.keys() {
            anchors
                .used
                .insert(crate::analysis::policy::policy_anchor_id(id));
        }
        for target in spec_entities.values() {
            anchors.used.insert(target.anchor.clone());
        }
        for (id, _) in &citations.entries {
            anchors.used.insert(format!("sorane-bib-{id}"));
        }

        let footnotes = Footnotes::new(&events);

        let mut headings = Vec::new();
        let mut directives = Vec::new();
        let mut pending_heading_label: Option<&str> = None;
        let mut index = 0usize;
        while index < events.len() {
            let (event, range) = &events[index];
            match event {
                Event::Start(Tag::Paragraph) => {
                    if let Some(label) = local_links::heading_label(&events[index..], source) {
                        pending_heading_label = Some(label);
                        index += 3;
                        continue;
                    }
                    index += 1;
                }
                Event::Start(Tag::Heading {
                    level,
                    id,
                    classes,
                    attrs,
                }) => {
                    let end_idx = matching_heading_end(&events, index + 1);
                    let heading_end = events[end_idx].1.end;
                    let mut text = heading_text(
                        &events[index + 1..],
                        source,
                        options,
                        &crossrefs,
                        &citations,
                    );
                    let myst_label = pending_heading_label.take();
                    let explicit = id.as_deref().filter(|id| valid_id(id));
                    let has_heading_attr_id = explicit.is_some();
                    let requested = explicit.or(myst_label);
                    let crossref_prefix = requested
                        .filter(|id| !id.starts_with("sec:"))
                        .and_then(|id| crossrefs.label(id))
                        .map(str::to_owned);
                    if let Some(ref prefix) = crossref_prefix {
                        text = format!("{prefix}: {text}");
                    }
                    let resolved_id = anchors.next(requested, &text);
                    let filtered_classes: Vec<String> = classes
                        .iter()
                        .filter(|c| crate::render::is_valid_css_class(c))
                        .map(|c| c.as_ref().to_owned())
                        .collect();
                    let hidden = attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case("hidden"));
                    headings.push(ResolvedHeading {
                        event_start: range.start,
                        level: *level as u8,
                        id: resolved_id,
                        classes: filtered_classes,
                        hidden,
                        explicit_id: requested.map(str::to_owned),
                        has_heading_attr_id,
                        crossref_prefix,
                        text,
                        norm_range: range.start..heading_end,
                    });
                    index = end_idx + 1;
                }
                Event::Start(Tag::CodeBlock(kind)) => {
                    let end_idx = matching_code_block_end(&events, index + 1);
                    if let CodeBlockKind::Fenced(info) = kind
                        && normalized_source.normalized.is_generated_fence(range.start)
                    {
                        let language = info.split_whitespace().next().unwrap_or_default();
                        if matches!(language, myst::FIGURE | myst::MATH) {
                            let mut content = String::new();
                            for (inner, _) in &events[index + 1..end_idx] {
                                if let Event::Text(text) = inner {
                                    content.push_str(text);
                                }
                            }
                            let opts = myst::Options::read(&content);
                            if let Some(label) = opts.label {
                                let resolved_id = anchors.next(Some(label), label);
                                directives.push(ResolvedDirective {
                                    event_start: range.start,
                                    id: resolved_id,
                                });
                            }
                        }
                    }
                    index = end_idx + 1;
                }
                _ => {
                    index += 1;
                }
            }
        }

        let auto_references_heading = if citations.auto_heading
            && !citations.entries.is_empty()
            && !crate::bibliography::has_spanned_marker(&events)
        {
            let title = if crossrefs.japanese {
                "参考文献"
            } else {
                "References"
            };
            let id = anchors.next(None, title);
            Some(AutoReferencesHeading { id, title })
        } else {
            None
        };

        PreparedOutcome::Ready(Box::new(Self {
            events,
            diagnostics,
            cited_keys,
            citations,
            crossrefs,
            policies,
            policy_titles,
            spec_entities,
            anchors,
            footnotes,
            headings,
            directives,
            auto_references_heading,
        }))
    }

    pub(crate) fn heading_at(&self, event_start: usize) -> Option<&ResolvedHeading> {
        lookup_heading(&self.headings, event_start)
    }

    pub(crate) fn directive_at(&self, event_start: usize) -> Option<&ResolvedDirective> {
        lookup_directive(&self.directives, event_start)
    }

    pub(crate) fn collect_numbered_labels(&self) -> Vec<(String, Range<usize>)> {
        crate::references::collect_numbered_labels(&self.events, &self.anchors.used)
    }

    pub(crate) fn extra_anchors(
        &self,
        numbered_labels: &[(String, Range<usize>)],
    ) -> HashSet<String> {
        let mut extra = HashSet::new();
        for id in self.policy_titles.keys() {
            extra.insert(crate::analysis::policy::policy_anchor_id(id));
        }
        for (id, _) in &self.citations.entries {
            extra.insert(format!("sorane-bib-{id}"));
        }
        for key in &self.cited_keys {
            extra.insert(format!("sorane-bib-{key}"));
        }
        extra.extend(self.footnotes.anchor_ids());
        if let Some(ref heading) = self.auto_references_heading {
            extra.insert(heading.id.clone());
        }
        for (id, _) in numbered_labels {
            extra.insert(id.clone());
        }
        for target in self.spec_entities.values() {
            extra.insert(target.anchor.clone());
        }
        extra
    }
}

fn collect_spec_entities(
    events: &[SpannedEvent<'_>],
) -> BTreeMap<(String, String), SpecEntityTarget> {
    let mut map = BTreeMap::new();
    let mut index = 0usize;
    while index < events.len() {
        if let (Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))), _) = &events[index] {
            let mut content = String::new();
            let mut end = index + 1;
            while end < events.len() {
                match &events[end].0 {
                    Event::Text(text) => content.push_str(text),
                    Event::End(TagEnd::CodeBlock) => break,
                    _ => {}
                }
                end += 1;
            }
            if let Some((resolved, attrs)) = crate::fence::resolve_spec_fence(info) {
                for entity in crate::analysis::spec_extract::scan_fence_entities_core(
                    resolved.canonical,
                    &content,
                    attrs,
                ) {
                    let prefix =
                        crate::analysis::spec_extract::entity_prefix_for_kind(&entity.kind);
                    let anchor = entity.anchor.unwrap_or_else(|| {
                        crate::analysis::spec_extract::entity_anchor_id(prefix, &entity.id)
                    });
                    map.entry((prefix.to_owned(), entity.id))
                        .or_insert(SpecEntityTarget {
                            anchor,
                            label: entity.label,
                        });
                }
            }
            index = end + 1;
            continue;
        }
        index += 1;
    }
    map
}

pub(crate) fn lookup_heading(
    headings: &[ResolvedHeading],
    event_start: usize,
) -> Option<&ResolvedHeading> {
    headings
        .binary_search_by_key(&event_start, |heading| heading.event_start)
        .ok()
        .map(|idx| &headings[idx])
}

pub(crate) fn lookup_directive(
    directives: &[ResolvedDirective],
    event_start: usize,
) -> Option<&ResolvedDirective> {
    directives
        .binary_search_by_key(&event_start, |directive| directive.event_start)
        .ok()
        .map(|idx| &directives[idx])
}

fn matching_heading_end(events: &[SpannedEvent<'_>], start: usize) -> usize {
    for (idx, (event, _)) in events.iter().enumerate().skip(start) {
        if matches!(event, Event::End(TagEnd::Heading(_))) {
            return idx;
        }
    }
    events.len().saturating_sub(1)
}

fn matching_code_block_end(events: &[SpannedEvent<'_>], start: usize) -> usize {
    for (idx, (event, _)) in events.iter().enumerate().skip(start) {
        if matches!(event, Event::End(TagEnd::CodeBlock)) {
            return idx;
        }
    }
    events.len().saturating_sub(1)
}

#[cfg(any(test, feature = "spec-core"))]
pub(crate) fn extract_explicit_heading_ids(
    source: &str,
    options: &RenderOptions,
) -> Option<HashSet<String>> {
    let body = crate::select_body(source, options).ok()?;
    let normalized = myst::normalize(&body.text);
    let events: Vec<_> = crate::render::parser(&normalized.text)
        .into_offset_iter()
        .collect();
    let mut ids = HashSet::new();
    let mut pending_label: Option<String> = None;
    let mut i = 0usize;
    while i < events.len() {
        if let Some(label) = local_links::heading_label(&events[i..], &normalized.text) {
            pending_label = Some(label.to_owned());
            i += 3;
            continue;
        }
        match &events[i].0 {
            Event::Start(Tag::Heading { id, .. }) => {
                if let Some(explicit) = id.as_ref().filter(|s| valid_id(s)) {
                    ids.insert(explicit.as_ref().to_owned());
                } else if let Some(label) = pending_label.take() {
                    ids.insert(label);
                }
                pending_label = None;
            }
            _ => {
                pending_label = None;
            }
        }
        i += 1;
    }
    Some(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CriticMarkup, HeadingIds, analyze, render};

    #[test]
    fn ir_keeps_render_and_analyze_headings_identical_across_policies_and_directives() {
        let doc = concat!(
            "(intro_sec)=\n",
            "# Introduction\n\n",
            "## Setup {#custom-id}\n\n",
            "## Setup\n\n",
            "## Setup\n\n",
            "```{figure} diagram.png\n:name: fig_arch\n:alt: Arch\n\nCaption\n```\n\n",
            "```{math}\n:label: eq_main\n\nx^2 + y^2 = z^2\n```\n\n",
            "```policy\n- id: POL-1\n  title: Auth\n```\n\n",
            "Text[^a][^b].\n\n",
            "[^b]: Second\n",
            "[^a]: First\n",
        );

        for heading_ids in [HeadingIds::Sites, HeadingIds::Docs] {
            let opts = RenderOptions {
                heading_ids,
                ..Default::default()
            };
            let rendered = render(doc, &opts).expect("render ok");
            let analyzed = analyze(doc, &opts).expect("analyze ok");

            let r_ids: Vec<&str> = rendered.headings.iter().map(|h| h.id.as_str()).collect();
            let a_ids: Vec<&str> = analyzed.headings.iter().map(|h| h.id.as_str()).collect();
            assert_eq!(r_ids, a_ids, "heading IDs diverged for {heading_ids:?}");
            assert!(rendered.html.contains("id=\"fig_arch\""));
            assert!(rendered.html.contains("id=\"eq_main\""));
            assert!(rendered.html.contains("id=\"sorane-fn-1\""));
            assert!(rendered.html.contains("id=\"sorane-fn-2\""));
            assert!(analyzed.labels.iter().any(|label| label.id == "fig_arch"));
            assert!(analyzed.labels.iter().any(|label| label.id == "eq_main"));
        }
    }

    #[test]
    fn ir_triggers_review_source_fallback_consistently_with_render_and_analyze() {
        let bad_review = "# Heading\n\n[link]({~~old.md~>new.md~~})\n";
        let opts = RenderOptions {
            critic_markup: CriticMarkup::Review,
            ..Default::default()
        };
        let rendered = render(bad_review, &opts).expect("render fallback");
        let analyzed = analyze(bad_review, &opts).expect("analyze fallback");
        assert!(rendered.headings.is_empty());
        assert!(analyzed.headings.is_empty());
        assert!(
            rendered
                .diagnostics
                .iter()
                .any(|d| d.kind == crate::DiagnosticKind::ReviewSource)
        );
    }

    #[test]
    fn ir_extract_explicit_heading_ids_reads_myst_and_brace_ids() {
        let md = "(lbl_top)=\n# Title\n\n## Second {#sec-two}\n\n## Plain\n";
        let ids = extract_explicit_heading_ids(md, &RenderOptions::default()).expect("ids");
        assert!(ids.contains("lbl_top"));
        assert!(ids.contains("sec-two"));
        assert!(!ids.contains("plain"));
    }
}
