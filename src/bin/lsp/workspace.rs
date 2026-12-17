// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fmt::Write as _,
    fs,
    path::{Component, Path, PathBuf},
};

use serde_json::Value;
use sorane_mark::{
    DocumentAnalysis, PolicyItem, RenderOptions, TextSpan, analyze, extract_policies_from_fences,
};

use super::{
    helpers::{collect_include_spans, extract_target_tokens_from_source},
    utf16::{Utf16Index, compute_line_starts},
};

pub(crate) const MAX_WORKSPACE_FILES: usize = 2000;
pub(crate) const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;

pub(crate) struct WorkspaceDoc {
    pub(crate) uri: String,
    pub(crate) path: Option<PathBuf>,
    pub(crate) rel_path: String,
    pub(crate) rel_stem: String,
    pub(crate) text: String,
    pub(crate) line_starts: Vec<usize>,
    pub(crate) analysis: Option<DocumentAnalysis>,
    pub(crate) policies: Vec<(PolicyItem, TextSpan)>,
    pub(crate) policy_ids: HashSet<String>,
    pub(crate) targets: BTreeSet<String>,
    pub(crate) include_refs: Vec<(String, usize, usize)>,
    pub(crate) extra_anchors: HashSet<String>,
}

impl WorkspaceDoc {
    pub(crate) fn utf16_index(&self) -> Utf16Index<'_> {
        Utf16Index::with_starts(&self.text, &self.line_starts)
    }
}

fn analyze_doc_parts(
    text: &str,
    render_options: &RenderOptions,
) -> (Option<DocumentAnalysis>, Vec<(PolicyItem, TextSpan)>) {
    let analysis = analyze(text, render_options).ok();
    let policies = analysis
        .as_ref()
        .map(|a| extract_policies_from_fences(&a.fences))
        .unwrap_or_default();
    (analysis, policies)
}

struct DocDerived {
    policy_ids: HashSet<String>,
    targets: BTreeSet<String>,
    include_refs: Vec<(String, usize, usize)>,
    extra_anchors: HashSet<String>,
}

fn compute_doc_derived(
    text: &str,
    analysis: Option<&DocumentAnalysis>,
    policies: &[(PolicyItem, TextSpan)],
) -> DocDerived {
    let mut policy_ids = HashSet::with_capacity(policies.len());
    let mut extra_anchors = HashSet::with_capacity(policies.len());
    for (item, _) in policies {
        policy_ids.insert(item.id.clone());
        extra_anchors.insert(format!("policy-{}", item.id.trim()));
    }
    let mut targets = BTreeSet::new();
    extract_target_tokens_from_source(text, &mut targets);
    if let Some(a) = analysis {
        if let Some(meta) = a.metadata.as_ref()
            && let Some(val) = meta.values.get("targets")
        {
            match val {
                Value::Array(arr) => {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            let norm = s.trim().to_ascii_lowercase();
                            if !norm.is_empty() {
                                targets.insert(norm);
                            }
                        }
                    }
                }
                Value::String(s) => {
                    for part in s.split(',') {
                        let norm = part.trim().to_ascii_lowercase();
                        if !norm.is_empty() {
                            targets.insert(norm);
                        }
                    }
                }
                _ => {}
            }
        }
        for (idx, note) in a.footnotes.iter().enumerate() {
            let number = idx + 1;
            extra_anchors.insert(format!("sorane-fn-{number}"));
            for r in 1..=note.references.len() {
                extra_anchors.insert(format!("sorane-fnref-{number}-{r}"));
            }
        }
    }
    let include_refs = collect_include_spans(text);
    DocDerived {
        policy_ids,
        targets,
        include_refs,
        extra_anchors,
    }
}

fn build_workspace_doc(
    uri: String,
    path: Option<PathBuf>,
    rel_path: String,
    rel_stem: String,
    text: String,
    render_options: &RenderOptions,
) -> WorkspaceDoc {
    let line_starts = compute_line_starts(&text);
    let (analysis, policies) = analyze_doc_parts(&text, render_options);
    let derived = compute_doc_derived(&text, analysis.as_ref(), &policies);
    WorkspaceDoc {
        uri,
        path,
        rel_path,
        rel_stem,
        text,
        line_starts,
        analysis,
        policies,
        policy_ids: derived.policy_ids,
        targets: derived.targets,
        include_refs: derived.include_refs,
        extra_anchors: derived.extra_anchors,
    }
}

