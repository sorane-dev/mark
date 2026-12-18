// SPDX-License-Identifier: MIT OR Apache-2.0

use super::parse::{Line, fence};

pub(super) struct DefGroup<'a> {
    pub(super) terms: Vec<&'a Line<'a>>,
    pub(super) defs: Vec<Vec<Line<'a>>>,
}

fn is_thematic_or_setext(trimmed: &str) -> bool {
    if trimmed.is_empty() {
        return false;
    }
    for ch in *b"-*_" {
        if trimmed.bytes().all(|b| b == ch || b == b' ')
            && trimmed.bytes().filter(|&b| b == ch).count() >= 3
        {
            return true;
        }
    }
    trimmed.bytes().all(|b| b == b'=') && !trimmed.is_empty()
}

fn is_list_marker_line(trimmed: &str) -> bool {
    if let Some(rest) = trimmed.strip_prefix(['-', '*', '+']) {
        return rest.is_empty() || rest.starts_with([' ', '\t']);
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=9).contains(&digits)
        && let Some(after) = trimmed[digits..].strip_prefix(['.', ')'])
    {
        return after.is_empty() || after.starts_with([' ', '\t']);
    }
    false
}

fn is_def_structural_boundary(text: &str) -> bool {
    let trimmed = text.trim();
    trimmed.is_empty()
        || trimmed.starts_with(['#', '>', '|', ':'])
        || trimmed.starts_with("[^")
        || trimmed.starts_with("<!--")
        || is_thematic_or_setext(trimmed)
        || is_list_marker_line(trimmed)
}

fn is_def_term_line(line: &Line<'_>) -> bool {
    if line.in_code || line.marker().is_some() {
        return false;
    }
    let after_spaces = line.text.trim_start_matches(' ');
    if line.text.len() - after_spaces.len() > 3 || after_spaces.starts_with('\t') {
        return false;
    }
    let trimmed = after_spaces.trim();
    if trimmed.is_empty() || is_def_structural_boundary(trimmed) {
        return false;
    }
    if trimmed.starts_with('(') && trimmed.ends_with(")=") {
        return false;
    }
    true
}

pub(super) fn strip_def_marker<'a>(line: &Line<'a>) -> Option<Line<'a>> {
    if line.in_code {
        return None;
    }
    let after_leading = line.text.trim_start_matches(' ');
    let leading = line.text.len() - after_leading.len();
    if leading > 3 {
        return None;
    }
    let after_colon = after_leading.strip_prefix(':')?;
    if !after_colon.starts_with([' ', '\t']) {
        return None;
    }
    let ws = if after_colon.starts_with('\t') {
        1
    } else {
        after_colon
            .bytes()
            .take(4)
            .take_while(|&b| b == b' ')
            .count()
    };
    let rel = leading + 1 + ws;
    Some(Line {
        offset: line.offset + rel,
        text: &line.text[rel..],
        in_code: false,
    })
}

fn strip_def_indent<'a>(line: &Line<'a>) -> Option<Line<'a>> {
    if let Some(rest) = line.text.strip_prefix('\t') {
        return Some(Line {
            offset: line.offset + 1,
            text: rest,
            in_code: line.in_code,
        });
    }
    let after_spaces = line.text.trim_start_matches(' ');
    let spaces = line.text.len() - after_spaces.len();
    if spaces >= 2 {
        let strip = spaces.min(4);
        return Some(Line {
            offset: line.offset + strip,
            text: &line.text[strip..],
            in_code: line.in_code,
        });
    }
    None
}

fn update_dd_fence(dd_fence: &mut Option<(u8, usize)>, stripped: &mut Line<'_>) {
    if let Some((kind, width)) = *dd_fence {
        if let Some(f) = fence(stripped.text)
            && f.marker == kind
            && f.width >= width
            && f.info.is_empty()
        {
            *dd_fence = None;
            stripped.in_code = false;
        } else {
            stripped.in_code = true;
        }
    } else if let Some(f) = fence(stripped.text)
        && f.marker != b':'
    {
        *dd_fence = Some((f.marker, f.width));
        stripped.in_code = false;
    } else {
        stripped.in_code = false;
    }
}

