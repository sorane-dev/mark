// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::PolicyItem;

use super::parse_code_fence_opener;

fn open_fence_before<'a>(text: &'a str, limit: usize) -> Option<(u8, usize, &'a str)> {
    let mut open: Option<(u8, usize, &'a str)> = None;
    for line in text[..limit].split_inclusive('\n') {
        let trimmed = line.trim_start();
        if let Some((marker, min_len, _)) = open {
            let run = trimmed.bytes().take_while(|&b| b == marker).count();
            if run >= min_len && trimmed[run..].trim().is_empty() {
                open = None;
            }
        } else if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let marker = trimmed.as_bytes()[0];
            let len = trimmed.bytes().take_while(|&b| b == marker).count();
            let lang = trimmed[len..].split_whitespace().next().unwrap_or("");
            open = Some((marker, len, lang));
        }
    }
    open
}

pub(in crate::lsp) fn is_policy_refs_body_context(text: &str, cursor: usize) -> bool {
    let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
    let trimmed = text[line_start..cursor].trim_start();
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        return false;
    }
    matches!(
        open_fence_before(text, line_start),
        Some((_, _, "policy-refs"))
    )
}

pub(in crate::lsp) fn policy_ref_id_at(
    text: &str,
    cursor: usize,
) -> Option<(String, usize, usize)> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
    let line_end = text[cursor..]
        .find('\n')
        .map_or(text.len(), |pos| cursor + pos);
    let raw_line = &text[line_start..line_end];
    let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
    let Some((marker, min_len, "policy-refs")) = open_fence_before(text, line_start) else {
        return None;
    };
    let trimmed_start = line.trim_start();
    let run = trimmed_start.bytes().take_while(|&b| b == marker).count();
    if run >= min_len && trimmed_start[run..].trim().is_empty() {
        return None;
    }

    let mut rel = line.len() - trimmed_start.len();
    if line[rel..].starts_with('-') {
        let after_dash = &line[rel + 1..];
        if after_dash.is_empty() || after_dash.starts_with(char::is_whitespace) {
            rel += 1;
            rel += after_dash.len() - after_dash.trim_start().len();
        }
    }
    let slice = &line[rel..];
    if slice.is_empty() || slice.starts_with('#') || slice.starts_with("refs:") {
        return None;
    }
    let mut tok_base = rel;
    let slice = if let Some(after_id) = slice.strip_prefix("id:") {
        let ws = after_id.len() - after_id.trim_start().len();
        tok_base += 3 + ws;
        after_id.trim_start()
    } else {
        slice
    };
    if slice.is_empty() || slice.starts_with('#') {
        return None;
    }
    let quote = slice.as_bytes()[0];
    let (tok_start, tok_end) = if quote == b'"' || quote == b'\'' {
        let close = slice[1..].find(quote as char)?;
        (tok_base + 1, tok_base + 1 + close)
    } else {
        let end = slice
            .find(|c: char| c.is_ascii_whitespace() || c == '#')
            .unwrap_or(slice.len());
        (tok_base, tok_base + end)
    };
    if tok_start >= tok_end {
        return None;
    }
    let candidate = &line[tok_start..tok_end];
    if candidate.ends_with(':') {
        return None;
    }
    let rel_cursor = cursor.saturating_sub(line_start);
    if rel_cursor <= tok_end && cursor <= line_start + line.len() {
        Some((
            candidate.to_owned(),
            line_start + tok_start,
            line_start + tok_end,
        ))
    } else {
        None
    }
}

pub(in crate::lsp) fn include_completion_context(prefix: &str) -> Option<&str> {
    if let Some(pos) = prefix.rfind("{{")
        && (pos == 0 || prefix.as_bytes()[pos - 1] != b'\\')
        && !prefix[pos..].contains("}}")
    {
        let after = prefix[pos + 2..].trim_start();
        if let Some(rest) = after.strip_prefix("include:") {
            let partial = rest.trim_start();
            if !partial.contains(char::is_whitespace) {
                return Some(partial);
            }
        }
    }
    let trimmed = prefix.trim_start();
    if let Some(after_colons) = trimmed.strip_prefix(":::") {
        let rest = after_colons.trim_start_matches(':').trim_start();
        if let Some(after_kw) = rest.strip_prefix("include")
            && after_kw.chars().next().is_some_and(char::is_whitespace)
        {
            let partial = after_kw.trim_start();
            if !partial.contains(char::is_whitespace) {
                return Some(partial);
            }
        }
    }
    None
}

