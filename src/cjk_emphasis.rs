// SPDX-License-Identifier: MIT OR Apache-2.0

//! Clean-room CJK-friendly `*` / `**` / `***` emphasis resolution.
//!
//! CommonMark flanking rules prevent closing delimiters like `**EU CRA（2024）**は`
//! or opening delimiters like `これは**「重要」**です` from matching when an ASCII `*`
//! run sits between punctuation and a CJK character. This post-processor runs on
//! `pulldown-cmark` event streams in strictly linear `O(n)` time per frame, keeps
//! code/HTML/math spans untouched, leaves pure-ASCII unmatched delimiters alone,
//! and preserves balanced nesting for HTML, Document IR, Typst, and chunking.

use std::ops::Range;

use pulldown_cmark::{CowStr, Event, Tag, TagEnd};

use crate::inline::{SpannedEvent, escaped};

#[derive(Clone, Debug)]
struct StarRun {
    range: Range<usize>,
    count: usize,
    orig_count: usize,
    can_open: bool,
    can_close: bool,
    cjk_involved: bool,
}

#[derive(Clone, Debug)]
struct WrapTag {
    strong: bool,
    range: Range<usize>,
}

enum Item<'a> {
    Event(SpannedEvent<'a>),
    Balanced(Vec<SpannedEvent<'a>>),
    Delim(StarRun),
}

struct Frame<'a> {
    start: Option<SpannedEvent<'a>>,
    verbatim: bool,
    items: Vec<Item<'a>>,
}

/// Resolves CJK-friendly `*` / `**` / `***` emphasis runs left unmatched by `pulldown-cmark`.
pub(crate) fn cjk_emphasis<'a>(
    events: Vec<SpannedEvent<'a>>,
    source: &'a str,
) -> Vec<SpannedEvent<'a>> {
    if !source.as_bytes().contains(&b'*') || source.is_ascii() {
        return events;
    }

    let mut stack: Vec<Frame<'a>> = vec![Frame {
        start: None,
        verbatim: false,
        items: Vec::with_capacity(events.len()),
    }];

    for (event, range) in events {
        match event {
            Event::Start(tag) => {
                let parent_verbatim = stack.last().is_some_and(|f| f.verbatim);
                let child_verbatim = parent_verbatim
                    || matches!(
                        tag,
                        Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::MetadataBlock(_)
                    );
                stack.push(Frame {
                    start: Some((Event::Start(tag), range)),
                    verbatim: child_verbatim,
                    items: Vec::new(),
                });
            }
            Event::End(tag_end) => {
                if stack.len() > 1
                    && let Some(frame) = stack.pop()
                {
                    let inner = if frame.verbatim {
                        flatten_raw(frame.items)
                    } else {
                        resolve_frame_items(frame.items, source)
                    };
                    let mut balanced = Vec::with_capacity(inner.len() + 2);
                    if let Some(start) = frame.start {
                        balanced.push(start);
                    }
                    balanced.extend(inner);
                    balanced.push((Event::End(tag_end), range));
                    if let Some(parent) = stack.last_mut() {
                        parent.items.push(Item::Balanced(balanced));
                    }
                } else if let Some(root) = stack.last_mut() {
                    root.items.push(Item::Event((Event::End(tag_end), range)));
                }
            }
            Event::Text(text) => {
                let verbatim = stack.last().is_some_and(|f| f.verbatim);
                if verbatim || !text.contains('*') || !source_matches(&text, &range, source) {
                    if let Some(top) = stack.last_mut() {
                        top.items.push(Item::Event((Event::Text(text), range)));
                    }
                } else if let Some(top) = stack.last_mut() {
                    split_text_into_items(&mut top.items, &range, source);
                }
            }
            other => {
                if let Some(top) = stack.last_mut() {
                    top.items.push(Item::Event((other, range)));
                }
            }
        }
    }

    // Flush any unclosed frames defensively to preserve every event.
    while stack.len() > 1 {
        if let Some(frame) = stack.pop() {
            let inner = if frame.verbatim {
                flatten_raw(frame.items)
            } else {
                resolve_frame_items(frame.items, source)
            };
            let mut flushed = Vec::with_capacity(inner.len() + 1);
            if let Some(start) = frame.start {
                flushed.push(start);
            }
            flushed.extend(inner);
            if let Some(parent) = stack.last_mut() {
                parent.items.push(Item::Balanced(flushed));
            }
        }
    }

    match stack.pop() {
        Some(root) => resolve_frame_items(root.items, source),
        None => Vec::new(),
    }
}

