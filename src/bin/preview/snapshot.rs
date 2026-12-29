// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    fs,
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

use sorane_mark::{
    AiMarkdownOptions, Audience, DiskFenceCache, FenceCache, MemoryFenceCache, Metadata,
    PreviewFormat, RenderExtensions, RenderOptions, Theme, preview,
};

use crate::cli_support::{CliResult, paths, theme::LoadedTheme};

pub(super) struct LayeredCache {
    mem: MemoryFenceCache,
    disk: Option<DiskFenceCache>,
}

impl LayeredCache {
    pub(super) fn new(disk: Option<DiskFenceCache>) -> Self {
        Self {
            mem: MemoryFenceCache::with_max_entries(256),
            disk,
        }
    }

    #[cfg(test)]
    pub(super) fn hits(&self) -> usize {
        self.mem.hits()
    }

    #[cfg(test)]
    pub(super) fn misses(&self) -> usize {
        self.mem.misses()
    }
}

impl FenceCache for LayeredCache {
    fn get(&mut self, key: &str) -> Option<String> {
        if let Some(html) = self.mem.get(key) {
            return Some(html);
        }
        if let Some(ref mut disk) = self.disk
            && let Some(html) = disk.get(key)
        {
            self.mem.insert(key.to_owned(), html.clone());
            return Some(html);
        }
        None
    }

    fn insert(&mut self, key: String, html: String) {
        self.mem.insert(key.clone(), html.clone());
        if let Some(ref mut disk) = self.disk {
            disk.insert(key, html);
        }
    }
}

pub(super) fn is_markdown_preview_path(path: &Path) -> bool {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    PreviewFormat::from_name(&ext).is_none()
}

pub(super) fn render_source(
    source: &str,
    path: &Path,
    options: &RenderOptions,
    theme: &LoadedTheme,
    cache: &mut LayeredCache,
) -> CliResult<(String, String, Option<Metadata>)> {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if let Some(format) = PreviewFormat::from_name(&ext) {
        let html = preview(source, format)?.html;
        let html = match theme {
            LoadedTheme::Single(theme) => format!(
                "<div class=\"{}\">\n{html}</div>\n",
                theme.stylesheet().class_name
            ),
            LoadedTheme::Dual { light, dark } => format!(
                "<div class=\"{}\">\n{html}</div>\n",
                Theme::dual_stylesheet(light, dark).class_name
            ),
            LoadedTheme::None => html,
        };
        return Ok((html, String::new(), None));
    }
    let mut eff_options = options.clone();
    eff_options.emit_source_lines = true;
    let mut extensions = RenderExtensions::new().with_cache(cache);
    let doc = theme
        .configure_renderer(&eff_options)
        .render_with_extensions(source, &mut extensions)?
        .document;
    let warnings = doc
        .diagnostics
        .iter()
        .map(|d| match d.message.as_deref() {
            Some(msg) if !msg.is_empty() => format!("{:?} (byte {}): {msg}", d.kind, d.offset),
            _ => format!("{:?} (byte {})", d.kind, d.offset),
        })
        .collect::<Vec<_>>()
        .join(", ");
    Ok((doc.html, warnings, doc.metadata))
}

pub(super) fn collect_available_targets(
    source: &str,
    options: &RenderOptions,
    metadata: Option<&Metadata>,
) -> Vec<String> {
    let mut found = BTreeSet::new();
    for t in &options.targets {
        let norm = t.trim().to_ascii_lowercase();
        if !norm.is_empty() {
            found.insert(norm);
        }
    }
    if let Some(meta) = metadata {
        paths::extract_metadata_targets(meta, &mut found);
    }
    paths::extract_target_tokens_from_source(source, &mut found);
    found.into_iter().collect()
}