pub(super) enum DefListProbe<'a> {
    Matched(Vec<DefGroup<'a>>, usize),
    NoMatch(usize),
}

pub(super) fn probe_definition_list<'a>(lines: &'a [Line<'a>]) -> DefListProbe<'a> {
    let mut groups = Vec::new();
    let mut pos = 0usize;
    let mut committed = 0usize;
    let mut no_match_skip = 1usize;

    while pos < lines.len() {
        let mut cursor = pos;
        let mut terms = Vec::new();
        while cursor < lines.len() && is_def_term_line(&lines[cursor]) {
            terms.push(&lines[cursor]);
            cursor += 1;
        }
        if terms.is_empty() {
            if groups.is_empty() {
                no_match_skip = 1;
            }
            break;
        }
        if cursor < lines.len() && lines[cursor].text.trim().is_empty() {
            cursor += 1;
        }
        if cursor >= lines.len() || strip_def_marker(&lines[cursor]).is_none() {
            if groups.is_empty() {
                no_match_skip = cursor.max(1);
            }
            break;
        }

        let mut defs = Vec::new();
        while cursor < lines.len()
            && let Some(mut first) = strip_def_marker(&lines[cursor])
        {
            cursor += 1;
            let mut dd_fence = None;
            update_dd_fence(&mut dd_fence, &mut first);
            let mut last_was_blank = first.text.trim().is_empty();
            let mut dd_lines = vec![first];

            while cursor < lines.len() {
                if lines[cursor].text.trim().is_empty() {
                    let mut next = cursor + 1;
                    while next < lines.len() && lines[next].text.trim().is_empty() {
                        next += 1;
                    }
                    if next < lines.len()
                        && (strip_def_indent(&lines[next]).is_some() || dd_fence.is_some())
                    {
                        for blank in &lines[cursor..next] {
                            dd_lines.push(Line {
                                offset: blank.offset,
                                text: blank.text,
                                in_code: dd_fence.is_some(),
                            });
                        }
                        cursor = next;
                        last_was_blank = true;
                        continue;
                    }
                    if next < lines.len() && strip_def_marker(&lines[next]).is_some() {
                        cursor = next;
                    }
                    break;
                }
                if let Some(mut stripped) = strip_def_indent(&lines[cursor]) {
                    update_dd_fence(&mut dd_fence, &mut stripped);
                    dd_lines.push(stripped);
                    cursor += 1;
                    last_was_blank = false;
                } else if dd_fence.is_some() {
                    let mut cont = Line {
                        offset: lines[cursor].offset,
                        text: lines[cursor].text,
                        in_code: true,
                    };
                    update_dd_fence(&mut dd_fence, &mut cont);
                    dd_lines.push(cont);
                    cursor += 1;
                    last_was_blank = false;
                } else if strip_def_marker(&lines[cursor]).is_some() {
                    break;
                } else if !last_was_blank
                    && !lines[cursor].in_code
                    && lines[cursor].marker().is_none()
                    && !is_def_structural_boundary(lines[cursor].text)
                {
                    dd_lines.push(Line {
                        offset: lines[cursor].offset,
                        text: lines[cursor].text,
                        in_code: false,
                    });
                    cursor += 1;
                } else {
                    break;
                }
            }
            defs.push(dd_lines);
        }

        if defs.is_empty() {
            break;
        }
        groups.push(DefGroup { terms, defs });
        committed = cursor;
        pos = cursor;
        while pos < lines.len() && lines[pos].text.trim().is_empty() {
            pos += 1;
        }
    }

    if groups.is_empty() {
        DefListProbe::NoMatch(no_match_skip)
    } else {
        DefListProbe::Matched(groups, committed)
    }
}

pub(super) fn has_definition_list_line(source: &str) -> bool {
    source.contains(':')
        && source.lines().any(|line| {
            let trimmed = line.trim_start_matches(' ');
            line.len() - trimmed.len() <= 3
                && trimmed
                    .strip_prefix(':')
                    .is_some_and(|rest| rest.starts_with([' ', '\t']))
        })
}