fn source_matches(text: &CowStr<'_>, range: &Range<usize>, source: &str) -> bool {
    range.start <= range.end
        && range.end <= source.len()
        && source.get(range.clone()) == Some(text.as_ref())
}

fn split_text_into_items<'a>(items: &mut Vec<Item<'a>>, range: &Range<usize>, source: &'a str) {
    let slice = &source[range.clone()];
    let bytes = slice.as_bytes();
    let mut i = 0;
    let mut seg_start = 0;

    while i < bytes.len() {
        if bytes[i] == b'*' {
            if i > seg_start {
                let s = range.start + seg_start;
                let e = range.start + i;
                items.push(Item::Event((
                    Event::Text(CowStr::Borrowed(&source[s..e])),
                    s..e,
                )));
            }
            let run_start = i;
            while i < bytes.len() && bytes[i] == b'*' {
                i += 1;
            }
            let abs_start = range.start + run_start;
            let abs_end = range.start + i;
            if escaped(source, abs_start) {
                items.push(Item::Event((
                    Event::Text(CowStr::Borrowed(&source[abs_start..abs_end])),
                    abs_start..abs_end,
                )));
            } else {
                let count = abs_end - abs_start;
                items.push(Item::Delim(StarRun {
                    range: abs_start..abs_end,
                    count,
                    orig_count: count,
                    can_open: false,
                    can_close: false,
                    cjk_involved: false,
                }));
            }
            seg_start = i;
        } else {
            i += 1;
        }
    }

    if seg_start < bytes.len() {
        let s = range.start + seg_start;
        let e = range.end;
        items.push(Item::Event((
            Event::Text(CowStr::Borrowed(&source[s..e])),
            s..e,
        )));
    }
}

fn flatten_raw<'a>(items: Vec<Item<'a>>) -> Vec<SpannedEvent<'a>> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Item::Event(ev) => out.push(ev),
            Item::Balanced(sub) => out.extend(sub),
            Item::Delim(_) => {}
        }
    }
    out
}

fn is_boundary_break(item: &Item<'_>) -> bool {
    matches!(
        item,
        Item::Event((Event::SoftBreak | Event::HardBreak | Event::Rule, _))
    )
}

fn is_cjk_char(c: char) -> bool {
    matches!(
        c,
        '\u{2E80}'..='\u{2FDF}'   // CJK Radicals & Kangxi
        | '\u{3005}'..='\u{3007}' // 々 〆 〇
        | '\u{3040}'..='\u{309F}' // Hiragana
        | '\u{30A0}'..='\u{30FF}' // Katakana (includes prolonged sound mark U+30FC)
        | '\u{3100}'..='\u{312F}' // Bopomofo
        | '\u{3130}'..='\u{318F}' // Hangul Compatibility Jamo
        | '\u{31A0}'..='\u{31BF}' // Bopomofo Extended
        | '\u{31F0}'..='\u{31FF}' // Katakana Phonetic Extensions
        | '\u{3400}'..='\u{4DBF}' // CJK Unified Ideographs Ext A
        | '\u{4E00}'..='\u{9FFF}' // CJK Unified Ideographs
        | '\u{1100}'..='\u{11FF}' // Hangul Jamo
        | '\u{AC00}'..='\u{D7AF}' // Hangul Syllables
        | '\u{F900}'..='\u{FAFF}' // CJK Compatibility Ideographs
        | '\u{FF65}'..='\u{FF9F}' // Halfwidth Katakana
        | '\u{20000}'..='\u{3FFFF}' // CJK Ext B+
    )
}