pub(in crate::lsp) fn include_target_at(
    text: &str,
    cursor: usize,
) -> Option<(String, usize, usize)> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
    if open_fence_before(text, line_start).is_some() {
        return None;
    }
    let line_end = text[cursor..]
        .find('\n')
        .map_or(text.len(), |pos| cursor + pos);
    let raw_line = &text[line_start..line_end];
    let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);

    let leading = line.len() - line.trim_start().len();
    if line[leading..].starts_with(":::") {
        let mut idx = leading + 3;
        while idx < line.len() && line.as_bytes()[idx] == b':' {
            idx += 1;
        }
        while idx < line.len() && line.as_bytes()[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if line[idx..].starts_with("include") {
            let after_kw = idx + "include".len();
            if after_kw < line.len() && line.as_bytes()[after_kw].is_ascii_whitespace() {
                let mut path_start = after_kw;
                while path_start < line.len() && line.as_bytes()[path_start].is_ascii_whitespace() {
                    path_start += 1;
                }
                let path_end = line[path_start..]
                    .find(char::is_whitespace)
                    .map_or(line.len(), |p| path_start + p);
                if path_start < path_end {
                    let abs_start = line_start + path_start;
                    let abs_end = line_start + path_end;
                    if cursor >= abs_start && cursor <= abs_end {
                        return Some((line[path_start..path_end].to_owned(), abs_start, abs_end));
                    }
                }
            }
        }
    }

    let mut scan = 0usize;
    while let Some(rel_open) = line[scan..].find("{{") {
        let open = scan + rel_open;
        if open > 0 && line.as_bytes()[open - 1] == b'\\' {
            scan = open + 2;
            continue;
        }
        let Some(rel_close) = line[open + 2..].find("}}") else {
            break;
        };
        let close = open + 2 + rel_close;
        let inner = &line[open + 2..close];
        let trimmed_ws = inner.len() - inner.trim_start().len();
        if let Some(after_inc) = inner[trimmed_ws..].strip_prefix("include:") {
            let ws_after = after_inc.len() - after_inc.trim_start().len();
            let path_trimmed = after_inc.trim();
            if !path_trimmed.is_empty() && !path_trimmed.contains(char::is_whitespace) {
                let path_start = open + 2 + trimmed_ws + "include:".len() + ws_after;
                let path_end = path_start + path_trimmed.len();
                if cursor >= line_start + open && cursor <= line_start + close + 2 {
                    return Some((
                        path_trimmed.to_owned(),
                        line_start + path_start,
                        line_start + path_end,
                    ));
                }
            }
        }
        scan = close + 2;
    }

    None
}

pub(in crate::lsp) fn target_directive_completion_context(prefix: &str) -> Option<&str> {
    let trimmed = prefix.trim_start();
    let after_colons = trimmed.strip_prefix(":::")?;
    let rest = after_colons.trim_start_matches(':').trim_start();
    let after_kw = ["only", "exclude", "target"].iter().find_map(|kw| {
        if rest
            .get(..kw.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(kw))
            && rest
                .as_bytes()
                .get(kw.len())
                .is_some_and(|&b| matches!(b, b' ' | b'\t' | b'['))
        {
            rest.get(kw.len()..)
        } else {
            None
        }
    })?;
    let args = after_kw.trim_start();
    let partial = args
        .rsplit(|c: char| c == ',' || c.is_ascii_whitespace() || c == '[')
        .next()
        .unwrap_or(args);
    Some(partial)
}

pub(in crate::lsp) fn directive_name_completion_context(prefix: &str) -> Option<&str> {
    let trimmed = prefix.trim_start();
    let after_colons = trimmed.strip_prefix(":::")?.trim_start_matches(':');
    let partial = after_colons.trim_start();
    if partial
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '[' | '{'))
    {
        return None;
    }
    Some(partial)
}

