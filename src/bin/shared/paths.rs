// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeSet, ffi::OsStr, path::Path};

use serde_json::Value;
use sorane_mark::Metadata;

pub(crate) fn is_markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

pub(crate) fn is_skipped_dir_name(name: &OsStr) -> bool {
    let lossy = name.to_string_lossy();
    lossy.starts_with('.') || matches!(lossy.as_ref(), "target" | "node_modules")
}

pub(crate) fn normalize_display_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    raw.strip_prefix("./").unwrap_or(&raw).to_owned()
}

pub(crate) fn parent_dir_or_dot(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}

pub(crate) fn normalize_workspace_path(raw: &str) -> String {
    let replaced = raw.trim().replace('\\', "/");
    let is_abs = replaced.starts_with('/');
    let mut stack: Vec<&str> = Vec::new();
    for part in replaced.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if let Some(&top) = stack.last()
                    && top != ".."
                {
                    stack.pop();
                } else if !is_abs {
                    stack.push("..");
                }
            }
            _ => stack.push(part),
        }
    }
    let joined = stack.join("/");
    if is_abs { format!("/{joined}") } else { joined }
}

pub(crate) fn resolve_workspace_path(from_file: &str, rel_target: &str) -> String {
    let norm_from = normalize_workspace_path(from_file);
    let replaced = rel_target.trim().replace('\\', "/");
    if replaced.starts_with('/') {
        return normalize_workspace_path(&replaced);
    }
    let base_dir = match norm_from.rfind('/') {
        Some(pos) => &norm_from[..pos],
        None => "",
    };
    if base_dir.is_empty() {
        normalize_workspace_path(&replaced)
    } else {
        normalize_workspace_path(&format!("{base_dir}/{replaced}"))
    }
}

pub(crate) fn extract_include_paths(source: &str) -> Vec<String> {
    if !source.contains(":::") && !source.contains("include:") {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut fence: Option<(u8, usize)> = None;
    for raw_line in source.split_inclusive('\n') {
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
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fc = trimmed.as_bytes()[0];
            let width = trimmed.bytes().take_while(|&b| b == fc).count();
            if fc == b'~' || !trimmed[width..].contains('`') {
                fence = Some((fc, width));
                continue;
            }
        }
        if let Some(after) = trimmed.strip_prefix(":::") {
            let rest = after.trim_start_matches(':').trim_start();
            if let Some(after_inc) = rest.strip_prefix("include")
                && after_inc.chars().next().is_some_and(char::is_whitespace)
            {
                let path = after_inc
                    .trim()
                    .trim_matches(|c| c == '"' || c == '\'')
                    .trim();
                if !path.is_empty() {
                    out.push(path.to_owned());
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
            let inner = line[open + 2..close].trim();
            if let Some(after_inc) = inner.strip_prefix("include:") {
                let path = after_inc.trim();
                if !path.is_empty() && !path.contains(char::is_whitespace) {
                    out.push(path.to_owned());
                }
            }
            scan = close + 2;
        }
    }
    out
}

pub(crate) fn extract_metadata_targets(metadata: &Metadata, out: &mut BTreeSet<String>) {
    let Some(val) = metadata.values.get("targets") else {
        return;
    };
    match val {
        Value::Array(arr) => {
            for item in arr {
                if let Some(s) = item.as_str() {
                    let norm = s.trim().to_ascii_lowercase();
                    if !norm.is_empty() {
                        out.insert(norm);
                    }
                }
            }
        }
        Value::String(s) => {
            for part in s.split(',') {
                let norm = part.trim().to_ascii_lowercase();
                if !norm.is_empty() {
                    out.insert(norm);
                }
            }
        }
        _ => {}
    }
}

pub(crate) fn extract_target_tokens_from_source(source: &str, out: &mut BTreeSet<String>) {
    let mut fence: Option<(u8, usize)> = None;
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some((fc, width)) = fence {
            let run = trimmed.bytes().take_while(|&b| b == fc).count();
            if run >= width && trimmed[run..].trim().is_empty() {
                fence = None;
            }
            continue;
        }
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            let fc = trimmed.as_bytes()[0];
            let width = trimmed.bytes().take_while(|&b| b == fc).count();
            if fc == b'~' || !trimmed[width..].contains('`') {
                fence = Some((fc, width));
                continue;
            }
        }
        let Some(after) = trimmed.strip_prefix(":::") else {
            continue;
        };
        let info = after.trim_start_matches(':').trim();
        if info.is_empty() {
            continue;
        }
        let lower = info.to_ascii_lowercase();
        if matches!(lower.as_str(), "slide-only" | "slides-only") {
            out.insert("slides".into());
            out.insert("pptx".into());
            continue;
        }
        if lower == "summary-only" {
            out.insert("summary".into());
            continue;
        }
        if lower == "rag-only" {
            out.insert("rag".into());
            continue;
        }
        let rest = ["only", "target", "exclude"].iter().find_map(|kw| {
            if info
                .get(..kw.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(kw))
                && info
                    .as_bytes()
                    .get(kw.len())
                    .is_some_and(|&b| matches!(b, b' ' | b'\t' | b'['))
            {
                info.get(kw.len()..).map(str::trim)
            } else {
                None
            }
        });
        let Some(rest) = rest else {
            continue;
        };
        let inner = if let Some(bracketed) = rest.strip_prefix('[') {
            match bracketed.find(']') {
                Some(end) if bracketed[end + 1..].trim().is_empty() => &bracketed[..end],
                _ => continue,
            }
        } else {
            rest
        };
        for tok in inner.split(|c: char| c == ',' || c.is_ascii_whitespace()) {
            let norm = tok.trim().to_ascii_lowercase();
            if !norm.is_empty() {
                out.insert(norm);
            }
        }
    }
}
