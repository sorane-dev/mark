// SPDX-License-Identifier: MIT OR Apache-2.0

use sorane_mark::{
    Audience, DiskFenceCache, FenceCache, MemoryFenceCache, PreviewFormat, RenderExtensions,
    RenderOptions, Renderer, Theme, ThemeTokenSource, analyze, preview,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    env,
    error::Error,
    ffi::OsString,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};
use tiny_http::{Header, Method, Response, Server};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const USAGE: &str =
    "Usage: sorane-preview [--watch] [--no-open] [--highlight] [--config FILE | --no-config] [--profile NAME] [--options FILE]
                      [--target T] [--vars FILE] [--include-dir DIR]
                      [--cache-dir DIR | --no-cache]
                      [--theme auto|light|dark|FILE [--theme-tokens-css FILE | --theme-tokens-json FILE]]
                      ([--] FILE | --zed-file)
Serve a snapshot on loopback until Ctrl+C. With --watch, reload saved changes.";

#[derive(Debug, PartialEq, Eq)]
struct CliArgs {
    watch: bool,
    launch: bool,
    highlight: bool,
    input: PathBuf,
    config_file: Option<PathBuf>,
    no_config: bool,
    profile: Option<String>,
    targets: Vec<String>,
    vars_files: Vec<PathBuf>,
    include_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
    no_cache: bool,
    options_file: Option<PathBuf>,
    theme_file: Option<PathBuf>,
    token_file: Option<(bool, PathBuf)>,
}

#[derive(Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)]
enum ParsedArgs {
    Help,
    Run(CliArgs),
}

enum PreviewTheme {
    Single(Theme),
    Dual { light: Theme, dark: Theme },
}

fn parse_args<I>(args: I, zed_file: Option<OsString>) -> Result<ParsedArgs>
where
    I: IntoIterator<Item = OsString>,
{
    let mut watch = false;
    let mut launch = true;
    let mut highlight = false;
    let mut input = None;
    let mut flags = true;
    let mut config_file = None;
    let mut no_config = false;
    let mut profile: Option<String> = None;
    let mut targets: Vec<String> = Vec::new();
    let mut vars_files: Vec<PathBuf> = Vec::new();
    let mut include_dir: Option<PathBuf> = None;
    let mut cache_dir = None;
    let mut no_cache = false;
    let mut options_file = None;
    let mut theme_file = None;
    let mut token_file = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.to_str().filter(|_| flags) {
            Some("--") => flags = false,
            Some("--zed-file") if input.is_none() => {
                input = Some(PathBuf::from(zed_file.clone().ok_or("ZED_FILE is unset")?));
            }
            Some("--config") if config_file.is_none() => {
                config_file = Some(PathBuf::from(
                    iter.next().ok_or("--config requires a file")?,
                ));
            }
            Some("--no-config") => no_config = true,
            Some("--profile") if profile.is_none() => {
                let raw = iter.next().ok_or("--profile requires a profile name")?;
                let name = raw
                    .to_str()
                    .ok_or("--profile must be UTF-8")?
                    .trim()
                    .to_string();
                if name.is_empty() {
                    return Err("--profile requires a non-empty profile name".into());
                }
                profile = Some(name);
            }
            Some("--target") => {
                let raw = iter.next().ok_or("--target requires a target name")?;
                let s = raw.to_str().ok_or("--target must be UTF-8")?;
                for part in s.split(',') {
                    let t = part.trim().to_ascii_lowercase();
                    if !t.is_empty() && !targets.contains(&t) {
                        targets.push(t);
                    }
                }
            }
            Some("--vars") => {
                vars_files.push(PathBuf::from(
                    iter.next().ok_or("--vars requires a YAML or JSON file")?,
                ));
            }
            Some("--include-dir") if include_dir.is_none() => {
                include_dir = Some(PathBuf::from(
                    iter.next().ok_or("--include-dir requires a directory")?,
                ));
            }
            Some("--cache-dir") if cache_dir.is_none() => {
                cache_dir = Some(PathBuf::from(
                    iter.next().ok_or("--cache-dir requires a directory")?,
                ));
            }
            Some("--no-cache") => no_cache = true,
            Some("--options") if options_file.is_none() => {
                options_file = Some(PathBuf::from(iter.next().ok_or(USAGE)?));
            }
            Some("--theme") if theme_file.is_none() => {
                theme_file = Some(PathBuf::from(iter.next().ok_or("--theme requires a file")?));
            }
            Some(flag @ ("--theme-tokens-css" | "--theme-tokens-json")) => {
                if token_file.is_some() {
                    return Err("pass only one external theme token file".into());
                }
                let file = PathBuf::from(iter.next().ok_or("theme token option requires a file")?);
                token_file = Some((flag == "--theme-tokens-css", file));
            }
            Some("--watch") => watch = true,
            Some("--no-open") => launch = false,
            Some("--highlight") => highlight = true,
            Some("-h" | "--help") => return Ok(ParsedArgs::Help),
            Some(s) if s.starts_with('-') => return Err(USAGE.into()),
            _ if input.is_none() => input = Some(PathBuf::from(arg)),
            _ => return Err(USAGE.into()),
        }
    }
    if config_file.is_some() && no_config {
        return Err("--config and --no-config cannot be used together".into());
    }
    if profile.is_some() && no_config {
        return Err("--profile and --no-config cannot be used together".into());
    }
    if cache_dir.is_some() && no_cache {
        return Err("--cache-dir and --no-cache cannot be used together".into());
    }
    if theme_file.is_none() && token_file.is_some() {
        return Err("external theme tokens require --theme".into());
    }
    let input = input.ok_or(USAGE)?;
    Ok(ParsedArgs::Run(CliArgs {
        watch,
        launch,
        highlight,
        input,
        config_file,
        no_config,
        profile,
        targets,
        vars_files,
        include_dir,
        cache_dir,
        no_cache,
        options_file,
        theme_file,
        token_file,
    }))
}