#[derive(Default)]
pub(crate) struct WorkspaceIndex {
    roots: Vec<PathBuf>,
    docs: BTreeMap<String, WorkspaceDoc>,
    by_path: HashMap<PathBuf, String>,
    by_rel_path: HashMap<String, BTreeSet<String>>,
    by_rel_stem: HashMap<String, BTreeSet<String>>,
    by_rel_stem_lower: HashMap<String, BTreeSet<String>>,
    by_leaf: HashMap<String, BTreeSet<String>>,
    by_leaf_lower: HashMap<String, BTreeSet<String>>,
    by_policy_id: HashMap<String, BTreeSet<(String, usize)>>,
}

impl WorkspaceIndex {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn len(&self) -> usize {
        self.docs.len()
    }

    fn index_doc_entries(&mut self, doc: &WorkspaceDoc) {
        if let Some(ref p) = doc.path {
            self.by_path.insert(p.clone(), doc.uri.clone());
        }
        self.by_rel_path
            .entry(doc.rel_path.clone())
            .or_default()
            .insert(doc.uri.clone());
        self.by_rel_stem
            .entry(doc.rel_stem.clone())
            .or_default()
            .insert(doc.uri.clone());
        self.by_rel_stem_lower
            .entry(doc.rel_stem.to_lowercase())
            .or_default()
            .insert(doc.uri.clone());
        let leaf = doc
            .rel_stem
            .rsplit('/')
            .next()
            .unwrap_or(&doc.rel_stem)
            .to_owned();
        self.by_leaf_lower
            .entry(leaf.to_lowercase())
            .or_default()
            .insert(doc.uri.clone());
        self.by_leaf
            .entry(leaf)
            .or_default()
            .insert(doc.uri.clone());
        for (idx, (item, _)) in doc.policies.iter().enumerate() {
            self.by_policy_id
                .entry(item.id.clone())
                .or_default()
                .insert((doc.uri.clone(), idx));
        }
    }

    fn unindex_doc_entries(&mut self, doc: &WorkspaceDoc) {
        if let Some(ref p) = doc.path
            && self.by_path.get(p).is_some_and(|u| u == &doc.uri)
        {
            self.by_path.remove(p);
        }
        remove_uri_from_map(&mut self.by_rel_path, &doc.rel_path, &doc.uri);
        remove_uri_from_map(&mut self.by_rel_stem, &doc.rel_stem, &doc.uri);
        remove_uri_from_map(
            &mut self.by_rel_stem_lower,
            &doc.rel_stem.to_lowercase(),
            &doc.uri,
        );
        let leaf = doc.rel_stem.rsplit('/').next().unwrap_or(&doc.rel_stem);
        remove_uri_from_map(&mut self.by_leaf, leaf, &doc.uri);
        remove_uri_from_map(&mut self.by_leaf_lower, &leaf.to_lowercase(), &doc.uri);
        for (idx, (item, _)) in doc.policies.iter().enumerate() {
            if let Some(set) = self.by_policy_id.get_mut(&item.id) {
                set.remove(&(doc.uri.clone(), idx));
                if set.is_empty() {
                    self.by_policy_id.remove(&item.id);
                }
            }
        }
    }

    fn clear_all(&mut self) {
        self.docs.clear();
        self.by_path.clear();
        self.by_rel_path.clear();
        self.by_rel_stem.clear();
        self.by_rel_stem_lower.clear();
        self.by_leaf.clear();
        self.by_leaf_lower.clear();
        self.by_policy_id.clear();
    }

    fn insert_doc(&mut self, doc: WorkspaceDoc) {
        if let Some(old) = self.docs.remove(&doc.uri) {
            self.unindex_doc_entries(&old);
        }
        self.index_doc_entries(&doc);
        self.docs.insert(doc.uri.clone(), doc);
    }