fn percent_decode_query(raw: &str) -> String {
    let mut bytes = Vec::with_capacity(raw.len());
    let src = raw.as_bytes();
    let mut i = 0;
    while i < src.len() {
        if src[i] == b'+' {
            bytes.push(b' ');
            i += 1;
        } else if src[i] == b'%'
            && i + 2 < src.len()
            && let (Some(h), Some(l)) = (
                (src[i + 1] as char).to_digit(16),
                (src[i + 2] as char).to_digit(16),
            )
        {
            bytes.push(((h << 4) | l) as u8);
            i += 3;
        } else {
            bytes.push(src[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct DocumentViewOverride {
    pub(super) audience: Option<Audience>,
    pub(super) target: Option<String>,
}

impl DocumentViewOverride {
    fn cache_key(&self) -> (Option<u8>, Option<String>) {
        let aud = self.audience.map(|a| match a {
            Audience::External => 0,
            Audience::Internal => 1,
            _ => 255,
        });
        (aud, self.target.clone())
    }
}

pub(super) fn parse_document_query(query: &str) -> DocumentViewOverride {
    let mut view = DocumentViewOverride::default();
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let val = percent_decode_query(v);
        let trimmed = val.trim();
        if trimmed.is_empty() {
            continue;
        }
        match k {
            "audience" => match trimmed.to_ascii_lowercase().as_str() {
                "external" => view.audience = Some(Audience::External),
                "internal" => view.audience = Some(Audience::Internal),
                _ => {}
            },
            "target" => view.target = Some(trimmed.to_ascii_lowercase()),
            _ => {}
        }
    }
    view
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct WatchStamp {
    input: Option<(SystemTime, u64)>,
    includes: Vec<(PathBuf, Option<(SystemTime, u64)>)>,
}

fn resolve_confined_include_path(
    base_canon: &Path,
    include_dir: &Path,
    raw_ref: &str,
) -> Option<(String, PathBuf)> {
    let trimmed = raw_ref.trim();
    if trimmed.is_empty() || trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return None;
    }
    let normalized_raw = trimmed.replace('\\', "/");
    let mut parts: Vec<String> = Vec::new();
    for comp in Path::new(&normalized_raw).components() {
        match comp {
            Component::Normal(seg) => parts.push(seg.to_string_lossy().into_owned()),
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.is_empty() {
        return None;
    }
    let mut fs_path = include_dir.to_path_buf();
    for part in &parts {
        fs_path.push(part);
    }
    for anc in fs_path.ancestors() {
        if fs::symlink_metadata(anc).is_ok() {
            let canon = fs::canonicalize(anc).ok()?;
            if !canon.starts_with(base_canon) {
                return None;
            }
            break;
        }
    }
    Some((parts.join("/"), fs_path))
}

fn resolve_referenced_includes(
    source: &str,
    include_dir: &Path,
    explicit: bool,
    base_includes: &BTreeMap<String, String>,
) -> (BTreeMap<String, String>, Vec<PathBuf>) {
    const MAX_WATCHED_INCLUDES: usize = 128;

    let Ok(base_canon) = fs::canonicalize(include_dir) else {
        return (BTreeMap::new(), Vec::new());
    };
    let mut resolved = BTreeMap::new();
    let mut watched = Vec::new();
    let mut visited = HashSet::new();
    let mut queue: VecDeque<String> = paths::extract_include_paths(source).into();

    while let Some(raw_ref) = queue.pop_front() {
        let Some((norm_key, fs_path)) =
            resolve_confined_include_path(&base_canon, include_dir, &raw_ref)
        else {
            continue;
        };
        if !visited.insert(norm_key.clone()) {
            continue;
        }
        if watched.len() >= MAX_WATCHED_INCLUDES {
            break;
        }
        if !explicit
            && (base_includes.contains_key(&norm_key)
                || base_includes.contains_key(&format!("./{norm_key}")))
        {
            continue;
        }
        watched.push(fs_path.clone());
        const MAX_PREVIEW_INCLUDE_BYTES: u64 = 4 * 1024 * 1024;
        if fs_path.is_file()
            && fs::metadata(&fs_path).is_ok_and(|m| m.len() <= MAX_PREVIEW_INCLUDE_BYTES)
            && let Ok(content) = fs::read_to_string(&fs_path)
        {
            for nested in paths::extract_include_paths(&content) {
                queue.push_back(nested);
            }
            resolved.insert(norm_key, content);
        }
    }

    watched.sort();
    watched.dedup();
    (resolved, watched)
}

fn collect_watch_stamp(path: &Path, watched_includes: &[PathBuf]) -> WatchStamp {
    let input = fs::metadata(path)
        .and_then(|m| Ok((m.modified()?, m.len())))
        .ok();
    let includes = watched_includes
        .iter()
        .map(|inc_path| {
            let stamp = fs::metadata(inc_path)
                .and_then(|m| Ok((m.modified()?, m.len())))
                .ok();
            (inc_path.clone(), stamp)
        })
        .collect();
    WatchStamp { input, includes }
}

pub(super) struct Snapshot {
    stamp: Option<WatchStamp>,
    watched_include_paths: Vec<PathBuf>,
    pub(super) revision: u64,
    pub(super) json: String,
    pub(super) cache: LayeredCache,
    pub(super) cached_source: Option<String>,
    cached_includes: BTreeMap<String, String>,
    pub(super) available_targets: Vec<String>,
    pub(super) is_markdown: bool,
    pub(super) view_cache: HashMap<(Option<u8>, Option<String>), String>,
}

impl Snapshot {
    #[cfg(test)]
    pub(super) fn new() -> Self {
        Self::with_cache(None)
    }

    pub(super) fn with_cache(disk: Option<DiskFenceCache>) -> Self {
        Self {
            stamp: None,
            watched_include_paths: Vec::new(),
            revision: 0,
            json: String::new(),
            cache: LayeredCache::new(disk),
            cached_source: None,
            cached_includes: BTreeMap::new(),
            available_targets: Vec::new(),
            is_markdown: true,
            view_cache: HashMap::new(),
        }
    }

    #[cfg(test)]
    pub(super) fn update(&mut self, path: &Path, options: &RenderOptions, theme: &LoadedTheme) {
        self.update_with_includes(path, None, options, theme);
    }

    pub(super) fn update_with_includes(
        &mut self,
        path: &Path,
        include_watch: Option<(&Path, bool)>,
        options: &RenderOptions,
        theme: &LoadedTheme,
    ) {
        let prev_stamp = collect_watch_stamp(path, &self.watched_include_paths);
        if prev_stamp.input.is_some() && self.stamp.as_ref() == Some(&prev_stamp) {
            return;
        }
        let is_markdown = is_markdown_preview_path(path);
        let mut eff_options = options.clone();
        const MAX_PREVIEW_DOC_BYTES: u64 = 16 * 1024 * 1024;
        let read_result = match fs::metadata(path) {
            Ok(meta) if meta.len() > MAX_PREVIEW_DOC_BYTES => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("preview input exceeds {MAX_PREVIEW_DOC_BYTES} byte limit"),
            )),
            _ => fs::read_to_string(path),
        };
        let (html, message, available_targets, new_source) = match read_result {
            Ok(source) => {
                let mut watched = Vec::new();
                if is_markdown
                    && let Some((dir, explicit)) = include_watch
                    && dir.is_dir()
                {
                    let (dir_includes, inc_watched) =
                        resolve_referenced_includes(&source, dir, explicit, &options.includes);
                    if explicit {
                        for (k, v) in dir_includes {
                            eff_options.includes.insert(k, v);
                        }
                    } else {
                        for (k, v) in dir_includes {
                            eff_options.includes.entry(k).or_insert(v);
                        }
                    }
                    watched.extend(inc_watched);
                }
                let asset_err = if is_markdown {
                    let asset_dir = paths::parent_dir_or_dot(path);
                    match crate::cli_support::assets::resolve_fence_src_assets(
                        &source,
                        asset_dir,
                        &mut eff_options.includes,
                    ) {
                        Ok(asset_watched) => {
                            watched.extend(asset_watched);
                            None
                        }
                        Err(err) => Some(err.to_string()),
                    }
                } else {
                    None
                };
                watched.sort();
                watched.dedup();
                self.watched_include_paths = watched;
                self.stamp = Some(collect_watch_stamp(path, &self.watched_include_paths));
                if let Some(err_msg) = asset_err {
                    let targets = collect_available_targets(&source, &eff_options, None);
                    (None, err_msg, targets, Some(source))
                } else {
                    match render_source(&source, path, &eff_options, theme, &mut self.cache) {
                        Ok((html, message, metadata)) => {
                            let targets = if is_markdown {
                                collect_available_targets(&source, &eff_options, metadata.as_ref())
                            } else {
                                Vec::new()
                            };
                            (Some(html), message, targets, Some(source))
                        }
                        Err(e) => {
                            let targets = if is_markdown {
                                collect_available_targets(&source, &eff_options, None)
                            } else {
                                Vec::new()
                            };
                            (None, e.to_string(), targets, Some(source))
                        }
                    }
                }
            }
            Err(e) => {
                self.stamp = None;
                self.watched_include_paths.clear();
                (None, e.to_string(), Vec::new(), None)
            }
        };
        let inputs_changed =
            self.cached_source != new_source || self.cached_includes != eff_options.includes;
        self.cached_source = new_source;
        self.cached_includes = eff_options.includes;
        self.is_markdown = is_markdown;
        self.available_targets = available_targets;
        let json = serde_json::json!({
            "name": path.file_name().unwrap_or_default().to_string_lossy(),
            "html": html,
            "message": message,
            "meta": {
                "markdown": self.is_markdown,
                "available_targets": &self.available_targets,
            }
        })
        .to_string();
        if json != self.json || inputs_changed {
            self.revision += 1;
            self.json = json;
            self.view_cache.clear();
        }
    }

    pub(super) fn update_from_overlay(
        &mut self,
        path: &Path,
        source: &str,
        include_watch: Option<(&Path, bool)>,
        options: &RenderOptions,
        theme: &LoadedTheme,
    ) {
        let is_markdown = is_markdown_preview_path(path);
        let mut eff_options = options.clone();
        let mut watched = Vec::new();
        if is_markdown
            && let Some((dir, explicit)) = include_watch
            && dir.is_dir()
        {
            let (dir_includes, inc_watched) =
                resolve_referenced_includes(source, dir, explicit, &options.includes);
            if explicit {
                for (k, v) in dir_includes {
                    eff_options.includes.insert(k, v);
                }
            } else {
                for (k, v) in dir_includes {
                    eff_options.includes.entry(k).or_insert(v);
                }
            }
            watched.extend(inc_watched);
        }
        let asset_err = if is_markdown {
            let asset_dir = paths::parent_dir_or_dot(path);
            match crate::cli_support::assets::resolve_fence_src_assets(
                source,
                asset_dir,
                &mut eff_options.includes,
            ) {
                Ok(asset_watched) => {
                    watched.extend(asset_watched);
                    None
                }
                Err(err) => Some(err.to_string()),
            }
        } else {
            None
        };
        watched.sort();
        watched.dedup();
        self.watched_include_paths = watched;
        self.stamp = None;
        let (html, message, available_targets) = if let Some(err_msg) = asset_err {
            let targets = collect_available_targets(source, &eff_options, None);
            (None, err_msg, targets)
        } else {
            match render_source(source, path, &eff_options, theme, &mut self.cache) {
                Ok((html, message, metadata)) => {
                    let targets = if is_markdown {
                        collect_available_targets(source, &eff_options, metadata.as_ref())
                    } else {
                        Vec::new()
                    };
                    (Some(html), message, targets)
                }
                Err(e) => {
                    let targets = if is_markdown {
                        collect_available_targets(source, &eff_options, None)
                    } else {
                        Vec::new()
                    };
                    (None, e.to_string(), targets)
                }
            }
        };
        let new_source = Some(source.to_owned());
        let inputs_changed =
            self.cached_source != new_source || self.cached_includes != eff_options.includes;
        self.cached_source = new_source;
        self.cached_includes = eff_options.includes;
        self.is_markdown = is_markdown;
        self.available_targets = available_targets;
        let json = serde_json::json!({
            "name": path.file_name().unwrap_or_default().to_string_lossy(),
            "html": html,
            "message": message,
            "meta": {
                "markdown": self.is_markdown,
                "available_targets": &self.available_targets,
            }
        })
        .to_string();
        if json != self.json || inputs_changed {
            self.revision += 1;
            self.json = json;
            self.view_cache.clear();
        }
    }

    pub(super) fn etag_for_view(&self, view: &DocumentViewOverride) -> String {
        if *view == DocumentViewOverride::default() {
            return format!("\"{}\"", self.revision);
        }
        let aud_str = match view.audience {
            Some(Audience::External) => "external",
            Some(Audience::Internal) => "internal",
            Some(_) => "other",
            None => "",
        };
        let tgt_str = view.target.as_deref().unwrap_or("");
        if tgt_str
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            format!("\"{}:{aud_str}:{tgt_str}\"", self.revision)
        } else {
            let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
            for &b in tgt_str.as_bytes() {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(0x100_0000_01b3);
            }
            format!("\"{}:{aud_str}:h-{hash:016x}\"", self.revision)
        }
    }

    pub(super) fn render_for_view(
        &mut self,
        path: &Path,
        base_options: &RenderOptions,
        theme: &LoadedTheme,
        view: &DocumentViewOverride,
    ) -> (String, String) {
        let tag = self.etag_for_view(view);
        if *view == DocumentViewOverride::default() {
            return (self.json.clone(), tag);
        }
        if let Some(cached) = self.view_cache.get(&view.cache_key()) {
            return (cached.clone(), tag);
        }
        let Some(ref source) = self.cached_source else {
            return (self.json.clone(), tag);
        };
        let mut eff_options = base_options.clone();
        eff_options.includes = self.cached_includes.clone();
        if let Some(aud) = view.audience {
            eff_options.audience = Some(aud);
        }
        if let Some(ref target) = view.target {
            eff_options.targets = vec![target.clone()];
        }
        let (html, message) =
            match render_source(source, path, &eff_options, theme, &mut self.cache) {
                Ok((html, message, _)) => (Some(html), message),
                Err(e) => (None, e.to_string()),
            };
        let json = serde_json::json!({
            "name": path.file_name().unwrap_or_default().to_string_lossy(),
            "html": html,
            "message": message,
            "meta": {
                "markdown": self.is_markdown,
                "available_targets": &self.available_targets,
            }
        })
        .to_string();
        if self.view_cache.len() >= 32 {
            self.view_cache.clear();
        }
        self.view_cache.insert(view.cache_key(), json.clone());
        (json, tag)
    }

    pub(super) fn render_markdown_for_view(
        &self,
        path: &Path,
        base_options: &RenderOptions,
        view: &DocumentViewOverride,
    ) -> Result<(String, usize, String), String> {
        let raw_tag = self.etag_for_view(view);
        let tag = format!("\"md-{}\"", raw_tag.trim_matches('"'));
        let Some(ref source) = self.cached_source else {
            return Err("source unavailable".into());
        };
        if self.is_markdown {
            let mut eff_options = base_options.clone();
            eff_options.includes = self.cached_includes.clone();
            if let Some(aud) = view.audience {
                eff_options.audience = Some(aud);
            }
            if let Some(ref target) = view.target {
                eff_options.targets = vec![target.clone()];
            }
            let doc = sorane_mark::export_ai_markdown(
                source,
                &eff_options,
                &AiMarkdownOptions::default(),
            )
            .map_err(|err| err.to_string())?;
            return Ok((doc.markdown, doc.estimated_tokens, tag));
        }

        let mut max_backticks = 0usize;
        let mut run = 0usize;
        for &b in source.as_bytes() {
            if b == b'`' {
                run += 1;
                max_backticks = max_backticks.max(run);
            } else {
                run = 0;
            }
        }
        let fence = "`".repeat(max_backticks.max(2) + 1);
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.trim().to_ascii_lowercase())
            .unwrap_or_default();
        let newline = if source.ends_with('\n') { "" } else { "\n" };
        let markdown = format!("{fence}{ext}\n{source}{newline}{fence}\n");
        let tokens = sorane_mark::estimate_tokens(&markdown);
        Ok((markdown, tokens, tag))
    }

    pub(super) fn render_standalone_html_for_view(
        &self,
        path: &Path,
        base_options: &RenderOptions,
        theme: &LoadedTheme,
        view: &DocumentViewOverride,
        page: super::pdf_export::PdfPageStyle<'_>,
    ) -> Result<(String, Option<String>), String> {
        let Some(ref source) = self.cached_source else {
            return Err("source unavailable".into());
        };
        let mut eff_options = base_options.clone();
        eff_options.includes = self.cached_includes.clone();
        eff_options.footnotes = sorane_mark::FootnoteMode::InlinePaged;
        eff_options.heading_ids = sorane_mark::HeadingIds::Docs;
        if page.checked {
            if !self.is_markdown {
                return Err("Checked publication requires a Markdown document.".into());
            }
            eff_options.audience = Some(Audience::External);
            eff_options.manual_profile = Some(sorane_mark::ManualProfile::Student);
            eff_options.critic_markup = sorane_mark::CriticMarkup::Accept;
            eff_options.preserve_speaker_notes = false;
            let lint =
                sorane_mark::lint(source, &eff_options, &sorane_mark::LintOptions::default())
                    .map_err(|_| "Could not lint the public edition.".to_owned())?;
            if lint.has_errors() || lint.has_warnings() {
                return Err("Public edition lint failed.".into());
            }
        } else {
            if let Some(aud) = view.audience {
                eff_options.audience = Some(aud);
            }
            if let Some(ref target) = view.target {
                eff_options.targets = vec![target.clone()];
            }
        }
        let active_theme = match theme {
            LoadedTheme::Single(t) => Some(t),
            LoadedTheme::Dual { light, .. } => Some(light),
            LoadedTheme::None => None,
        };
        let standalone_opts = sorane_mark::StandaloneOptions {
            page_size: page.size.map(str::to_owned),
            writing_mode: page.writing_mode,
            target_counter_pages: page.checked,
            print_link_urls: !page.checked,
            paged_footnotes_css: true,
            print_styles: true,
            ..sorane_mark::StandaloneOptions::default()
        };
        let md_owned;
        let md_input = if self.is_markdown {
            source.as_str()
        } else {
            let mut max_backticks = 0usize;
            let mut run = 0usize;
            for &b in source.as_bytes() {
                if b == b'`' {
                    run += 1;
                    max_backticks = max_backticks.max(run);
                } else {
                    run = 0;
                }
            }
            let fence = "`".repeat(max_backticks.max(2) + 1);
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .map(|s| s.trim().to_ascii_lowercase())
                .unwrap_or_default();
            let newline = if source.ends_with('\n') { "" } else { "\n" };
            md_owned = format!("{fence}{ext}\n{source}{newline}{fence}\n");
            md_owned.as_str()
        };
        let html =
            sorane_mark::render_standalone(md_input, &eff_options, active_theme, &standalone_opts)
                .map_err(|err| {
                    if page.checked {
                        "Public edition rendering failed.".to_owned()
                    } else {
                        err.to_string()
                    }
                })?;
        let title = path
            .file_stem()
            .and_then(|s| s.to_str())
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned);
        Ok((html, title))
    }
}
