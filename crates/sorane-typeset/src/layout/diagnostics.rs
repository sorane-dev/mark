// SPDX-License-Identifier: MIT OR Apache-2.0
//! Keep retry-sensitive findings in the paginator, inspect glyphs only on final pages.
use super::*;
use std::collections::BTreeSet;

impl Paginator<'_> {
    pub(super) fn finding(&mut self, code: &'static str, message: &str, error: bool) {
        let page = self.current.page_number;
        if self
            .diagnostics
            .iter()
            .rev()
            .take_while(|d| d.page == page)
            .any(|d| d.code == code)
        {
            return;
        }
        self.diagnostics.push(LayoutDiagnostic {
            page,
            code,
            severity: if error { "error" } else { "warning" },
            message: message.into(),
        });
    }
}

pub(super) fn inspect(tree: &mut FragmentTree, fonts: &FontBundle) {
    for page in &tree.pages {
        let mut missing = BTreeSet::new();
        let mut variants = BTreeSet::new();
        let mut last_heading = false;
        for item in &page.items {
            let DrawItem::TextRun {
                text,
                font_id,
                glyphs,
                ..
            } = &item.item
            else {
                continue;
            };
            if !matches!(item.tag, SemanticTag::Artifact | SemanticTag::Footnote)
                && !text.trim().is_empty()
            {
                last_heading = matches!(item.tag, SemanticTag::Heading(_));
            }
            for g in glyphs.iter().filter(|g| g.glyph_id == 0) {
                if let Some(ch) = text
                    .get(g.cluster as usize..)
                    .and_then(|s| s.chars().next())
                    && !ch.is_whitespace()
                    && !ch.is_control()
                    && !crate::ja::is_variation_selector(ch)
                {
                    missing.insert(ch);
                }
            }
            for (base, selector) in text.chars().zip(text.chars().skip(1)) {
                if ('\u{E0100}'..='\u{E01EF}').contains(&selector)
                    && !fonts.face_covers_ivs(font_id.0, base, selector)
                {
                    variants.insert((base, selector));
                }
            }
        }
        let mut push = |code, severity, message| {
            tree.diagnostics.push(LayoutDiagnostic {
                page: page.page_number,
                code,
                severity,
                message,
            })
        };
        if !missing.is_empty() {
            let codes = missing
                .iter()
                .take(16)
                .map(|&c| format!("U+{:04X}", c as u32))
                .collect::<Vec<_>>()
                .join(", ");
            push(
                "missing-glyph",
                "error",
                format!("Missing glyphs ({}): {codes}", missing.len()),
            );
        }
        if !variants.is_empty() {
            let codes = variants
                .iter()
                .take(16)
                .map(|&(c, v)| format!("U+{:04X} U+{:X}", c as u32, v as u32))
                .collect::<Vec<_>>()
                .join(", ");
            push(
                "unsupported-ivs",
                "warning",
                format!("Selected font lacks IVS mapping: {codes}"),
            );
        }
        if last_heading && page.page_number < tree.pages.len() {
            push(
                "heading-at-page-end",
                "warning",
                "Last text on page is a heading.".into(),
            );
        }
    }
    tree.diagnostics.sort_by_key(|d| d.page);
}