    fn remove_by_uri(&mut self, uri: &str) {
        if let Some(old) = self.docs.remove(uri) {
            self.unindex_doc_entries(&old);
        }
    }

    fn remove_by_path_except(&mut self, norm_path: &Path, keep_uri: Option<&str>) {
        if let Some(existing_uri) = self.by_path.get(norm_path).cloned()
            && keep_uri.is_none_or(|k| existing_uri != k)
        {
            self.remove_by_uri(&existing_uri);
        }
    }

    pub(crate) fn set_roots(&mut self, roots: Vec<PathBuf>, render_options: &RenderOptions) {
        self.roots = dedup_roots(roots);
        self.clear_all();
        self.scan_roots(render_options);
    }

    pub(crate) fn apply_folder_changes(
        &mut self,
        added: Vec<PathBuf>,
        removed: Vec<PathBuf>,
        open_docs: &HashMap<String, String>,
        render_options: &RenderOptions,
    ) {
        let removed_norm: Vec<PathBuf> =
            removed.into_iter().map(|p| normalize_lexical(&p)).collect();
        self.roots.retain(|root| !removed_norm.contains(root));
        self.roots.extend(added);
        self.roots = dedup_roots(std::mem::take(&mut self.roots));
        self.clear_all();
        self.scan_roots(render_options);
        for (uri, text) in open_docs {
            self.upsert_open(uri, text, render_options);
        }
    }

    pub(crate) fn scan_roots(&mut self, render_options: &RenderOptions) {
        for root in self.roots.clone() {
            if self.docs.len() >= MAX_WORKSPACE_FILES {
                break;
            }
            self.walk_dir(&root, render_options);
        }
    }

    fn walk_dir(&mut self, dir: &Path, render_options: &RenderOptions) {
        if self.docs.len() >= MAX_WORKSPACE_FILES {
            return;
        }
        let Ok(read_dir) = fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<_> = read_dir.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            if self.docs.len() >= MAX_WORKSPACE_FILES {
                break;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if file_type.is_dir() {
                if !is_skipped_dir(&entry.file_name()) {
                    self.walk_dir(&path, render_options);
                }
            } else if file_type.is_file() && is_markdown_file(&path) {
                self.load_disk_file(&path, render_options);
            }
        }
    }

    fn load_disk_file(&mut self, path: &Path, render_options: &RenderOptions) {
        let Ok(meta) = fs::metadata(path) else {
            return;
        };
        if !meta.is_file() || meta.len() as usize > MAX_FILE_BYTES {
            return;
        }
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        let norm = normalize_lexical(path);
        let uri = path_to_uri(&norm);
        self.remove_by_path_except(&norm, Some(&uri));
        let (rel_path, rel_stem) = compute_rel_parts(&self.roots, Some(&norm), &uri);
        let doc = build_workspace_doc(uri, Some(norm), rel_path, rel_stem, text, render_options);
        self.insert_doc(doc);
    }

    pub(crate) fn upsert_open(&mut self, uri: &str, text: &str, render_options: &RenderOptions) {
        let path = uri_to_path(uri).map(|p| normalize_lexical(&p));
        if let Some(ref norm_path) = path {
            self.remove_by_path_except(norm_path, Some(uri));
        }
        let (rel_path, rel_stem) = compute_rel_parts(&self.roots, path.as_deref(), uri);
        let doc = build_workspace_doc(
            uri.to_owned(),
            path,
            rel_path,
            rel_stem,
            text.to_owned(),
            render_options,
        );
        self.insert_doc(doc);
    }

    pub(crate) fn on_close(&mut self, uri: &str, render_options: &RenderOptions) {
        if let Some(path) = uri_to_path(uri).map(|p| normalize_lexical(&p))
            && is_markdown_file(&path)
            && let Ok(canon) = fs::canonicalize(&path)
            && self
                .roots
                .iter()
                .any(|root| fs::canonicalize(root).is_ok_and(|cr| canon.starts_with(cr)))
            && let Ok(meta) = fs::symlink_metadata(&path)
            && !meta.file_type().is_symlink()
            && meta.is_file()
            && meta.len() as usize <= MAX_FILE_BYTES
            && let Ok(text) = fs::read_to_string(&canon)
        {
            self.remove_by_path_except(&path, Some(uri));
            let (rel_path, rel_stem) = compute_rel_parts(&self.roots, Some(&path), uri);
            let doc = build_workspace_doc(
                uri.to_owned(),
                Some(path),
                rel_path,
                rel_stem,
                text,
                render_options,
            );
            self.insert_doc(doc);
            return;
        }
        self.remove_by_uri(uri);
        if let Some(norm_path) = uri_to_path(uri).map(|p| normalize_lexical(&p)) {
            self.remove_by_path_except(&norm_path, None);
        }
    }