pub(in crate::lsp) fn directive_hover_at(
    text: &str,
    cursor: usize,
) -> Option<(&'static str, usize, usize)> {
    let line_start = text[..cursor].rfind('\n').map_or(0, |pos| pos + 1);
    if open_fence_before(text, line_start).is_some() {
        return None;
    }
    let line_end = text[cursor..]
        .find('\n')
        .map_or(text.len(), |pos| cursor + pos);
    let raw_line = &text[line_start..line_end];
    let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
    let leading = line.len() - line.trim_start().len();
    if !line[leading..].starts_with(":::") {
        return None;
    }
    let mut idx = leading + 3;
    while idx < line.len() && line.as_bytes()[idx] == b':' {
        idx += 1;
    }
    while idx < line.len() && line.as_bytes()[idx].is_ascii_whitespace() {
        idx += 1;
    }
    if idx >= line.len() {
        return None;
    }
    let kw_rel_end = line[idx..]
        .find(|c: char| c.is_ascii_whitespace() || c == '[')
        .unwrap_or(line.len() - idx);
    let kw_end = idx + kw_rel_end;
    let abs_start = line_start + leading;
    let abs_end = line_start + kw_end;
    if cursor < abs_start || cursor > abs_end {
        return None;
    }
    let kw = line[idx..kw_end].to_ascii_lowercase();
    let doc = match kw.as_str() {
        "only" | "target" => {
            "**Target conditional block (`:::only`)**\n\nRenders inner content only when at least one listed target is active in `RenderOptions.targets` or front matter `targets:`."
        }
        "exclude" => {
            "**Target exclusion block (`:::exclude`)**\n\nOmits inner content when any listed target is active in `RenderOptions.targets` or front matter `targets:`."
        }
        "slide-only" | "slides-only" => {
            "**Slide edition block (`:::slide-only`)**\n\nIncluded only when targeting `slides` or `pptx` editions (omitted from `doc`, `handout`, `full`, and `list`)."
        }
        "summary-only" => {
            "**Summary edition block (`:::summary-only`)**\n\nIncluded only when the `summary` target is active."
        }
        "rag-only" => {
            "**RAG edition block (`:::rag-only`)**\n\nIncluded only when the `rag` target is active."
        }
        "include" => {
            "**Markdown include directive (`:::include`)**\n\nExpands the referenced Markdown snippet (stripping its front matter) before parsing."
        }
        "notes" | "speaker-notes" => {
            "**Speaker notes container (`:::notes`)**\n\nHidden from standard outputs unless `preserve_speaker_notes` is enabled."
        }
        "handout" | "doc-only" => {
            "**Handout container (`:::handout`)**\n\nKept in document/handout builds and omitted in `slides`/`pptx`-only editions."
        }
        "internal-only" => {
            "**Internal edition block (`:::internal-only`)**\n\nIncluded only for the `internal` audience edition and omitted from `external` outputs."
        }
        "redacted" => {
            "**Redacted block (`:::redacted`)**\n\nShown in `internal` editions and replaced with `[REDACTED]` in `external` outputs."
        }
        "instructor-only" => {
            "**Instructor edition block (`:::instructor-only`)**\n\nIncluded only when `manual_profile = \"instructor\"` and omitted for `student`."
        }
        "answer" => {
            "**Exercise answer block (`:::answer`)**\n\nShown in `instructor` editions and replaced with an answer blank for `student`."
        }
        "tabs" => {
            "**CSS-only tab group (`:::tabs`)**\n\nGroups `:::tab[Label]` panels using zero-JS radio controls; expands all panels for print/PDF."
        }
        "tab" => {
            "**Tab panel (`:::tab`)**\n\nMust appear inside `:::tabs`. Supports `:::tab[Label] active` or `:::tab[Label] default`."
        }
        "steps" => {
            "**Step-by-step guide (`:::steps`)**\n\nNumbers top-level ordered list items or headings with step badges and a visual timeline rail."
        }
        "columns" => {
            "**Multi-column grid (`:::columns`)**\n\nArranges `:::column` blocks or `:::columnbreak` sections horizontally (`cols=2|3|4`, `ratio=2:1|1:2|...`, `align=start|center|stretch`)."
        }
        "column" => {
            "**Column item (`:::column`)**\n\nExplicit column container inside `:::columns`."
        }
        "columnbreak" => {
            "**Column break (`:::columnbreak`)**\n\nSplits content into adjacent columns inside `:::columns`."
        }
        "cards" => {
            "**Card grid (`:::cards`)**\n\nResponsive grid of `:::card[Title]` panels (optional `2|3|4` or `cols=`)."
        }
        "card" => "**Card panel (`:::card`)**\n\nCard item with optional title inside `:::cards`.",
        "lead" => {
            "**Lead paragraph (`:::lead`)**\n\nEmphasizes introductory prose or slide hero statements with larger typography."
        }
        "center" => {
            "**Centered container (`:::center`)**\n\nCenters text and block figures cleanly without inline CSS."
        }
        "align" => {
            "**Alignment container (`:::align`)**\n\nSets block alignment (`left`, `center`, or `right`)."
        }
        "pagebreak" => {
            "**Page break (`:::pagebreak`)**\n\nEmits an explicit page break for CSS Paged Media / Vivliostyle (optional: `right` / `recto` or `left` / `verso`)."
        }
        "page" => {
            "**Named page container (`:::page <name>`)**\n\nAssigns a CSS named `page` (such as `landscape`, `portrait`, `wide`, `cover`, or `colophon`) for paged typesetting."
        }
        "details" => {
            "**Collapsible disclosure (`:::details`)**\n\nRenders a `<details><summary>` disclosure block (content remains in HTML/searchable)."
        }
        "toc" => {
            "**Table of contents (`:::toc`)**\n\nInserts a generated table of contents linked to document heading IDs (`depth=N` optional)."
        }
        "bibliography" => {
            "**Bibliography placement (`:::bibliography [locale]`)**\n\nPlaces resolved citations at this position instead of the end of the document. Optional BCP 47 tag or Word LCID (e.g. `ja-JP`, `en-US`, `1041`) sets `lang` and `data-locale`."
        }
        "finding-summary" | "finding_summary" => {
            "**Finding summary (`:::finding-summary`)**\n\nStructured security finding summary container (optional title)."
        }
        "ioc" => {
            "**Indicators of Compromise (`:::ioc`)**\n\nRenders `key: value` indicator lines as a structured table (or freeform content otherwise)."
        }
        "timeline" => {
            "**Security timeline (`:::timeline`)**\n\nRenders `- timestamp: event` bullet entries as a chronological `<ol>` timeline."
        }
        "normative" => {
            "**Normative container (`:::normative`)**\n\nMarks a specification section or block as normative (RFC 2119 / ISO/IEC Directives)."
        }
        "informative" | "non-normative" => {
            "**Informative container (`:::informative` / `:::non-normative`)**\n\nMarks explanatory content as non-normative; checked by `informative-normative-keyword` under `--lint-profile standards`."
        }
        "example" => {
            "**Specification example (`:::example`)**\n\nNumbered example container supporting `id=\"ex:...\"` and `title=\"...\"` attributes, referenceable via `@ex:...`."
        }
        "issue" => {
            "**Specification issue (`:::issue`)**\n\nTracks open/resolved specification issues (`id=`, `status=`, `owner=`), aggregated by `:::list-of-issues` and audited by `open-spec-issue`."
        }
        "algorithm" => {
            "**Algorithm container (`:::algorithm`)**\n\nNumbered procedure/algorithm block supporting `id=\"algo:...\"` and `title=\"...\"`, referenceable via `@algo:...`."
        }
        "sidenote" => {
            "**Margin sidenote (`:::sidenote`)**\n\nBlock-level margin sidenote styled for CSS Paged Media (`float: sidenote`) and print output."
        }
        "index" => {
            "**Back-of-book index (`:::index`)**\n\nInserts a generated alphabetical index from `[term]{.index sub=\"...\" sort=\"...\"}` markers across the document or multi-chapter publication."
        }
        "list-of-figures" => {
            "**List of figures (`:::list-of-figures`)**\n\nInserts an auto-generated list of labeled figures across the document or multi-chapter publication."
        }
        "list-of-tables" => {
            "**List of tables (`:::list-of-tables`)**\n\nInserts an auto-generated list of labeled tables across the document or multi-chapter publication."
        }
        "list-of-requirements" => {
            "**List of requirements (`:::list-of-requirements`)**\n\nInserts an auto-generated index of `:::requirement` blocks across the document or multi-chapter publication."
        }
        "list-of-issues" => {
            "**List of issues (`:::list-of-issues`)**\n\nInserts an auto-generated summary of `:::issue` containers across the document or multi-chapter publication."
        }
        _ => return None,
    };
    Some((doc, abs_start, abs_end))
}

