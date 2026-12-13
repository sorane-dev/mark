// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use crate::inline::escape;

const NO_NEWLINE: &str = "\\ No newline at end of file";

pub(crate) fn render(source: &str, title: Option<&str>) -> Result<String, String> {
    let lines: Vec<_> = source.trim_start_matches('\u{feff}').lines().collect();
    let mut remaining = lines.as_slice();
    let mut html = String::from("<figure class=\"patch-preview\">");
    if let Some(title) = title {
        write!(html, "<figcaption>{}</figcaption>", escape(title)).unwrap();
    }
    let mut files = 0;
    while let Some(line) = remaining.first() {
        if line.is_empty() {
            remaining = &remaining[1..];
            continue;
        }
        file(&mut remaining, &mut html)
            .map_err(|message| format!("line {}: {message}", lines.len() - remaining.len() + 1))?;
        files += 1;
    }
    if files == 0 {
        return Err("expected a unified diff".into());
    }
    html.push_str("</figure>\n");
    Ok(html)
}

fn file(lines: &mut &[&str], html: &mut String) -> Result<(), &'static str> {
    let git_header = take_prefix(lines, "diff --git ");
    let mut metadata = Vec::new();
    if git_header.is_some() {
        let header = [
            "old mode ",
            "new mode ",
            "deleted file mode ",
            "new file mode ",
            "copy from ",
            "copy to ",
            "rename from ",
            "rename to ",
            "similarity index ",
            "dissimilarity index ",
            "index ",
            "Binary files ",
        ];
        while let [line, rest @ ..] = *lines {
            if !header.iter().any(|prefix| line.starts_with(prefix)) {
                break;
            }
            metadata.push(*line);
            *lines = rest;
        }
    }
    let paths = if let Some(old) = take_prefix(lines, "--- ") {
        let new = take_prefix(lines, "+++ ").ok_or("expected the new file header")?;
        Some((path_label(old), path_label(new)))
    } else {
        None
    };
    let has_changes = lines.first().is_some_and(|line| line.starts_with("@@ "));
    if !has_changes && (paths.is_some() || metadata.is_empty()) {
        return Err("expected a unified diff hunk or a Git file change");
    }
    if !has_changes
        && !lines
            .first()
            .is_none_or(|line| line.is_empty() || line.starts_with("diff --git "))
    {
        return Err("expected a text hunk or the next Git file header");
    }
    html.push_str("<div class=\"patch-file\">");
    let label = match paths {
        Some((old, new)) => format!("{} → {}", escape(old), escape(new)),
        None => git_header.map_or_else(|| "Unified diff".into(), escape),
    };
    if has_changes {
        write!(
            html,
            "<table><caption>{label}</caption><thead><tr><th scope=\"col\">Old</th><th scope=\"col\">New</th><th scope=\"col\">Change</th></tr></thead>"
        ).unwrap();
        while let Some(header) = take_prefix(lines, "@@ ") {
            hunk(header, lines, html)?;
        }
        html.push_str("</table>");
    } else {
        write!(html, "<p class=\"patch-file-label\">{label}</p>").unwrap();
    }
    if !metadata.is_empty() {
        html.push_str("<ul class=\"patch-metadata\">");
        for line in metadata {
            write!(html, "<li><code>{}</code></li>", escape(line)).unwrap();
        }
        html.push_str("</ul>");
    }
    html.push_str("</div>");
    Ok(())
}

fn path_label(path: &str) -> &str {
    path.split('\t').next().unwrap_or(path)
}

fn take_prefix<'a>(lines: &mut &[&'a str], prefix: &str) -> Option<&'a str> {
    let [first, rest @ ..] = *lines else {
        return None;
    };
    let result = first.strip_prefix(prefix)?;
    *lines = rest;
    Some(result)
}

fn range(field: &str, sign: char) -> Option<(u64, u64)> {
    let field = field.strip_prefix(sign)?;
    let (start, count) = field.split_once(',').unwrap_or((field, "1"));
    if !start
        .bytes()
        .chain(count.bytes())
        .all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let start: u64 = start.parse().ok()?;
    let count: u64 = count.parse().ok()?;
    if start == 0 && count != 0 {
        return None;
    }
    Some((start, start.checked_add(count)?))
}

fn hunk(header: &str, lines: &mut &[&str], html: &mut String) -> Result<(), &'static str> {
    let (ranges, section) = header.split_once(" @@").ok_or("invalid hunk header")?;
    if !section.is_empty() && !section.starts_with([' ', '\t']) {
        return Err("invalid hunk header");
    }
    let [old_range, new_range] = ranges.split_ascii_whitespace().collect::<Vec<_>>()[..] else {
        return Err("invalid hunk ranges");
    };
    let (mut old, end_old) = range(old_range, '-').ok_or("invalid old line range")?;
    let (mut new, end_new) = range(new_range, '+').ok_or("invalid new line range")?;
    if old == end_old && new == end_new {
        return Err("empty hunk");
    }
    write!(
        html,
        "<tbody><tr class=\"patch-hunk\"><th colspan=\"3\" scope=\"rowgroup\"><code>@@ {}</code></th></tr>",
        escape(header)
    ).unwrap();
    while old < end_old || new < end_new {
        let [line, rest @ ..] = *lines else {
            return Err("truncated hunk");
        };
        let (class, old_line, new_line) = match line.as_bytes().first() {
            Some(b' ') if old < end_old && new < end_new => ("context", true, true),
            Some(b'-') if old < end_old => ("removed", true, false),
            Some(b'+') if new < end_new => ("added", false, true),
            _ => return Err("line does not match the hunk ranges"),
        };
        write!(html, "<tr class=\"patch-{class}\">").unwrap();
        line_number(html, &mut old, old_line);
        line_number(html, &mut new, new_line);
        html.push_str("<td><code class=\"patch-line\">");
        if old_line && new_line {
            html.push_str(&escape(line));
        } else {
            let tag = if old_line { "del" } else { "ins" };
            write!(html, "<{tag}>{}</{tag}>", escape(line)).unwrap();
        }
        html.push_str("</code></td></tr>");
        *lines = rest;
        if lines.first() == Some(&NO_NEWLINE) {
            html.push_str("<tr class=\"patch-note\"><td colspan=\"3\"><code>\\ No newline at end of file</code></td></tr>");
            *lines = &lines[1..];
        }
    }
    html.push_str("</tbody>");
    Ok(())
}

fn line_number(html: &mut String, number: &mut u64, present: bool) {
    html.push_str("<td class=\"patch-number\">");
    if present {
        write!(html, "{number}").unwrap();
        *number += 1;
    }
    html.push_str("</td>");
}