    pub(crate) fn reanalyze_all(&mut self, render_options: &RenderOptions) {
        self.by_policy_id.clear();
        for doc in self.docs.values_mut() {
            let (analysis, policies) = analyze_doc_parts(&doc.text, render_options);
            let derived = compute_doc_derived(&doc.text, analysis.as_ref(), &policies);
            doc.analysis = analysis;
            doc.policies = policies;
            doc.policy_ids = derived.policy_ids;
            doc.targets = derived.targets;
            doc.include_refs = derived.include_refs;
            doc.extra_anchors = derived.extra_anchors;
            for (idx, (item, _)) in doc.policies.iter().enumerate() {
                self.by_policy_id
                    .entry(item.id.clone())
                    .or_default()
                    .insert((doc.uri.clone(), idx));
            }
        }
    }

    pub(crate) fn docs(&self) -> impl Iterator<Item = &WorkspaceDoc> {
        self.docs.values()
    }

    pub(crate) fn get(&self, uri: &str) -> Option<&WorkspaceDoc> {
        if let Some(doc) = self.docs.get(uri) {
            return Some(doc);
        }
        let norm_path = uri_to_path(uri).map(|p| normalize_lexical(&p))?;
        let canon_uri = self.by_path.get(&norm_path)?;
        self.docs.get(canon_uri)
    }

    pub(crate) fn all_policies(&self) -> Vec<(&WorkspaceDoc, &PolicyItem, &TextSpan)> {
        let mut out = Vec::new();
        for doc in self.docs.values() {
            for (item, span) in &doc.policies {
                out.push((doc, item, span));
            }
        }
        out
    }

    pub(crate) fn find_policy(&self, id: &str) -> Option<(&WorkspaceDoc, &PolicyItem, &TextSpan)> {
        let (uri, idx) = self.by_policy_id.get(id)?.iter().next()?;
        let doc = self.docs.get(uri)?;
        let (item, span) = doc.policies.get(*idx)?;
        Some((doc, item, span))
    }

    pub(crate) fn has_policy(&self, id: &str) -> bool {
        self.by_policy_id.get(id).is_some_and(|s| !s.is_empty())
    }

    pub(crate) fn first_policy_def(
        &self,
        id: &str,
    ) -> Option<(&WorkspaceDoc, &PolicyItem, &TextSpan)> {
        self.find_policy(id)
    }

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
}

fn remove_uri_from_map(map: &mut HashMap<String, BTreeSet<String>>, key: &str, uri: &str) {
    if let Some(set) = map.get_mut(key) {
        set.remove(uri);
        if set.is_empty() {
            map.remove(key);
        }
    }
}

