// SPDX-License-Identifier: MIT OR Apache-2.0

use std::path::{Path, PathBuf};

use super::{WorkspaceDoc, WorkspaceIndex, paths::*};

impl WorkspaceIndex {
    pub(crate) fn resolve_include(&self, from_uri: &str, raw_path: &str) -> Option<&WorkspaceDoc> {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            return None;
        }
        self.resolve_relative_link(from_uri, trimmed).or_else(|| {
            let clean = trimmed.replace('\\', "/");
            let stripped = clean.trim_start_matches("./").trim_start_matches('/');
            let norm = normalize_rel_str(stripped);
            let uri = self.by_rel_path.get(&norm)?.iter().next()?;
            self.docs.get(uri)
        })
    }

    pub(crate) fn resolve_relative_link(
        &self,
        current_uri: &str,
        raw_path: &str,
    ) -> Option<&WorkspaceDoc> {
        let path_part = raw_path
            .split('#')
            .next()
            .unwrap_or(raw_path)
            .split('?')
            .next()
            .unwrap_or(raw_path)
            .trim();
        if path_part.is_empty() || is_external_target(path_part) {
            return None;
        }
        let decoded = percent_decode(path_part);
        let decoded = decoded.trim();
        if decoded.is_empty() {
            return None;
        }

        let current_path = self
            .docs
            .get(current_uri)
            .and_then(|d| d.path.clone())
            .or_else(|| uri_to_path(current_uri).map(|p| normalize_lexical(&p)));

        let mut base_candidates: Vec<PathBuf> = Vec::new();
        if let Some(rooted) = decoded.strip_prefix('/') {
            for root in &self.roots {
                base_candidates.push(normalize_lexical(&root.join(rooted)));
            }
        } else if let Some(cur) = current_path.as_deref()
            && let Some(parent) = cur.parent()
        {
            base_candidates.push(normalize_lexical(&parent.join(decoded)));
        } else {
            for root in &self.roots {
                base_candidates.push(normalize_lexical(&root.join(decoded)));
            }
        }

        for candidate in &base_candidates {
            if !self.roots.is_empty() && !self.roots.iter().any(|root| candidate.starts_with(root))
            {
                continue;
            }
            if let Some(doc) = self.find_by_path_with_md_fallback(candidate) {
                return Some(doc);
            }
        }
        None
    }

    fn find_by_path_with_md_fallback(&self, candidate: &Path) -> Option<&WorkspaceDoc> {
        if let Some(doc) = self.find_by_exact_path(candidate) {
            return Some(doc);
        }
        if !is_markdown_file(candidate) {
            let raw = candidate.to_string_lossy();
            for ext in [".md", ".markdown"] {
                let with_ext = PathBuf::from(format!("{raw}{ext}"));
                if let Some(doc) = self.find_by_exact_path(&with_ext) {
                    return Some(doc);
                }
            }
        }
        None
    }

    fn find_by_exact_path(&self, target: &Path) -> Option<&WorkspaceDoc> {
        let uri = self.by_path.get(target)?;
        self.docs.get(uri)
    }

    pub(crate) fn resolve_wikilink(
        &self,
        current_uri: &str,
        raw_note: &str,
    ) -> Option<&WorkspaceDoc> {
        let note_part = raw_note.split('#').next().unwrap_or(raw_note).trim();
        if note_part.is_empty() {
            return None;
        }
        let normalized = strip_md_extension(
            note_part
                .replace('\\', "/")
                .trim_start_matches("./")
                .trim_start_matches('/'),
        )
        .to_owned();
        if normalized.is_empty() {
            return None;
        }

        if let Some(cur_rel) = self.docs.get(current_uri).map(|d| d.rel_path.as_str())
            && let Some((cur_dir, _)) = cur_rel.rsplit_once('/')
        {
            let joined = normalize_rel_str(&format!("{cur_dir}/{normalized}"));
            if let Some(uri) = self.by_rel_stem.get(&joined).and_then(|s| s.iter().next())
                && let Some(doc) = self.docs.get(uri)
            {
                return Some(doc);
            }
        }

        if let Some(uri) = self
            .by_rel_stem
            .get(&normalized)
            .and_then(|s| s.iter().next())
            && let Some(doc) = self.docs.get(uri)
        {
            return Some(doc);
        }

        let needle_leaf = normalized.rsplit('/').next().unwrap_or(&normalized);
        if let Some(uri) = self.by_leaf.get(needle_leaf).and_then(|s| s.iter().next())
            && let Some(doc) = self.docs.get(uri)
        {
            return Some(doc);
        }

        let lower_norm = normalized.to_lowercase();
        if let Some(uri) = self
            .by_rel_stem_lower
            .get(&lower_norm)
            .and_then(|s| s.iter().next())
            && let Some(doc) = self.docs.get(uri)
        {
            return Some(doc);
        }

        let lower_leaf = needle_leaf.to_lowercase();
        let uri = self.by_leaf_lower.get(&lower_leaf)?.iter().next()?;
        self.docs.get(uri)
    }

    pub(crate) fn resolve_markdown_link_rel(
        &self,
        from_rel_path: &str,
        path_part: &str,
    ) -> (Option<&WorkspaceDoc>, String) {
        let decoded_path = percent_decode(path_part);
        let resolved_decoded = resolve_relative_rel_path(from_rel_path, &decoded_path);
        if let Some(uri) = self
            .by_rel_path
            .get(&resolved_decoded)
            .and_then(|s| s.iter().next())
        {
            return (self.docs.get(uri), resolved_decoded);
        }
        if decoded_path == path_part {
            return (None, resolved_decoded);
        }
        let resolved_raw = resolve_relative_rel_path(from_rel_path, path_part);
        if let Some(uri) = self
            .by_rel_path
            .get(&resolved_raw)
            .and_then(|s| s.iter().next())
        {
            return (self.docs.get(uri), resolved_raw);
        }
        (None, resolved_decoded)
    }

    pub(crate) fn resolve_wikilink_for_lint(&self, note_part: &str) -> Option<&WorkspaceDoc> {
        let norm_note = strip_md_extension(&normalize_workspace_path_str(note_part)).to_lowercase();
        if let Some(uri) = self
            .by_rel_stem_lower
            .get(&norm_note)
            .and_then(|s| s.iter().next())
        {
            return self.docs.get(uri);
        }
        if !norm_note.contains('/')
            && let Some(set) = self.by_leaf_lower.get(&norm_note)
            && set.len() == 1
            && let Some(uri) = set.iter().next()
        {
            return self.docs.get(uri);
        }
        None
    }

    pub(crate) fn resolve_include_rel(
        &self,
        from_rel_path: &str,
        inc_path: &str,
    ) -> Option<&WorkspaceDoc> {
        let resolved = resolve_relative_rel_path(from_rel_path, inc_path);
        if let Some(uri) = self
            .by_rel_path
            .get(&resolved)
            .and_then(|s| s.iter().next())
            && let Some(doc) = self.docs.get(uri)
        {
            return Some(doc);
        }
        if !inc_path.starts_with("./") && !inc_path.starts_with("../") {
            let norm_direct = normalize_workspace_path_str(inc_path);
            if let Some(uri) = self
                .by_rel_path
                .get(&norm_direct)
                .and_then(|s| s.iter().next())
            {
                return self.docs.get(uri);
            }
        }
        None
    }

    pub(crate) fn resolve_fence_src(
        &self,
        current_uri: &str,
        raw_path: &str,
    ) -> Result<PathBuf, &'static str> {
        let Some(safe_rel) = sorane_mark::is_safe_relative_asset_path(raw_path) else {
            return Err("fence src= path must be a safe relative path without '..'");
        };
        let current_path = self
            .docs
            .get(current_uri)
            .and_then(|d| d.path.clone())
            .or_else(|| uri_to_path(current_uri).map(|p| normalize_lexical(&p)));
        let base_dir = current_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.roots.first().cloned())
            .ok_or("no workspace or document directory available to resolve src=")?;

        let candidate = base_dir.join(&safe_rel);
        let canon = std::fs::canonicalize(&candidate).map_err(|_| "referenced file not found")?;

        let allowed_roots: Vec<PathBuf> = if self.roots.is_empty() {
            std::fs::canonicalize(&base_dir).into_iter().collect()
        } else {
            self.roots
                .iter()
                .filter_map(|r| std::fs::canonicalize(r).ok())
                .collect()
        };
        if !allowed_roots.iter().any(|root| canon.starts_with(root)) {
            return Err("fence src= path escapes workspace root");
        }
        if !canon.is_file() {
            return Err("fence src= target is not a regular file");
        }
        Ok(canon)
    }

    pub(crate) fn list_fence_src_candidates(
        &self,
        current_uri: &str,
        partial: &str,
    ) -> Vec<String> {
        let current_path = self
            .docs
            .get(current_uri)
            .and_then(|d| d.path.clone())
            .or_else(|| uri_to_path(current_uri).map(|p| normalize_lexical(&p)));
        let Some(base_dir) = current_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .or_else(|| self.roots.first().cloned())
        else {
            return Vec::new();
        };
        let norm_partial = partial.trim().replace('\\', "/");
        let strip_dot = norm_partial.strip_prefix("./").unwrap_or(&norm_partial);
        let mut results = Vec::new();
        let mut stack: Vec<(PathBuf, usize)> = vec![(base_dir.clone(), 0)];
        while let Some((dir, depth)) = stack.pop() {
            if depth > 4 || results.len() >= 256 {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            children.sort();
            for path in children {
                let Ok(meta) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                if meta.is_dir() {
                    if path.file_name().is_some_and(|name| !is_skipped_dir(name)) {
                        stack.push((path, depth + 1));
                    }
                    continue;
                }
                if !meta.is_file() || current_path.as_deref() == Some(path.as_path()) {
                    continue;
                }
                if let Ok(rel) = path.strip_prefix(&base_dir) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    if rel_str.starts_with(strip_dot) {
                        let label = if norm_partial.starts_with("./") {
                            format!("./{rel_str}")
                        } else {
                            rel_str
                        };
                        results.push(label);
                        if results.len() >= 256 {
                            break;
                        }
                    }
                }
            }
        }
        results.sort();
        results
    }
}
