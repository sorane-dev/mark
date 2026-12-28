// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
    ffi::OsString,
    fs, io,
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

use pulldown_cmark::{Event, Parser, Tag};
use sorane_mark::{
    AssetResolver, DiskFenceCache, FenceCache, MemoryFenceCache, RenderOptions, RenderedDocument,
    is_safe_relative_asset_path, resolve_document_assets, select_body,
};

use crate::cli_support::{CliResult, paths, project_config};

pub(super) struct BatchInput {
    pub(super) path: PathBuf,
    pub(super) display_path: String,
    pub(super) rel_out: PathBuf,
}

fn sanitize_rel_components(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        if let Component::Normal(seg) = component {
            out.push(seg);
        }
    }
    out
}

fn walk_markdown_dir(
    dir: &Path,
    base: &Path,
    prefix: Option<&Path>,
    out: &mut Vec<(PathBuf, String, PathBuf, bool)>,
) -> CliResult<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<std::result::Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            if !paths::is_skipped_dir_name(&entry.file_name()) {
                walk_markdown_dir(&path, base, prefix, out)?;
            }
        } else if file_type.is_file() && paths::is_markdown_file(&path) {
            let rel = path.strip_prefix(base).unwrap_or(&path);
            let rel_out = match prefix {
                Some(p) => p.join(rel),
                None => rel.to_path_buf(),
            };
            let display_path = paths::normalize_display_path(&path);
            out.push((path, display_path, rel_out, true));
        }
    }
    Ok(())
}

pub(super) fn collect_inputs(inputs: &[OsString]) -> CliResult<Vec<BatchInput>> {
    let multi = inputs.len() > 1;
    let mut dir_name_counts: HashMap<String, usize> = HashMap::new();
    let mut metas: Vec<(PathBuf, fs::Metadata)> = Vec::with_capacity(inputs.len());
    for arg in inputs {
        let path = PathBuf::from(arg);
        let meta = fs::metadata(&path)?;
        if meta.is_dir()
            && multi
            && let Some(name) = path
                .file_name()
                .filter(|name| *name != "." && *name != "..")
        {
            *dir_name_counts
                .entry(name.to_string_lossy().to_ascii_lowercase())
                .or_insert(0) += 1;
        }
        metas.push((path, meta));
    }

    let mut raw: Vec<(PathBuf, String, PathBuf, bool)> = Vec::new();
    for (path, meta) in metas {
        if meta.is_dir() {
            let prefix = if multi {
                let base = path
                    .file_name()
                    .filter(|name| *name != "." && *name != "..");
                let collides = base.is_some_and(|name| {
                    dir_name_counts
                        .get(&name.to_string_lossy().to_ascii_lowercase())
                        .copied()
                        .unwrap_or(0)
                        > 1
                });
                if collides {
                    let sanitized = sanitize_rel_components(&path);
                    if sanitized.as_os_str().is_empty() {
                        base.map(PathBuf::from)
                    } else {
                        Some(sanitized)
                    }
                } else {
                    base.map(PathBuf::from)
                }
            } else {
                None
            };
            walk_markdown_dir(&path, &path, prefix.as_deref(), &mut raw)?;
        } else if meta.is_file() {
            let file_name = path
                .file_name()
                .map(PathBuf::from)
                .unwrap_or_else(|| sanitize_rel_components(&path));
            raw.push((
                path.clone(),
                paths::normalize_display_path(&path),
                file_name,
                false,
            ));
        } else {
            return Err(format!("expected a regular file or directory: {}", path.display()).into());
        }
    }
    if raw.is_empty() {
        return Err("no Markdown files found".into());
    }

    let explicit_stem_key = |rel: &Path| -> String {
        rel.file_stem()
            .unwrap_or(rel.as_os_str())
            .to_string_lossy()
            .to_ascii_lowercase()
    };
    let mut file_name_counts: HashMap<String, usize> = HashMap::new();
    for (_, _, rel, from_dir) in &raw {
        if !from_dir {
            *file_name_counts.entry(explicit_stem_key(rel)).or_insert(0) += 1;
        }
    }

    let collected = raw
        .into_iter()
        .map(|(path, display_path, rel_out, from_dir)| {
            let final_rel = if !from_dir
                && file_name_counts
                    .get(&explicit_stem_key(&rel_out))
                    .copied()
                    .unwrap_or(0)
                    > 1
            {
                let sanitized = sanitize_rel_components(&path);
                if sanitized.as_os_str().is_empty() {
                    rel_out
                } else {
                    sanitized
                }
            } else {
                rel_out
            };
            BatchInput {
                path,
                display_path,
                rel_out: final_rel,
            }
        })
        .collect();
    Ok(collected)
}