fn normalize_workspace_path_str(raw: &str) -> String {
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

fn resolve_relative_rel_path(from_norm_file: &str, rel_target: &str) -> String {
    let replaced = rel_target.trim().replace('\\', "/");
    if replaced.starts_with('/') {
        return normalize_workspace_path_str(&replaced);
    }
    let base_dir = match from_norm_file.rfind('/') {
        Some(pos) => &from_norm_file[..pos],
        None => "",
    };
    if base_dir.is_empty() {
        normalize_workspace_path_str(&replaced)
    } else {
        normalize_workspace_path_str(&format!("{base_dir}/{replaced}"))
    }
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

fn dedup_roots(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in roots {
        let norm = normalize_lexical(&root);
        if !out.contains(&norm) {
            out.push(norm);
        }
    }
    out
}

fn compute_rel_parts(roots: &[PathBuf], path: Option<&Path>, uri: &str) -> (String, String) {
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

fn strip_md_extension(path: &str) -> &str {
    let bytes = path.as_bytes();
    if bytes.len() >= 9 && bytes[bytes.len() - 9..].eq_ignore_ascii_case(b".markdown") {
        &path[..path.len() - 9]
    } else if bytes.len() >= 3 && bytes[bytes.len() - 3..].eq_ignore_ascii_case(b".md") {
        &path[..path.len() - 3]
    } else {
        path
    }
}

fn normalize_rel_str(raw: &str) -> String {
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

fn is_markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

fn is_skipped_dir(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .is_some_and(|s| s.starts_with('.') || matches!(s, "target" | "node_modules"))
}

fn is_external_target(target: &str) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_windows_and_localhost_file_uris() {
        assert_eq!(
            uri_to_path("file:///c%3A/Users/a%20b.md"),
            Some(PathBuf::from("C:/Users/a b.md"))
        );
        assert_eq!(
            uri_to_path("FILE://LOCALHOST/tmp/doc.md"),
            Some(PathBuf::from("/tmp/doc.md"))
        );
        assert_eq!(
            path_to_uri(Path::new("c:/Users/a b.md")),
            "file:///C:/Users/a%20b.md"
        );
    }

    #[test]
    fn deduplicates_open_documents_against_disk_indexed_uris() {
        let mut index = WorkspaceIndex::new();
        let dir = std::env::temp_dir().join(format!(
            "sorane-ws-dedup-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let doc_path = dir.join("guide.md");
        std::fs::write(&doc_path, "# Disk Guide\n").unwrap();

        let opts = RenderOptions::default();
        index.set_roots(vec![dir.clone()], &opts);
        let disk_uri = path_to_uri(&doc_path);
        assert_eq!(index.docs().count(), 1);
        assert!(index.get(&disk_uri).is_some());

        let encoded = disk_uri.replacen("file://", "file://localhost", 1);
        index.upsert_open(&encoded, "# Unsaved Guide\n", &opts);
        assert_eq!(index.docs().count(), 1);
        assert_eq!(index.get(&disk_uri).unwrap().text, "# Unsaved Guide\n");
        assert_eq!(index.get(&encoded).unwrap().text, "# Unsaved Guide\n");

        index.on_close(&encoded, &opts);
        assert_eq!(index.docs().count(), 1);
        assert_eq!(index.get(&disk_uri).unwrap().text, "# Disk Guide\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reverse_indices_and_cached_doc_metadata_stay_consistent() {
        let mut index = WorkspaceIndex::new();
        let opts = RenderOptions::default();

        index.upsert_open(
            "file:///ws/a.md",
            "---\ntargets: [doc, slides]\n---\n# Alpha {#alpha}\n\n```policy\nid: POL-1\ntitle: Policy One\n```\n\n{{include:b.md}}\n",
            &opts,
        );
        index.upsert_open(
            "file:///ws/b.md",
            "# Beta\n\n:::only internal\nhidden\n:::\n",
            &opts,
        );

        let doc_a = index.get("file:///ws/a.md").unwrap();
        assert!(doc_a.policy_ids.contains("POL-1"));
        assert!(doc_a.targets.contains("doc"));
        assert!(doc_a.targets.contains("slides"));
        assert_eq!(doc_a.include_refs.len(), 1);
        assert!(doc_a.extra_anchors.contains("policy-POL-1"));
        assert!(index.has_policy("POL-1"));
        assert_eq!(
            index.first_policy_def("POL-1").unwrap().0.uri,
            "file:///ws/a.md"
        );
        assert_eq!(
            index.resolve_wikilink("file:///ws/a.md", "b").unwrap().uri,
            "file:///ws/b.md"
        );
        assert_eq!(
            index
                .resolve_include_rel(&doc_a.rel_path, "b.md")
                .unwrap()
                .uri,
            "file:///ws/b.md"
        );
        assert!(target_has_fragment(doc_a, "alpha", false));

        // Update doc A removing POL-1 and confirm index cleanup.
        index.upsert_open("file:///ws/a.md", "# Alpha Updated\n", &opts);
        assert!(!index.has_policy("POL-1"));
        assert_eq!(index.len(), 2);
    }
}