fn is_cjk_punct(c: char) -> bool {
    matches!(
        c,
        '\u{3001}'..='\u{3004}'
        | '\u{3008}'..='\u{303F}'
        | '\u{FE10}'..='\u{FE1F}'
        | '\u{FE30}'..='\u{FE4F}'
        | '\u{FE50}'..='\u{FE6F}'
        | '\u{FF01}'..='\u{FF0F}'
        | '\u{FF1A}'..='\u{FF20}'
        | '\u{FF3B}'..='\u{FF40}'
        | '\u{FF5B}'..='\u{FF64}'
        | '“' | '”' | '‘' | '’' | '—' | '…' | '―' | '‐' | '–' | '•' | '※'
    )
}

fn is_commonmark_punct(c: char) -> bool {
    c.is_ascii_punctuation()
        || is_cjk_punct(c)
        || matches!(
            c,
            '\u{00A1}'..='\u{00BF}' | '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{205E}'
        )
}

fn is_ws(c: Option<char>) -> bool {
    c.is_none_or(char::is_whitespace)
}

fn compute_flanking(prev: Option<char>, next: Option<char>) -> (bool, bool, bool) {
    let next_ws = is_ws(next);
    let prev_ws = is_ws(prev);
    let next_punct = next.is_some_and(is_commonmark_punct);
    let prev_punct = prev.is_some_and(is_commonmark_punct);

    let std_left = !next_ws && (!next_punct || prev_ws || prev_punct);
    let std_right = !prev_ws && (!prev_punct || next_ws || next_punct);

    let cjk_left = !next_ws
        && next_punct
        && (prev.is_some_and(is_cjk_char) || (next.is_some_and(is_cjk_punct) && !prev_ws));
    let cjk_right = !prev_ws
        && prev_punct
        && (next.is_some_and(is_cjk_char) || (prev.is_some_and(is_cjk_punct) && !next_ws));

    let can_open = std_left || cjk_left;
    let can_close = std_right || cjk_right;
    let cjk_involved = (!std_left && cjk_left) || (!std_right && cjk_right);
    (can_open, can_close, cjk_involved)
}

fn is_cjk_hijacked_balanced(
    sub: &[SpannedEvent<'_>],
    source: &str,
) -> Option<(Range<usize>, Range<usize>, usize)> {
    let (Event::Start(tag), start_range) = sub.first()? else {
        return None;
    };
    let (Event::End(tag_end), end_range) = sub.last()? else {
        return None;
    };
    let width = match (tag, tag_end) {
        (Tag::Strong, TagEnd::Strong) => 2,
        (Tag::Emphasis, TagEnd::Emphasis) => 1,
        _ => return None,
    };
    if start_range != end_range || start_range.end > source.len() {
        return None;
    }
    if start_range.len() < width * 2 + 1 {
        return None;
    }
    let delim = if width == 2 { "**" } else { "*" };
    let open_range = start_range.start..start_range.start + width;
    let close_range = start_range.end - width..start_range.end;
    if source.get(open_range.clone()) != Some(delim)
        || source.get(close_range.clone()) != Some(delim)
    {
        return None;
    }
    let op_prev = source[..open_range.start].chars().next_back();
    let op_next = source[open_range.end..].chars().next();
    let (_, op_can_close, op_cjk) = compute_flanking(op_prev, op_next);

    let cl_prev = source[..close_range.start].chars().next_back();
    let cl_next = source[close_range.end..].chars().next();
    let (cl_can_open, _, cl_cjk) = compute_flanking(cl_prev, cl_next);

    if (op_can_close && op_cjk) || (cl_can_open && cl_cjk) {
        Some((open_range, close_range, width))
    } else {
        None
    }
}

fn dissolve_hijacked_items<'a>(items: Vec<Item<'a>>, source: &'a str) -> Vec<Item<'a>> {
    let has_unmatched_delim = items.iter().any(|it| matches!(it, Item::Delim(_)));
    if !has_unmatched_delim {
        return items;
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Item::Balanced(sub) => {
                if let Some((open_range, close_range, width)) =
                    is_cjk_hijacked_balanced(&sub, source)
                {
                    out.push(Item::Delim(StarRun {
                        range: open_range,
                        count: width,
                        orig_count: width,
                        can_open: false,
                        can_close: false,
                        cjk_involved: false,
                    }));
                    let mut inner = sub.into_iter();
                    let _ = inner.next();
                    let _ = inner.next_back();
                    for ev in inner {
                        out.push(Item::Event(ev));
                    }
                    out.push(Item::Delim(StarRun {
                        range: close_range,
                        count: width,
                        orig_count: width,
                        can_open: false,
                        can_close: false,
                        cjk_involved: false,
                    }));
                } else {
                    out.push(Item::Balanced(sub));
                }
            }
            other => out.push(other),
        }
    }
    out
}