pub(super) fn with_html_ext(rel: &Path) -> PathBuf {
    rel.with_extension("html")
}

pub(super) fn with_suffix(rel: &Path, suffix: &str) -> PathBuf {
    let mut out = rel.to_path_buf();
    let stem = rel
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "document".to_owned());
    out.set_file_name(format!("{stem}{suffix}"));
    out
}

static ATOMIC_WRITE_SEQ: AtomicUsize = AtomicUsize::new(0);

pub(super) fn write_file_atomic_no_symlink(dest: &Path, content: &[u8]) -> CliResult<()> {
    use std::io::Write as _;

    if fs::symlink_metadata(dest).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(format!("refusing to write through symlink: {}", dest.display()).into());
    }
    let parent = paths::parent_dir_or_dot(dest);
    let seq = ATOMIC_WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("output");
    let tmp = parent.join(format!(".{name}.{}.{seq}.tmp", std::process::id()));
    let written = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(content)?;
        file.flush()?;
        Ok(())
    })();
    if let Err(err) = written {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    if let Err(err) = fs::rename(&tmp, dest) {
        let _ = fs::remove_file(&tmp);
        return Err(err.into());
    }
    Ok(())
}

pub(super) fn ensure_confined_batch_dir(out_dir: &Path, rel_dir: &Path) -> CliResult<()> {
    if fs::symlink_metadata(out_dir).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(format!(
            "refusing to write into symlink output directory: {}",
            out_dir.display()
        )
        .into());
    }
    fs::create_dir_all(out_dir)?;
    let canon_root = fs::canonicalize(out_dir)?;
    let mut cur = out_dir.to_path_buf();
    for comp in rel_dir.components() {
        match comp {
            Component::CurDir => continue,
            Component::Normal(seg) => cur.push(seg),
            _ => {
                return Err(format!(
                    "invalid batch output relative directory: {}",
                    rel_dir.display()
                )
                .into());
            }
        }
        match fs::symlink_metadata(&cur) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "refusing to traverse symlink directory in output path: {}",
                        cur.display()
                    )
                    .into());
                }
                if !meta.is_dir() {
                    return Err(format!(
                        "output path component is not a directory: {}",
                        cur.display()
                    )
                    .into());
                }
                let canon_cur = fs::canonicalize(&cur)?;
                if !canon_cur.starts_with(&canon_root) {
                    return Err(
                        format!("output directory escapes batch root: {}", cur.display()).into(),
                    );
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&cur)?;
            }
            Err(err) => return Err(err.into()),
        }
    }
    Ok(())
}

pub(super) fn write_batch_file(out_dir: &Path, rel: &Path, content: &str) -> CliResult<()> {
    if rel
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(format!("invalid batch output relative path: {}", rel.display()).into());
    }
    if let Some(rel_parent) = rel.parent()
        && !rel_parent.as_os_str().is_empty()
    {
        ensure_confined_batch_dir(out_dir, rel_parent)?;
    } else {
        ensure_confined_batch_dir(out_dir, Path::new(""))?;
    }
    let dest = out_dir.join(rel);
    if fs::symlink_metadata(&dest).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err(format!("refusing to access symlink destination: {}", dest.display()).into());
    }
    if let Ok(existing) = fs::read(&dest)
        && existing == content.as_bytes()
    {
        return Ok(());
    }
    write_file_atomic_no_symlink(&dest, content.as_bytes())
}

