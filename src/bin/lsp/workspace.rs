// SPDX-License-Identifier: MIT OR Apache-2.0

mod paths;
mod resolve;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use sorane_mark::{
    DocumentAnalysis, ExtractedEntity, PolicyItem, RenderOptions, TextSpan, analyze,
    extract_policies_from_fences, lsp_entity_prefix, lsp_scan_source_entities,
};

use super::{
    helpers::{collect_include_spans, extract_target_tokens_from_source},
    utf16::{Utf16Index, compute_line_starts},
};

use self::paths::{compute_rel_parts, dedup_roots, is_markdown_file, is_skipped_dir};
pub(crate) use paths::{
    doc_title, normalize_lexical, path_to_uri, percent_decode, relative_path_between,
    target_has_fragment, uri_to_path,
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
    pub(crate) entities: Vec<(ExtractedEntity, TextSpan)>,
    pub(crate) targets: BTreeSet<String>,
    pub(crate) include_refs: Vec<(String, usize, usize)>,
    pub(crate) extra_anchors: HashSet<String>,
}

impl WorkspaceDoc {
    pub(crate) fn utf16_index(&self) -> Utf16Index<'_> {
        Utf16Index::with_starts(&self.text, &self.line_starts)
    }
}

type AnalyzedDocParts = (
    Option<DocumentAnalysis>,
    Vec<(PolicyItem, TextSpan)>,
    Vec<(ExtractedEntity, TextSpan)>,
);

fn analyze_doc_parts(text: &str, render_options: &RenderOptions) -> AnalyzedDocParts {
    let analysis = analyze(text, render_options).ok();
    let policies = analysis
        .as_ref()
        .map(|a| extract_policies_from_fences(&a.fences))
        .unwrap_or_default();
    let entities = analysis
        .as_ref()
        .map(|a| lsp_scan_source_entities(text, &a.fences))
        .unwrap_or_default();
    (analysis, policies, entities)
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
    entities: &[(ExtractedEntity, TextSpan)],
) -> DocDerived {
    let mut policy_ids = HashSet::with_capacity(policies.len());
    let mut extra_anchors = HashSet::with_capacity(policies.len() + entities.len());
    for (item, _) in policies {
        policy_ids.insert(item.id.clone());
        extra_anchors.insert(format!("policy-{}", item.id.trim()));
    }
    for (entity, _) in entities {
        if let Some(ref anchor) = entity.anchor {
            extra_anchors.insert(anchor.clone());
        }
    }
    let mut targets = BTreeSet::new();
    extract_target_tokens_from_source(text, &mut targets);
    if let Some(a) = analysis {
        if let Some(meta) = a.metadata.as_ref() {
            crate::cli_support::paths::extract_metadata_targets(meta, &mut targets);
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
    let (analysis, policies, entities) = analyze_doc_parts(&text, render_options);
    let derived = compute_doc_derived(&text, analysis.as_ref(), &policies, &entities);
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
        entities,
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
    by_entity: HashMap<(String, String), BTreeSet<(String, usize)>>,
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
        for (idx, (entity, _)) in doc.entities.iter().enumerate() {
            let prefix = lsp_entity_prefix(&entity.kind).to_owned();
            self.by_entity
                .entry((prefix, entity.id.clone()))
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
        for (idx, (entity, _)) in doc.entities.iter().enumerate() {
            let prefix = lsp_entity_prefix(&entity.kind).to_owned();
            let key = (prefix, entity.id.clone());
            if let Some(set) = self.by_entity.get_mut(&key) {
                set.remove(&(doc.uri.clone(), idx));
                if set.is_empty() {
                    self.by_entity.remove(&key);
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
        self.by_entity.clear();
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
            self.walk_dir(&root, render_options, 0);
        }
    }

    fn walk_dir(&mut self, dir: &Path, render_options: &RenderOptions, depth: usize) {
        const MAX_WALK_DEPTH: usize = 32;
        if depth >= MAX_WALK_DEPTH || self.docs.len() >= MAX_WORKSPACE_FILES {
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
                    self.walk_dir(&path, render_options, depth + 1);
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
        self.by_entity.clear();
        for doc in self.docs.values_mut() {
            let (analysis, policies, entities) = analyze_doc_parts(&doc.text, render_options);
            let derived = compute_doc_derived(&doc.text, analysis.as_ref(), &policies, &entities);
            doc.analysis = analysis;
            doc.policies = policies;
            doc.policy_ids = derived.policy_ids;
            doc.entities = entities;
            doc.targets = derived.targets;
            doc.include_refs = derived.include_refs;
            doc.extra_anchors = derived.extra_anchors;
            for (idx, (item, _)) in doc.policies.iter().enumerate() {
                self.by_policy_id
                    .entry(item.id.clone())
                    .or_default()
                    .insert((doc.uri.clone(), idx));
            }
            for (idx, (entity, _)) in doc.entities.iter().enumerate() {
                let prefix = lsp_entity_prefix(&entity.kind).to_owned();
                self.by_entity
                    .entry((prefix, entity.id.clone()))
                    .or_default()
                    .insert((doc.uri.clone(), idx));
            }
        }
    }

    pub(crate) fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub(crate) fn handle_watched_file_change(
        &mut self,
        uri: &str,
        change_type: u64,
        open_docs: &HashMap<String, String>,
        render_options: &RenderOptions,
    ) -> bool {
        if open_docs.contains_key(uri) {
            return false;
        }
        if change_type == 3 {
            let had = self.docs.contains_key(uri);
            self.remove_by_uri(uri);
            if let Some(norm_path) = uri_to_path(uri).map(|p| normalize_lexical(&p)) {
                let had_path = self.by_path.contains_key(&norm_path);
                self.remove_by_path_except(&norm_path, None);
                return had || had_path;
            }
            return had;
        }
        if matches!(change_type, 1 | 2)
            && let Some(path) = uri_to_path(uri).map(|p| normalize_lexical(&p))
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
            return true;
        }
        false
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

    pub(crate) fn find_entity(
        &self,
        prefix: &str,
        id: &str,
    ) -> Option<(&WorkspaceDoc, &ExtractedEntity, &TextSpan)> {
        let key = (prefix.to_owned(), id.to_owned());
        let (uri, idx) = self.by_entity.get(&key)?.iter().next()?;
        let doc = self.docs.get(uri)?;
        let (entity, span) = doc.entities.get(*idx)?;
        Some((doc, entity, span))
    }

    pub(crate) fn has_entity(&self, prefix: &str, id: &str) -> bool {
        self.find_entity(prefix, id).is_some()
    }

    pub(crate) fn entities_for_prefix(
        &self,
        prefix: &str,
    ) -> Vec<(&WorkspaceDoc, &ExtractedEntity, &TextSpan)> {
        let mut out = Vec::new();
        for doc in self.docs.values() {
            for (entity, span) in &doc.entities {
                if lsp_entity_prefix(&entity.kind) == prefix {
                    out.push((doc, entity, span));
                }
            }
        }
        out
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
