// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    fmt::Write as _,
    path::{Component, Path, PathBuf},
};

use serde_json::Value;

use super::WorkspaceDoc;

pub(super) fn normalize_workspace_path_str(raw: &str) -> String {
    crate::cli_support::paths::normalize_workspace_path(raw)
}

pub(super) fn resolve_relative_rel_path(from_norm_file: &str, rel_target: &str) -> String {
    crate::cli_support::paths::resolve_workspace_path(from_norm_file, rel_target)
}

pub(crate) fn target_has_fragment(
    doc: &WorkspaceDoc,
    frag: &str,
    allow_heading_text: bool,
) -> bool {
    let decoded = percent_decode(frag);
    if let Some(analysis) = &doc.analysis {
        if analysis.headings.iter().any(|h| {
            h.id == frag
                || h.id == decoded
                || (allow_heading_text
                    && (h.text.eq_ignore_ascii_case(frag) || h.text.eq_ignore_ascii_case(&decoded)))
        }) {
            return true;
        }
        if analysis
            .labels
            .iter()
            .any(|l| l.id == frag || l.id == decoded)
        {
            return true;
        }
    }
    doc.extra_anchors.contains(frag) || doc.extra_anchors.contains(decoded.as_str())
}

pub(crate) fn doc_title(doc: &WorkspaceDoc) -> Option<String> {
    let analysis = doc.analysis.as_ref()?;
    if let Some(title) = analysis
        .metadata
        .as_ref()
        .and_then(|m| m.values.get("title"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return Some(title.to_owned());
    }
    analysis
        .headings
        .iter()
        .find(|h| h.level == 1 && !h.text.trim().is_empty())
        .map(|h| h.text.trim().to_owned())
}

pub(crate) fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri
        .get(..7)
        .filter(|scheme| scheme.eq_ignore_ascii_case("file://"))
        .map(|_| &uri[7..])?;
    let raw_path = if rest.starts_with('/') {
        rest
    } else {
        rest.get(..10)
            .filter(|host| host.eq_ignore_ascii_case("localhost/"))
            .map(|_| &rest[9..])?
    };
    let decoded = percent_decode(raw_path);
    let bytes = decoded.as_bytes();
    if bytes.len() >= 3
        && bytes[0] == b'/'
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && (bytes.len() == 3 || bytes[3] == b'/')
    {
        let drive = bytes[1].to_ascii_uppercase() as char;
        return Some(PathBuf::from(format!("{drive}{}", &decoded[2..])));
    }
    Some(PathBuf::from(decoded))
}

pub(crate) fn path_to_uri(path: &Path) -> String {
    let norm = normalize_lexical(path);
    let mut raw = norm.to_string_lossy().replace('\\', "/");
    if raw.len() >= 2 && raw.as_bytes()[0].is_ascii_alphabetic() && raw.as_bytes()[1] == b':' {
        let upper = raw.as_bytes()[0].to_ascii_uppercase() as char;
        raw.replace_range(..1, &upper.to_string());
    }
    let mut encoded = String::from("file://");
    if !raw.starts_with('/') {
        encoded.push('/');
    }
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~' | b':') {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

pub(crate) fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !matches!(
                    out.components().next_back(),
                    None | Some(Component::RootDir | Component::Prefix(_) | Component::ParentDir)
                ) {
                    out.pop();
                } else if !out.is_absolute() {
                    out.push(Component::ParentDir.as_os_str());
                }
            }
            Component::Normal(seg) => out.push(seg),
        }
    }
    out
}

pub(crate) fn relative_path_between(from_dir: &Path, to_file: &Path) -> String {
    let from = normalize_lexical(from_dir);
    let to = normalize_lexical(to_file);
    let from_parts: Vec<Component<'_>> = from.components().collect();
    let to_parts: Vec<Component<'_>> = to.components().collect();
    let mut common = 0usize;
    while common < from_parts.len()
        && common < to_parts.len()
        && from_parts[common] == to_parts[common]
    {
        common += 1;
    }
    let mut segments = Vec::new();
    for part in &from_parts[common..] {
        if matches!(part, Component::Normal(_)) {
            segments.push("..".to_owned());
        }
    }
    for part in &to_parts[common..] {
        match part {
            Component::Normal(seg) => segments.push(seg.to_string_lossy().into_owned()),
            Component::ParentDir => segments.push("..".to_owned()),
            _ => {}
        }
    }
    segments.join("/")
}

pub(super) fn dedup_roots(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in roots {
        let norm = normalize_lexical(&root);
        if !out.contains(&norm) {
            out.push(norm);
        }
    }
    out
}

pub(super) fn compute_rel_parts(
    roots: &[PathBuf],
    path: Option<&Path>,
    uri: &str,
) -> (String, String) {
    let rel_path = if let Some(path) = path {
        roots
            .iter()
            .find_map(|root| {
                path.strip_prefix(root)
                    .ok()
                    .map(|rel| rel.to_string_lossy().replace('\\', "/"))
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                path.file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| uri.to_owned())
            })
    } else {
        uri.rsplit('/').next().unwrap_or(uri).to_owned()
    };
    let rel_stem = strip_md_extension(&rel_path).to_owned();
    (rel_path, rel_stem)
}

pub(super) fn strip_md_extension(path: &str) -> &str {
    let bytes = path.as_bytes();
    if bytes.len() >= 9 && bytes[bytes.len() - 9..].eq_ignore_ascii_case(b".markdown") {
        &path[..path.len() - 9]
    } else if bytes.len() >= 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".md") {
        &path[..path.len() - 3]
    } else {
        path
    }
}

pub(super) fn normalize_rel_str(raw: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in raw.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

pub(super) fn is_markdown_file(path: &Path) -> bool {
    crate::cli_support::paths::is_markdown_file(path)
}

pub(super) fn is_skipped_dir(name: &std::ffi::OsStr) -> bool {
    crate::cli_support::paths::is_skipped_dir_name(name)
}

pub(super) fn is_external_target(target: &str) -> bool {
    target.contains("://")
        || target.starts_with("mailto:")
        || target.starts_with("tel:")
        || target.starts_with("data:")
        || target.starts_with("javascript:")
        || target.starts_with('#')
}

pub(crate) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