pub(super) fn collect_existing_markdown_targets(
    entries: &[(String, PathBuf, String)],
    options: &RenderOptions,
) -> CliResult<HashSet<String>> {
    let mut existing = HashSet::new();
    for (display_path, fs_path, source) in entries {
        let parent = paths::parent_dir_or_dot(fs_path);
        let body_text: Cow<'_, str> = if source.contains("{{") || source.contains(":::") {
            select_body(source, options)?.text
        } else {
            Cow::Borrowed(source)
        };
        let may_have_md_link = body_text
            .as_bytes()
            .windows(3)
            .any(|w| w.eq_ignore_ascii_case(b".md"))
            || body_text
                .as_bytes()
                .windows(9)
                .any(|w| w.eq_ignore_ascii_case(b".markdown"));
        if may_have_md_link {
            for event in Parser::new(body_text.as_ref()) {
                let Event::Start(Tag::Link { dest_url, .. }) = event else {
                    continue;
                };
                let trimmed = dest_url.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    continue;
                }
                let before_hash = trimmed.split_once('#').map_or(trimmed, |(p, _)| p);
                let path_part = before_hash
                    .split_once('?')
                    .map_or(before_hash, |(p, _)| p)
                    .trim();
                if path_part.is_empty() {
                    continue;
                }
                let before_slash = path_part.split('/').next().unwrap_or("");
                if before_slash.contains(':') {
                    continue;
                }
                let lower = path_part.to_ascii_lowercase();
                if !(lower.ends_with(".md") || lower.ends_with(".markdown")) {
                    continue;
                }
                if parent.join(path_part).is_file() {
                    existing.insert(paths::resolve_workspace_path(display_path, path_part));
                }
            }
        }
        for inc_ref in paths::extract_include_paths(source) {
            if parent.join(&inc_ref).is_file() {
                existing.insert(paths::resolve_workspace_path(display_path, &inc_ref));
            }
        }
    }
    Ok(existing)
}

pub(super) fn format_fragment_output(rendered: &RenderedDocument) -> String {
    match &rendered.stylesheet {
        Some(stylesheet) => format!(
            "<style>\n{}</style>\n{}",
            stylesheet.css, rendered.document.html
        ),
        None => rendered.document.html.clone(),
    }
}

pub(super) fn source_may_have_includes(source: &str) -> bool {
    source.contains(":::") || source.contains("include:") || source.contains("src=")
}

const MAX_CLI_FENCE_SRC_BYTES: usize = 512 * 1024;

struct FsAssetResolver {
    root: PathBuf,
    canon_root: PathBuf,
}

impl AssetResolver for FsAssetResolver {
    fn read_utf8(&self, rel_path: &str) -> Result<Option<String>, String> {
        use std::io::Read as _;
        let Some(safe_rel) = is_safe_relative_asset_path(rel_path) else {
            return Ok(None);
        };
        let candidate = self.root.join(&safe_rel);
        let Ok(canon) = fs::canonicalize(&candidate) else {
            return Ok(None);
        };
        if !canon.starts_with(&self.canon_root) || !canon.is_file() {
            return Ok(None);
        }
        let file = fs::File::open(&canon)
            .map_err(|err| format!("failed to open {}: {err}", candidate.display()))?;
        let mut buf = Vec::new();
        file.take((MAX_CLI_FENCE_SRC_BYTES as u64).saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|err| format!("failed to read {}: {err}", candidate.display()))?;
        if buf.len() > MAX_CLI_FENCE_SRC_BYTES {
            return Err(format!(
                "external fence asset {} exceeds {MAX_CLI_FENCE_SRC_BYTES} bytes",
                candidate.display()
            ));
        }
        let text = String::from_utf8(buf).map_err(|err| {
            format!(
                "external fence asset {} is not UTF-8: {err}",
                candidate.display()
            )
        })?;
        Ok(Some(text))
    }
}

pub(super) fn resolve_fence_src_assets(
    source: &str,
    base_dir: &Path,
    includes: &mut BTreeMap<String, String>,
) -> CliResult<()> {
    if !source.contains("src=") || !base_dir.is_dir() {
        return Ok(());
    }
    let Ok(canon_root) = fs::canonicalize(base_dir) else {
        return Ok(());
    };
    let resolver = FsAssetResolver {
        root: base_dir.to_path_buf(),
        canon_root,
    };
    let loaded = resolve_document_assets(source, &resolver)?;
    for (key, val) in loaded.includes {
        includes.entry(key).or_insert(val);
    }
    Ok(())
}

pub(super) enum BatchOptions<'a> {
    Base(&'a RenderOptions),
    Shared(Arc<RenderOptions>),
}