fn load_single_theme(spec: &Path, token_file: Option<&(bool, PathBuf)>) -> Result<Theme> {
    if !spec.exists() {
        match spec.to_str() {
            Some("light") => {
                if token_file.is_some() {
                    return Err(
                        "external theme tokens cannot be combined with built-in \"light\" preset"
                            .into(),
                    );
                }
                return Ok(Theme::light());
            }
            Some("dark") => {
                if token_file.is_some() {
                    return Err(
                        "external theme tokens cannot be combined with built-in \"dark\" preset"
                            .into(),
                    );
                }
                return Ok(Theme::dark());
            }
            _ => {}
        }
    }
    let yaml = fs::read_to_string(spec)?;
    let tokens = token_file
        .map(|(css, path)| fs::read_to_string(path).map(|text| (*css, text)))
        .transpose()?;
    let source = tokens.as_ref().map(|(css, text)| {
        if *css {
            ThemeTokenSource::Css(text)
        } else {
            ThemeTokenSource::Dtcg(text)
        }
    });
    Ok(Theme::from_yaml_with_tokens(&yaml, source)?)
}

fn load_preview_theme(
    cli_theme: Option<&Path>,
    token_file: Option<&(bool, PathBuf)>,
    loaded_cfg: Option<&crate::project_config::LoadedProjectConfig>,
) -> Result<Option<PreviewTheme>> {
    if let Some(file) = cli_theme {
        if !file.exists() && file.to_str() == Some("auto") {
            if token_file.is_some() {
                return Err("external theme tokens cannot be combined with --theme auto".into());
            }
            return Ok(Some(PreviewTheme::Dual {
                light: Theme::light(),
                dark: Theme::dark(),
            }));
        }
        return Ok(Some(PreviewTheme::Single(load_single_theme(
            file, token_file,
        )?)));
    }
    if token_file.is_some() {
        return Err("external theme tokens require --theme".into());
    }
    let Some(loaded) = loaded_cfg else {
        return Ok(None);
    };
    let resolve_spec = |raw: &str| -> Result<PathBuf> {
        let resolved = loaded.resolve_confined_path(raw)?;
        if !resolved.exists() && matches!(raw, "light" | "dark" | "auto") {
            Ok(PathBuf::from(raw))
        } else {
            Ok(resolved)
        }
    };
    let cfg_theme_spec = loaded
        .config
        .theme
        .as_deref()
        .map(resolve_spec)
        .transpose()?;
    let cfg_is_auto = loaded.config.theme.as_deref() == Some("auto")
        && cfg_theme_spec.as_deref() == Some(Path::new("auto"));
    if cfg_is_auto || loaded.config.theme_light.is_some() || loaded.config.theme_dark.is_some() {
        if loaded.config.theme_tokens_css.is_some() || loaded.config.theme_tokens_json.is_some() {
            return Err("external theme tokens cannot be combined with dual themes".into());
        }
        let light = match loaded.config.theme_light.as_deref() {
            Some(path) => load_single_theme(&resolve_spec(path)?, None)?,
            None => Theme::light(),
        };
        let dark = match loaded.config.theme_dark.as_deref() {
            Some(path) => load_single_theme(&resolve_spec(path)?, None)?,
            None => Theme::dark(),
        };
        return Ok(Some(PreviewTheme::Dual { light, dark }));
    }
    let Some(spec) = cfg_theme_spec else {
        return Ok(None);
    };
    let tokens = if let Some(ref css) = loaded.config.theme_tokens_css {
        Some((true, loaded.resolve_confined_path(css)?))
    } else {
        loaded
            .config
            .theme_tokens_json
            .as_deref()
            .map(|json| {
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>((
                    false,
                    loaded.resolve_confined_path(json)?,
                ))
            })
            .transpose()?
    };
    Ok(Some(PreviewTheme::Single(load_single_theme(
        &spec,
        tokens.as_ref(),
    )?)))
}