pub(in crate::lsp) fn format_policy_hover(item: &PolicyItem, source_label: Option<&str>) -> String {
    let mut md = format!("**Policy `{}`**: {}", item.id, item.title);
    if let Some(source) = source_label {
        md.push_str(&format!(" (`{source}`)"));
    }
    if let Some(brief) = &item.brief {
        md.push_str(&format!("\n\n{brief}"));
    } else if let Some(first) = item.overview.first() {
        md.push_str(&format!("\n\n{first}"));
    }
    let mut details = Vec::new();
    if let Some(pillar) = &item.pillar {
        details.push(format!("- Pillar: {pillar}"));
    }
    if let Some(category) = &item.category {
        details.push(format!("- Category: {category}"));
    }
    if let Some(lead) = &item.lead_ministry {
        details.push(format!("- Lead: {lead}"));
    }
    if let Some(deadline) = &item.deadline {
        details.push(format!("- Deadline: {deadline}"));
    }
    if !item.tags.is_empty() {
        details.push(format!("- Tags: {}", item.tags.join(", ")));
    }
    if !details.is_empty() {
        md.push_str(&format!("\n\n{}", details.join("\n")));
    }
    md
}

pub(in crate::lsp) fn collect_include_spans(text: &str) -> Vec<(String, usize, usize)> {
    if !text.contains(":::") && !text.contains("include:") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    let mut offset = 0usize;
    for raw_line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += raw_line.len();
        let line = raw_line.strip_suffix('\n').unwrap_or(raw_line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let trimmed = line.trim_start();
        if let Some((fc, width)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if let Some((fc, width, _)) = parse_code_fence_opener(trimmed) {
            fence = Some((fc, width));
            continue;
        }
        if trimmed.starts_with(":::") {
            let leading = line.len() - trimmed.len();
            let mut idx = leading + 3;
            while idx < line.len() && line.as_bytes()[idx] == b':' {
                idx += 1;
            }
            while idx < line.len() && line.as_bytes()[idx].is_ascii_whitespace() {
                idx += 1;
            }
            if let Some(after) = line[idx..].strip_prefix("include")
                && after.chars().next().is_some_and(char::is_whitespace)
            {
                let mut p_start = idx + "include".len();
                while p_start < line.len() && line.as_bytes()[p_start].is_ascii_whitespace() {
                    p_start += 1;
                }
                let raw_tail = &line[p_start..];
                let trimmed_tail = raw_tail.trim_end();
                let unquoted = trimmed_tail.trim_matches(|c| c == '"' || c == '\'').trim();
                let path = if trimmed_tail.starts_with(['"', '\'']) {
                    unquoted
                } else {
                    trimmed_tail
                        .split_whitespace()
                        .next()
                        .unwrap_or("")
                        .trim_matches(|c| c == '"' || c == '\'')
                };
                if !path.is_empty()
                    && let Some(rel) = raw_tail.find(path)
                {
                    let span_start = line_start + p_start + rel;
                    out.push((path.to_owned(), span_start, span_start + path.len()));
                }
            }
            continue;
        }
        let mut scan = 0usize;
        while let Some(rel) = line[scan..].find("{{") {
            let open = scan + rel;
            if open > 0 && line.as_bytes()[open - 1] == b'\\' {
                scan = open + 2;
                continue;
            }
            let Some(rel_close) = line[open + 2..].find("}}") else {
                break;
            };
            let close = open + 2 + rel_close;
            let inner = &line[open + 2..close];
            let trimmed_ws = inner.len() - inner.trim_start().len();
            if let Some(after_inc) = inner[trimmed_ws..].strip_prefix("include:") {
                let ws_after = after_inc.len() - after_inc.trim_start().len();
                let path = after_inc.trim();
                if !path.is_empty() && !path.contains(char::is_whitespace) {
                    let start = line_start + open + 2 + trimmed_ws + "include:".len() + ws_after;
                    out.push((path.to_owned(), start, start + path.len()));
                }
            }
            scan = close + 2;
        }
    }
    out
}