impl AsRef<RenderOptions> for BatchOptions<'_> {
    fn as_ref(&self) -> &RenderOptions {
        match self {
            Self::Base(opts) => opts,
            Self::Shared(opts) => opts.as_ref(),
        }
    }
}

pub(super) struct LocalIncludeCache<'a> {
    base: &'a RenderOptions,
    include_dir: Option<PathBuf>,
    dirs: Mutex<HashMap<PathBuf, Option<Arc<RenderOptions>>>>,
}

impl<'a> LocalIncludeCache<'a> {
    pub(super) fn new(base: &'a RenderOptions, include_dir: Option<&Path>) -> Self {
        Self {
            base,
            include_dir: include_dir.map(Path::to_path_buf),
            dirs: Mutex::new(HashMap::new()),
        }
    }

    pub(super) fn options_for(
        &self,
        input_path: &Path,
        source: &str,
    ) -> CliResult<BatchOptions<'a>> {
        if !source_may_have_includes(source) {
            return Ok(BatchOptions::Base(self.base));
        }
        let dir = input_path
            .parent()
            .map(|_| paths::parent_dir_or_dot(input_path).to_path_buf());
        let base_opts: BatchOptions<'a> = if self.include_dir.is_none()
            && let Some(ref dir) = dir
        {
            if let Some(cached) = self.dirs.lock().unwrap_or_else(|e| e.into_inner()).get(dir) {
                match cached {
                    Some(arc) => BatchOptions::Shared(Arc::clone(arc)),
                    None => BatchOptions::Base(self.base),
                }
            } else {
                let mut local = BTreeMap::new();
                if dir.is_dir() {
                    project_config::load_includes_from_dir(dir, dir, &mut local)?;
                }
                let next = if local.is_empty() {
                    None
                } else {
                    let mut merged = self.base.clone();
                    for (key, val) in local {
                        merged.includes.entry(key).or_insert(val);
                    }
                    Some(Arc::new(merged))
                };
                let mut guard = self.dirs.lock().unwrap_or_else(|e| e.into_inner());
                let entry = guard.entry(dir.clone()).or_insert(next);
                match entry {
                    Some(arc) => BatchOptions::Shared(Arc::clone(arc)),
                    None => BatchOptions::Base(self.base),
                }
            }
        } else {
            BatchOptions::Base(self.base)
        };

        if !source.contains("src=") {
            return Ok(base_opts);
        }
        let mut extra = BTreeMap::new();
        if let Some(ref inc_dir) = self.include_dir {
            resolve_fence_src_assets(source, inc_dir, &mut extra)?;
        }
        if let Some(ref dir) = dir {
            resolve_fence_src_assets(source, dir, &mut extra)?;
        }
        if extra.is_empty() {
            return Ok(base_opts);
        }
        let mut merged = base_opts.as_ref().clone();
        for (key, val) in extra {
            merged.includes.entry(key).or_insert(val);
        }
        Ok(BatchOptions::Shared(Arc::new(merged)))
    }
}

pub(super) enum CliCache {
    Memory(MemoryFenceCache),
    Disk(DiskFenceCache),
}

impl FenceCache for CliCache {
    fn get(&mut self, key: &str) -> Option<String> {
        match self {
            Self::Memory(cache) => cache.get(key),
            Self::Disk(cache) => cache.get(key),
        }
    }

    fn insert(&mut self, key: String, html: String) {
        match self {
            Self::Memory(cache) => cache.insert(key, html),
            Self::Disk(cache) => cache.insert(key, html),
        }
    }
}

pub(super) fn with_local_includes(
    base: &RenderOptions,
    input_file: Option<&Path>,
    source: &str,
    include_dir: Option<&Path>,
) -> CliResult<RenderOptions> {
    let mut cloned = base.clone();
    if let Some(inc_dir) = include_dir {
        resolve_fence_src_assets(source, inc_dir, &mut cloned.includes)?;
    }
    let Some(file) = input_file.filter(|p| p.parent().is_some()) else {
        return Ok(cloned);
    };
    let dir = paths::parent_dir_or_dot(file);
    if dir.is_dir() {
        if include_dir.is_none() {
            project_config::load_includes_from_dir(dir, dir, &mut cloned.includes)?;
        }
        resolve_fence_src_assets(source, dir, &mut cloned.includes)?;
    }
    Ok(cloned)
}