struct LayeredCache {
    mem: MemoryFenceCache,
    disk: Option<DiskFenceCache>,
}

impl LayeredCache {
    fn new(disk: Option<DiskFenceCache>) -> Self {
        Self {
            mem: MemoryFenceCache::with_max_entries(256),
            disk,
        }
    }

    #[cfg(test)]
    fn hits(&self) -> usize {
        self.mem.hits()
    }

    #[cfg(test)]
    fn misses(&self) -> usize {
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

fn is_markdown_preview_path(path: &Path) -> bool {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    PreviewFormat::from_name(&ext).is_none()
}

fn render_source(
    source: &str,
    path: &Path,
    options: &RenderOptions,
    theme: Option<&PreviewTheme>,
    cache: &mut LayeredCache,
) -> Result<(String, String)> {
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if let Some(format) = PreviewFormat::from_name(&ext) {
        let html = preview(source, format)?.html;
        let html = match theme {
            Some(PreviewTheme::Single(theme)) => format!(
                "<div class=\"{}\">\n{html}</div>\n",
                theme.stylesheet().class_name
            ),
            Some(PreviewTheme::Dual { light, dark }) => format!(
                "<div class=\"{}\">\n{html}</div>\n",
                Theme::dual_stylesheet(light, dark).class_name
            ),
            None => html,
        };
        return Ok((html, String::new()));
    }
    let mut extensions = RenderExtensions::new().with_cache(cache);
    let renderer = match theme {
        Some(PreviewTheme::Single(theme)) => Renderer::with_options(options).theme(theme),
        Some(PreviewTheme::Dual { light, dark }) => {
            Renderer::with_options(options).theme_pair(light, dark)
        }
        None => Renderer::with_options(options),
    };
    let doc = renderer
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
    Ok((doc.html, warnings))
}

fn collect_available_targets(source: &str, options: &RenderOptions) -> Vec<String> {
    let mut found = BTreeSet::new();
    for t in &options.targets {
        let norm = t.trim().to_ascii_lowercase();
        if !norm.is_empty() {
            found.insert(norm);
        }
    }
    if let Ok(analysis) = analyze(source, options)
        && let Some(meta) = analysis.metadata.as_ref()
        && let Some(targets_val) = meta.values.get("targets")
    {
        match targets_val {
            serde_json::Value::Array(items) => {
                for item in items {
                    if let Some(s) = item.as_str() {
                        let norm = s.trim().to_ascii_lowercase();
                        if !norm.is_empty() {
                            found.insert(norm);
                        }
                    }
                }
            }
            serde_json::Value::String(s) => {
                for part in s.split(',') {
                    let norm = part.trim().to_ascii_lowercase();
                    if !norm.is_empty() {
                        found.insert(norm);
                    }
                }
            }
            _ => {}
        }
    }
    let mut fence_char: Option<u8> = None;
    for line in source.lines() {
        let trimmed = line.trim_start();
        if let Some(fc) = fence_char {
            if trimmed.bytes().take_while(|&b| b == fc).count() >= 3
                && trimmed.bytes().all(|b| b == fc || b.is_ascii_whitespace())
            {
                fence_char = None;
            }
            continue;
        }
        if trimmed.starts_with("```") {
            fence_char = Some(b'`');
            continue;
        }
        if trimmed.starts_with("~~~") {
            fence_char = Some(b'~');
            continue;
        }
        let Some(after) = trimmed.strip_prefix(":::") else {
            continue;
        };
        let info = after.trim();
        if info.is_empty() {
            continue;
        }
        let lower = info.to_ascii_lowercase();
        if matches!(lower.as_str(), "slide-only" | "slides-only") {
            found.insert("slides".into());
            found.insert("pptx".into());
            continue;
        }
        if lower == "summary-only" {
            found.insert("summary".into());
            continue;
        }
        if lower == "rag-only" {
            found.insert("rag".into());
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
                found.insert(norm);
            }
        }
    }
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
struct DocumentViewOverride {
    audience: Option<Audience>,
    target: Option<String>,
}

impl DocumentViewOverride {
    fn cache_key(&self) -> (Option<u8>, Option<String>) {
        let aud = self.audience.map(|a| match a {
            Audience::External => 0,
            Audience::Internal => 1,
        });
        (aud, self.target.clone())
    }
}

fn parse_document_query(query: &str) -> DocumentViewOverride {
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

fn collect_include_stamps_recursive(
    dir: &Path,
    out: &mut Vec<(PathBuf, Option<(SystemTime, u64)>)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = entries.filter_map(std::result::Result::ok).collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        let name = entry.file_name();
        let lossy = name.to_string_lossy();
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            if !lossy.starts_with('.') && !matches!(lossy.as_ref(), "target" | "node_modules") {
                collect_include_stamps_recursive(&path, out);
            }
        } else if ft.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("markdown"))
        {
            let stamp = fs::metadata(&path)
                .and_then(|m| Ok((m.modified()?, m.len())))
                .ok();
            out.push((path, stamp));
        }
    }
}