fn resolve_frame_items<'a>(raw_items: Vec<Item<'a>>, source: &'a str) -> Vec<SpannedEvent<'a>> {
    // 1. Coalesce adjacent unescaped delimiter runs (e.g. pulldown-cmark splitting `**`).
    let mut items: Vec<Item<'a>> = Vec::with_capacity(raw_items.len());
    for item in raw_items {
        if let Item::Delim(next_run) = item {
            if let Some(Item::Delim(prev_run)) = items.last_mut()
                && prev_run.range.end == next_run.range.start
            {
                prev_run.range.end = next_run.range.end;
                prev_run.count += next_run.count;
                prev_run.orig_count += next_run.orig_count;
                continue;
            }
            items.push(Item::Delim(next_run));
        } else {
            items.push(item);
        }
    }

    // 1b. Dissolve any Emphasis/Strong pair hijacked by CommonMark flanking
    //     (e.g. `**C++**言語と**foo()**を実行。` where `**` after `++` was misread
    //     as opener-only instead of closer).
    items = dissolve_hijacked_items(items, source);

    // 2. Collect delimiter indices and classify CJK-friendly flanking.
    let mut delim_positions: Vec<usize> = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        if matches!(item, Item::Delim(_)) {
            delim_positions.push(idx);
        }
    }

    if delim_positions.len() < 2 {
        return emit_unresolved(items, source);
    }

    let mut any_cjk = false;
    for &item_idx in &delim_positions {
        let prev = if item_idx == 0 || is_boundary_break(&items[item_idx - 1]) {
            None
        } else if let Item::Delim(run) = &items[item_idx] {
            source[..run.range.start].chars().next_back()
        } else {
            None
        };
        let next = if item_idx + 1 >= items.len() || is_boundary_break(&items[item_idx + 1]) {
            None
        } else if let Item::Delim(run) = &items[item_idx] {
            source[run.range.end..].chars().next()
        } else {
            None
        };
        if let Item::Delim(run) = &mut items[item_idx] {
            let (can_open, can_close, cjk_involved) = compute_flanking(prev, next);
            run.can_open = can_open;
            run.can_close = can_close;
            run.cjk_involved = cjk_involved;
            if cjk_involved {
                any_cjk = true;
            }
        }
    }

    if !any_cjk {
        return emit_unresolved(items, source);
    }

    // 3. Strictly O(n) CommonMark delimiter-stack matching with openers_bottom.
    let dlen = delim_positions.len();
    let mut opens: Vec<Vec<WrapTag>> = vec![Vec::new(); dlen];
    let mut closes: Vec<Vec<WrapTag>> = vec![Vec::new(); dlen];
    let mut active_open: Vec<bool> = vec![true; dlen];
    let mut openers_bottom: [[usize; 2]; 3] = [[0; 2]; 3];
    let mut any_match = false;

    for closer_pos in 0..dlen {
        let closer_item_idx = delim_positions[closer_pos];
        while let Item::Delim(r) = &items[closer_item_idx] {
            let (closer_count, closer_orig, closer_can_open, closer_can_close, closer_cjk) = (
                r.count,
                r.orig_count,
                r.can_open,
                r.can_close,
                r.cjk_involved,
            );
            if !closer_can_close || closer_count == 0 {
                break;
            }

            let bottom = openers_bottom[closer_orig % 3][usize::from(closer_can_open)];
            let mut found: Option<usize> = None;
            let mut scan = closer_pos;
            while scan > bottom {
                scan -= 1;
                if !active_open[scan] {
                    continue;
                }
                let opener_item_idx = delim_positions[scan];
                let (op_count, op_orig, op_can_open, op_can_close, op_cjk) =
                    match &items[opener_item_idx] {
                        Item::Delim(r) => (
                            r.count,
                            r.orig_count,
                            r.can_open,
                            r.can_close,
                            r.cjk_involved,
                        ),
                        _ => continue,
                    };
                if !op_can_open || op_count == 0 {
                    continue;
                }
                // Only resolve pairs where at least one side needed CJK-friendly rules.
                if !(op_cjk || closer_cjk) {
                    continue;
                }
                // CommonMark rule of 3 for intraword open+close delimiters.
                if ((op_can_open && op_can_close) || (closer_can_open && closer_can_close))
                    && (op_orig + closer_orig) % 3 == 0
                    && !(op_orig % 3 == 0 && closer_orig % 3 == 0)
                {
                    continue;
                }
                found = Some(scan);
                break;
            }

            let Some(opener_pos) = found else {
                openers_bottom[closer_orig % 3][usize::from(closer_can_open)] = closer_pos;
                break;
            };

            let opener_item_idx = delim_positions[opener_pos];
            let op_count = match &items[opener_item_idx] {
                Item::Delim(r) => r.count,
                _ => break,
            };
            let use_count = if op_count >= 2 && closer_count >= 2 {
                2
            } else {
                1
            };
            let strong = use_count == 2;

            let open_range = match &mut items[opener_item_idx] {
                Item::Delim(r) => {
                    let s = r.range.end - use_count;
                    let e = r.range.end;
                    r.range.end = s;
                    r.count -= use_count;
                    s..e
                }
                _ => break,
            };
            let close_range = match &mut items[closer_item_idx] {
                Item::Delim(r) => {
                    let s = r.range.start;
                    let e = r.range.start + use_count;
                    r.range.start = e;
                    r.count -= use_count;
                    s..e
                }
                _ => break,
            };

            opens[opener_pos].push(WrapTag {
                strong,
                range: open_range,
            });
            closes[closer_pos].push(WrapTag {
                strong,
                range: close_range,
            });
            any_match = true;

            for flag in active_open.iter_mut().take(closer_pos).skip(opener_pos + 1) {
                *flag = false;
            }
        }
    }

    if !any_match {
        return emit_unresolved(items, source);
    }

    // 4. Rebuild flat event stream with balanced open/close tags.
    let mut out: Vec<SpannedEvent<'a>> = Vec::with_capacity(items.len() + dlen);
    let mut next_delim = 0;
    for (idx, item) in items.into_iter().enumerate() {
        match item {
            Item::Event(ev) => out.push(ev),
            Item::Balanced(sub) => out.extend(sub),
            Item::Delim(run) => {
                let dpos = next_delim;
                next_delim += 1;
                debug_assert_eq!(delim_positions[dpos], idx);

                // Close tags appear BEFORE any leftover closer `*`.
                for wrap in &closes[dpos] {
                    let tag_end = if wrap.strong {
                        TagEnd::Strong
                    } else {
                        TagEnd::Emphasis
                    };
                    out.push((Event::End(tag_end), wrap.range.clone()));
                }
                if run.count > 0 {
                    out.push((
                        Event::Text(CowStr::Borrowed(&source[run.range.clone()])),
                        run.range,
                    ));
                }
                // Open tags appear AFTER any leftover opener `*`, outermost first.
                for wrap in opens[dpos].iter().rev() {
                    let tag = if wrap.strong {
                        Tag::Strong
                    } else {
                        Tag::Emphasis
                    };
                    out.push((Event::Start(tag), wrap.range.clone()));
                }
            }
        }
    }
    out
}

fn emit_unresolved<'a>(items: Vec<Item<'a>>, source: &'a str) -> Vec<SpannedEvent<'a>> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Item::Event(ev) => out.push(ev),
            Item::Balanced(sub) => out.extend(sub),
            Item::Delim(run) => {
                if run.count > 0 {
                    out.push((
                        Event::Text(CowStr::Borrowed(&source[run.range.clone()])),
                        run.range,
                    ));
                }
            }
        }
    }
    out
}