fn collect_watch_stamp(path: &Path, include_dir: Option<&Path>) -> WatchStamp {
    let input = fs::metadata(path)
        .and_then(|m| Ok((m.modified()?, m.len())))
        .ok();
    let mut includes = Vec::new();
    if let Some(dir) = include_dir
        && dir.is_dir()
    {
        collect_include_stamps_recursive(dir, &mut includes);
    }
    WatchStamp { input, includes }
}

struct Snapshot {
    stamp: Option<WatchStamp>,
    revision: u64,
    json: String,
    cache: LayeredCache,
    cached_source: Option<String>,
    cached_includes: BTreeMap<String, String>,
    available_targets: Vec<String>,
    is_markdown: bool,
    view_cache: HashMap<(Option<u8>, Option<String>), String>,
}

impl Snapshot {
    #[cfg(test)]
    fn new() -> Self {
        Self::with_cache(None)
    }

    fn with_cache(disk: Option<DiskFenceCache>) -> Self {
        Self {
            stamp: None,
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
    fn update(&mut self, path: &Path, options: &RenderOptions, theme: Option<&PreviewTheme>) {
        self.update_with_includes(path, None, options, theme);
    }

    fn update_with_includes(
        &mut self,
        path: &Path,
        include_watch: Option<(&Path, bool)>,
        options: &RenderOptions,
        theme: Option<&PreviewTheme>,
    ) {
        let include_dir = include_watch.map(|(dir, _)| dir);
        let stamp = collect_watch_stamp(path, include_dir);
        if stamp.input.is_some() && self.stamp.as_ref() == Some(&stamp) {
            return;
        }
        self.stamp = Some(stamp);
        let mut eff_options = options.clone();
        if let Some((dir, explicit)) = include_watch
            && dir.is_dir()
        {
            let mut dir_includes = BTreeMap::new();
            if crate::project_config::load_includes_from_dir(dir, dir, &mut dir_includes).is_ok() {
                if explicit {
                    for (k, v) in dir_includes {
                        eff_options.includes.insert(k, v);
                    }
                } else {
                    for (k, v) in dir_includes {
                        eff_options.includes.entry(k).or_insert(v);
                    }
                }
            }
        }
        let is_markdown = is_markdown_preview_path(path);
        let (html, message, available_targets, new_source) = match fs::read_to_string(path) {
            Ok(source) => {
                let targets = if is_markdown {
                    collect_available_targets(&source, &eff_options)
                } else {
                    Vec::new()
                };
                match render_source(&source, path, &eff_options, theme, &mut self.cache) {
                    Ok((html, message)) => (Some(html), message, targets, Some(source)),
                    Err(e) => (None, e.to_string(), targets, Some(source)),
                }
            }
            Err(e) => {
                self.stamp = None;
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

    fn etag_for_view(&self, view: &DocumentViewOverride) -> String {
        if *view == DocumentViewOverride::default() {
            return format!("\"{}\"", self.revision);
        }
        let aud_str = match view.audience {
            Some(Audience::External) => "external",
            Some(Audience::Internal) => "internal",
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

    fn render_for_view(
        &mut self,
        path: &Path,
        base_options: &RenderOptions,
        theme: Option<&PreviewTheme>,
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
                Ok((html, message)) => (Some(html), message),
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
}

#[derive(Clone, Copy)]
enum PreviewThemeRef<'a> {
    Single(&'a Theme),
    Dual { light: &'a Theme, dark: &'a Theme },
}

impl PreviewTheme {
    fn as_ref(&self) -> PreviewThemeRef<'_> {
        match self {
            Self::Single(theme) => PreviewThemeRef::Single(theme),
            Self::Dual { light, dark } => PreviewThemeRef::Dual { light, dark },
        }
    }
}

fn write_preview_root_vars(css: &mut String, selector: &str, theme: &Theme, indent: &str) {
    let _ = writeln!(css, "{indent}{selector} {{");
    if let Some(v) = theme.color("surface") {
        let _ = writeln!(css, "{indent}  --preview-bg: {v};");
    }
    if let Some(v) = theme.color("text") {
        let _ = writeln!(css, "{indent}  --preview-fg: {v};");
    }
    if let Some(v) = theme.color("surface_subtle") {
        let _ = writeln!(css, "{indent}  --preview-chrome-bg: {v};");
    }
    if let Some(v) = theme.color("primary") {
        let _ = writeln!(css, "{indent}  --preview-accent: {v};");
    }
    if let Some(v) = theme.color("text_muted") {
        let _ = writeln!(css, "{indent}  --preview-chrome-muted: {v};");
    }
    if let Some(v) = theme.color("link").or_else(|| theme.color("primary")) {
        let _ = writeln!(css, "{indent}  --preview-link: {v};");
    }
    if let Some(v) = theme
        .color("code_background")
        .or_else(|| theme.color("surface_subtle"))
    {
        let _ = writeln!(css, "{indent}  --preview-code-bg: {v};");
    }
    if theme.is_dark() {
        css.push_str(indent);
        css.push_str("  --preview-chrome-border: #334155;\n");
        css.push_str(indent);
        css.push_str("  --preview-table-border: #334155;\n");
        css.push_str(indent);
        css.push_str("  --preview-quote-border: #475569;\n");
        css.push_str(indent);
        css.push_str("  --preview-notice: #fbbf24;\n");
    } else {
        css.push_str(indent);
        css.push_str("  --preview-chrome-border: #dae4e9;\n");
        css.push_str(indent);
        css.push_str("  --preview-table-border: #cfdae0;\n");
        css.push_str(indent);
        css.push_str("  --preview-quote-border: #a7bec8;\n");
        css.push_str(indent);
        css.push_str("  --preview-notice: #953d08;\n");
    }
    let _ = writeln!(css, "{indent}}}");
}

#[cfg(test)]
fn build_page_html(watch: bool, nonce: &str, theme: Option<&Theme>) -> String {
    build_page_html_mode(watch, nonce, theme.map(PreviewThemeRef::Single))
}

fn build_page_html_mode(watch: bool, nonce: &str, theme: Option<PreviewThemeRef<'_>>) -> String {
    let theme_dark = matches!(theme, Some(PreviewThemeRef::Single(t)) if t.is_dark());
    let theme_css = match theme {
        None => String::new(),
        Some(PreviewThemeRef::Single(theme)) => {
            let mut css = theme.stylesheet().css;
            css.push('\n');
            write_preview_root_vars(&mut css, ":root", theme, "");
            css
        }
        Some(PreviewThemeRef::Dual { light, dark }) => {
            let mut css = Theme::dual_stylesheet(light, dark).css;
            css.push('\n');
            write_preview_root_vars(&mut css, ":root", light, "");
            css.push_str("@media (prefers-color-scheme: dark) {\n");
            write_preview_root_vars(&mut css, "html[data-bg=\"auto\"]", dark, "  ");
            css.push_str(
                "  html[data-bg=\"grid\"] { --grid-base: #0f172a; --grid-tile: #1e293b; }\n",
            );
            css.push_str("}\n");
            css
        }
    };
    include_str!("index.html")
        .replace("{{watch}}", if watch { "true" } else { "false" })
        .replace("{{nonce}}", nonce)
        .replace("{{theme_dark}}", if theme_dark { "true" } else { "false" })
        .replace("{{css}}", include_str!("../../../assets/sorane-mark.css"))
        .replace("{{theme_css}}", &theme_css)
}

fn secret() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

pub fn run() -> Result<()> {
    let parsed = match parse_args(env::args_os().skip(1), env::var_os("ZED_FILE"))? {
        ParsedArgs::Help => {
            println!("{USAGE}");
            return Ok(());
        }
        ParsedArgs::Run(cli) => cli,
    };
    if !fs::metadata(&parsed.input)?.is_file() {
        return Err("expected a regular file".into());
    }
    let start_dir = parsed
        .input
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let loaded_cfg = crate::project_config::load_project_config_with_profile(
        parsed.config_file.as_deref(),
        parsed.no_config,
        parsed.profile.as_deref(),
        start_dir,
    )?;
    let cfg_ref = loaded_cfg.as_ref().map(|c| &c.config);
    let has_options = parsed.options_file.is_some();
    let mut options = match parsed.options_file {
        Some(ref path) => serde_json::from_slice(&fs::read(path)?)?,
        None => cfg_ref.and_then(|c| c.options.clone()).unwrap_or_default(),
    };
    if parsed.highlight {
        options.highlight_code = true;
    }
    if !parsed.targets.is_empty() {
        options.targets = parsed.targets.clone();
    }
    let cli_opts_vars = has_options.then(|| std::mem::take(&mut options.vars));
    if let Some(loaded) = loaded_cfg.as_ref() {
        for raw_path in &loaded.config.vars_files {
            crate::project_config::load_vars_file(
                &loaded.resolve_confined_path(raw_path)?,
                &mut options.vars,
            )?;
        }
    }
    if let Some(cli_vars) = cli_opts_vars {
        options.vars.extend(cli_vars);
    }
    for vars_path in &parsed.vars_files {
        crate::project_config::load_vars_file(vars_path, &mut options.vars)?;
    }
    let theme = load_preview_theme(
        parsed.theme_file.as_deref(),
        parsed.token_file.as_ref(),
        loaded_cfg.as_ref(),
    )?;
    let eff_cache_dir = if parsed.no_cache {
        None
    } else if let Some(ref dir) = parsed.cache_dir {
        Some(dir.clone())
    } else {
        loaded_cfg
            .as_ref()
            .and_then(|loaded| loaded.config.cache_dir.as_deref().map(|dir| (loaded, dir)))
            .map(|(loaded, dir)| loaded.resolve_confined_path(dir))
            .transpose()?
    };
    let eff_include_dir = match parsed.include_dir.clone() {
        Some(dir) => Some(dir),
        None => loaded_cfg
            .as_ref()
            .and_then(|loaded| {
                loaded
                    .config
                    .include_dir
                    .as_deref()
                    .map(|dir| (loaded, dir))
            })
            .map(|(loaded, dir)| loaded.resolve_confined_path(dir))
            .transpose()?,
    };
    let include_watch_owned: Option<(PathBuf, bool)> = if is_markdown_preview_path(&parsed.input) {
        if let Some(dir) = eff_include_dir {
            Some((dir, true))
        } else {
            Some((start_dir.to_path_buf(), false))
        }
    } else {
        None
    };
    let include_watch = include_watch_owned
        .as_ref()
        .map(|(dir, explicit)| (dir.as_path(), *explicit));

    let disk_cache = match eff_cache_dir {
        Some(dir) => Some(DiskFenceCache::open(dir)?),
        None => None,
    };
    let mut snapshot = Snapshot::with_cache(disk_cache);
    snapshot.update_with_includes(&parsed.input, include_watch, &options, theme.as_ref());
    let server = Server::http("127.0.0.1:0")?;
    let host = server.server_addr().to_string();
    let root = format!("/{}/", secret()?);
    let data = format!("{root}document");
    let nonce = secret()?;
    let page = build_page_html_mode(
        parsed.watch,
        &nonce,
        theme.as_ref().map(PreviewTheme::as_ref),
    );
    let policy = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; img-src data:; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'"
    );
    let url = format!("http://{host}{root}");
    println!("{url}");
    eprintln!("Serving {} until Ctrl+C", parsed.input.display());
    if parsed.launch
        && let Err(err) = open::that(&url)
    {
        eprintln!("Unable to launch browser ({err}). Open the URL above.");
    }

    for req in server.incoming_requests() {
        let header = |name: &'static str| {
            req.headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
        };
        let host_ok = {
            let mut hosts = req.headers().iter().filter(|h| h.field.equiv("Host"));
            hosts.next().is_some_and(|h| h.value.as_str() == host) && hosts.next().is_none()
        };
        let (req_path, req_query) = req.url().split_once('?').unwrap_or((req.url(), ""));
        let mut response = if req.method() != &Method::Get || !host_ok {
            Response::from_string("").with_status_code(403)
        } else if req_path == root {
            Response::from_string(page.clone()).with_header(
                Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap(),
            )
        } else if req_path == data {
            let view = parse_document_query(req_query);
            if parsed.watch {
                snapshot.update_with_includes(
                    &parsed.input,
                    include_watch,
                    &options,
                    theme.as_ref(),
                );
            }
            let (body, tag) =
                snapshot.render_for_view(&parsed.input, &options, theme.as_ref(), &view);
            if header("If-None-Match") == Some(&tag) {
                Response::from_string("").with_status_code(304)
            } else {
                let mut res = Response::from_string(body)
                    .with_header(Header::from_bytes("Content-Type", "application/json").unwrap());
                if let Ok(etag) = Header::from_bytes("ETag", tag) {
                    res.add_header(etag);
                }
                res
            }
        } else {
            Response::from_string("").with_status_code(404)
        };
        for (key, value) in [
            ("Cache-Control", "no-store"),
            ("Referrer-Policy", "no-referrer"),
            ("X-Content-Type-Options", "nosniff"),
            ("Content-Security-Policy", policy.as_str()),
        ] {
            response.add_header(Header::from_bytes(key, value).unwrap());
        }
        if let Err(e) = req.respond(response) {
            eprintln!("Preview connection: {e}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn os_args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn parse_args_supports_theme_and_tokens() {
        let parsed = parse_args(
            os_args(&[
                "--watch",
                "--no-open",
                "--highlight",
                "--cache-dir",
                ".sorane-cache",
                "--theme",
                "assets/themes/dads.yaml",
                "--theme-tokens-css",
                "tokens.css",
                "doc.md",
            ]),
            None,
        )
        .unwrap();
        assert_eq!(
            parsed,
            ParsedArgs::Run(CliArgs {
                watch: true,
                launch: false,
                highlight: true,
                input: PathBuf::from("doc.md"),
                config_file: None,
                no_config: false,
                profile: None,
                targets: Vec::new(),
                vars_files: Vec::new(),
                include_dir: None,
                cache_dir: Some(PathBuf::from(".sorane-cache")),
                no_cache: false,
                options_file: None,
                theme_file: Some(PathBuf::from("assets/themes/dads.yaml")),
                token_file: Some((true, PathBuf::from("tokens.css"))),
            })
        );

        let dtcg = parse_args(
            os_args(&[
                "--theme",
                "theme.yaml",
                "--theme-tokens-json",
                "tokens.json",
                "--zed-file",
            ]),
            Some(OsString::from("note.md")),
        )
        .unwrap();
        assert_eq!(
            dtcg,
            ParsedArgs::Run(CliArgs {
                watch: false,
                launch: true,
                highlight: false,
                input: PathBuf::from("note.md"),
                config_file: None,
                no_config: false,
                profile: None,
                targets: Vec::new(),
                vars_files: Vec::new(),
                include_dir: None,
                cache_dir: None,
                no_cache: false,
                options_file: None,
                theme_file: Some(PathBuf::from("theme.yaml")),
                token_file: Some((false, PathBuf::from("tokens.json"))),
            })
        );
    }

    #[test]
    fn parse_args_supports_single_source_flags_and_validation() {
        let parsed = parse_args(
            os_args(&[
                "--profile",
                "partner",
                "--target",
                "doc,slides",
                "--target",
                "Slides,summary",
                "--vars",
                "base.yaml",
                "--vars",
                "override.json",
                "--include-dir",
                "includes",
                "guide.md",
            ]),
            None,
        )
        .unwrap();
        assert_eq!(
            parsed,
            ParsedArgs::Run(CliArgs {
                watch: false,
                launch: true,
                highlight: false,
                input: PathBuf::from("guide.md"),
                config_file: None,
                no_config: false,
                profile: Some("partner".into()),
                targets: vec!["doc".into(), "slides".into(), "summary".into()],
                vars_files: vec![PathBuf::from("base.yaml"), PathBuf::from("override.json")],
                include_dir: Some(PathBuf::from("includes")),
                cache_dir: None,
                no_cache: false,
                options_file: None,
                theme_file: None,
                token_file: None,
            })
        );
        assert!(
            parse_args(
                os_args(&["--profile", "partner", "--no-config", "doc.md"]),
                None
            )
            .is_err()
        );
        assert!(parse_args(os_args(&["--profile", "   ", "doc.md"]), None).is_err());
    }

    #[test]
    fn parse_document_query_decodes_audience_and_target() {
        assert_eq!(parse_document_query(""), DocumentViewOverride::default());
        assert_eq!(
            parse_document_query("audience=internal&target=Slides%20Deck"),
            DocumentViewOverride {
                audience: Some(Audience::Internal),
                target: Some("slides deck".into()),
            }
        );
        assert_eq!(
            parse_document_query("audience=unknown&target="),
            DocumentViewOverride::default()
        );
    }

    #[test]
    fn parse_args_rejects_invalid_theme_flag_combinations() {
        assert!(parse_args(os_args(&["--theme-tokens-css", "a.css", "doc.md"]), None).is_err());
        assert!(parse_args(os_args(&["--cache-dir", "c", "--no-cache", "doc.md"]), None).is_err());
        assert!(
            parse_args(
                os_args(&["--theme", "a.yaml", "--theme", "b.yaml", "doc.md"]),
                None
            )
            .is_err()
        );
        assert!(
            parse_args(
                os_args(&[
                    "--theme",
                    "a.yaml",
                    "--theme-tokens-css",
                    "a.css",
                    "--theme-tokens-json",
                    "a.json",
                    "doc.md"
                ]),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn snapshot_update_reuses_fence_cache_when_prose_changes() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let file = env::temp_dir().join(format!("sorane-preview-cache-{unique}.md"));
        let _cleanup = Cleanup(&file);

        fs::write(&file, "# One\n\n```qr\nhttps://sorane.dev\n```\n").unwrap();
        let mut snapshot = Snapshot::new();
        let options = RenderOptions::default();
        snapshot.update(&file, &options, None);
        assert_eq!(snapshot.revision, 1);
        assert_eq!(snapshot.cache.misses(), 1);
        assert_eq!(snapshot.cache.hits(), 0);

        fs::write(
            &file,
            "# Two\n\nExtra prose line.\n\n```qr\nhttps://sorane.dev\n```\n",
        )
        .unwrap();
        snapshot.update(&file, &options, None);
        assert_eq!(snapshot.revision, 2);
        assert!(snapshot.cache.hits() >= 1);
        assert!(snapshot.json.contains("Two"));
    }

    #[test]
    fn snapshot_watches_include_dir_and_switches_views_in_memory() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!("sorane-preview-ss-{unique}"));
        let inc_dir = root.join("includes");
        fs::create_dir_all(&inc_dir).unwrap();
        let _cleanup = CleanupDir(&root);

        let main = root.join("main.md");
        let snippet = inc_dir.join("snippet.md");
        fs::write(&snippet, "Initial snippet.\n").unwrap();
        fs::write(
            &main,
            concat!(
                ":::only doc\nDoc edition.\n:::\n\n",
                ":::only slides\nSlides edition.\n:::\n\n",
                ":::internal-only\nInternal note.\n:::\n\n",
                "{{include:snippet.md}}\n",
            ),
        )
        .unwrap();

        let mut snapshot = Snapshot::new();
        let options = RenderOptions::default();
        snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, None);
        assert_eq!(snapshot.revision, 1);
        assert!(snapshot.available_targets.contains(&"doc".to_owned()));
        assert!(snapshot.available_targets.contains(&"slides".to_owned()));
        assert!(snapshot.json.contains("Initial snippet."));
        assert!(!snapshot.json.contains("Internal note."));

        // Non-watch view switch renders from cached source & includes even if disk changes/vanishes.
        let orig_main = fs::read_to_string(&main).unwrap();
        fs::remove_file(&main).unwrap();
        let (slides_json, slides_tag) = snapshot.render_for_view(
            &main,
            &options,
            None,
            &DocumentViewOverride {
                audience: Some(Audience::Internal),
                target: Some("slides".into()),
            },
        );
        assert_eq!(slides_tag, "\"1:internal:slides\"");
        assert!(slides_json.contains("Slides edition."));
        assert!(slides_json.contains("Internal note."));
        assert!(slides_json.contains("Initial snippet."));

        // Restore main.md with original content, then update only the included file under watch.
        fs::write(&main, orig_main).unwrap();
        snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, None);
        let prev_rev = snapshot.revision;
        fs::write(&snippet, "Updated snippet content that changed size.\n").unwrap();
        snapshot.update_with_includes(&main, Some((&inc_dir, true)), &options, None);
        assert!(snapshot.revision > prev_rev);
        assert!(snapshot.json.contains("Updated snippet content"));
    }

    #[test]
    fn build_page_html_injects_theme_chrome_and_preserves_header_selectors() {
        let unthemed = build_page_html(false, "abc123", None);
        assert!(unthemed.contains(r#"data-bg="auto" data-theme-dark="false""#));
        assert!(unthemed.contains(r#"class="bg-toggle""#));
        assert!(unthemed.contains("<b>soraneMark</b><span></span>"));
        assert!(unthemed.contains("</div><small></small></header>"));
        assert_eq!(unthemed.matches("<header>").count(), 1);

        let dark = Theme::from_yaml(include_str!("../../../assets/themes/dark.yaml")).unwrap();
        let themed = build_page_html(true, "def456", Some(&dark));
        assert!(themed.contains(r#"data-bg="auto" data-theme-dark="true""#));
        assert!(themed.contains("--preview-bg: #0f172a;"));
        assert!(themed.contains(&dark.stylesheet().class_name));
    }

    #[test]
    fn collect_available_targets_handles_multibyte_container_directives() {
        let options = RenderOptions::default();
        let targets = collect_available_targets(
            "# Title\n\n:::note 事項\n本文\n:::\n\n:::only doc,slides\nx\n:::\n",
            &options,
        );
        assert_eq!(targets, vec!["doc".to_owned(), "slides".to_owned()]);

        let dialects_targets = collect_available_targets(
            include_str!("../../../tests/fixtures/compatibility/dialects.md"),
            &options,
        );
        assert!(!dialects_targets.contains(&"事項".to_owned()));
    }

    #[test]
    fn etag_for_view_hashes_non_ascii_and_caps_view_cache() {
        let mut snap = Snapshot::new();
        snap.revision = 3;
        snap.cached_source = Some("# Hi\n".into());

        let clean = DocumentViewOverride {
            audience: Some(Audience::Internal),
            target: Some("slides".into()),
        };
        assert_eq!(snap.etag_for_view(&clean), "\"3:internal:slides\"");

        let hostile = DocumentViewOverride {
            audience: Some(Audience::External),
            target: Some("slides\"\r\nX-Inject: 1 日本語".into()),
        };
        let tag = snap.etag_for_view(&hostile);
        assert!(tag.starts_with("\"3:external:h-"), "{tag}");
        assert!(tiny_http::Header::from_bytes(&b"ETag"[..], tag.as_bytes()).is_ok());

        for i in 0..40 {
            let view = DocumentViewOverride {
                audience: None,
                target: Some(format!("target-{i}")),
            };
            snap.render_for_view(Path::new("doc.md"), &RenderOptions::default(), None, &view);
        }
        assert!(snap.view_cache.len() <= 32, "len={}", snap.view_cache.len());
    }

    struct Cleanup<'a>(&'a Path);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = fs::remove_file(self.0);
        }
    }

    struct CleanupDir<'a>(&'a Path);
    impl Drop for CleanupDir<'_> {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0);
        }
    }
}
