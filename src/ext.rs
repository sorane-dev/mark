// SPDX-License-Identifier: MIT OR Apache-2.0

//! Host extension hooks and deterministic fence caching.

use std::collections::{HashMap, VecDeque};

use crate::{
    FenceBlockDocument, FenceCapabilities, FenceError, FenceOutputKind, Theme, render_fence,
    render_fence_with_theme,
};

/// Metadata and payload passed to a custom [`FenceRenderer`].
#[derive(Debug, Clone, Copy)]
pub struct FenceContext<'a> {
    pub offset: usize,
    pub language: &'a str,
    pub info: &'a str,
    pub source: &'a str,
    pub theme: Option<&'a Theme>,
}

/// Custom renderer for fenced code blocks.
///
/// Returning `None` delegates to the next renderer (or leaves an unknown fence as
/// a code block). Returning `Some(Ok(html))` replaces the block with HTML, and
/// `Some(Err(err))` falls back to escaped code with an `InvalidFence` diagnostic.
pub trait FenceRenderer {
    /// Return a deterministic cache key fragment describing this renderer's configuration for
    /// `ctx`, or `None` to exclude its output from [`FenceCache`].
    ///
    /// Returning `Some(key)` opts into cross-call caching keyed by `(ctx, key)`. Callers should
    /// include a renderer-specific prefix (e.g. `"my-renderer-v1:..."`) and encode any
    /// configuration that can affect the rendered HTML. Returning `None` (the default for closures
    /// and unkeyed custom renderers) prevents stale cached HTML when extension configuration
    /// changes while reusing a shared [`FenceCache`].
    fn cache_key(&self, _ctx: &FenceContext<'_>) -> Option<String> {
        None
    }

    /// Declare unified capabilities for a fence info string handled by this renderer.
    fn capabilities(&self, _info: &str) -> Option<FenceCapabilities> {
        None
    }

    /// Directly render a fence into a structured [`FenceBlockDocument`] without HTML scraping.
    ///
    /// Returning `None` falls back to [`Self::render_fence`] converted via HTML block extraction.
    fn render_blocks(
        &mut self,
        _ctx: &FenceContext<'_>,
    ) -> Option<Result<FenceBlockDocument, FenceError>> {
        None
    }

    fn render_fence(&mut self, ctx: &FenceContext<'_>) -> Option<Result<String, FenceError>>;
}

impl<F> FenceRenderer for F
where
    F: FnMut(&FenceContext<'_>) -> Option<Result<String, FenceError>>,
{
    fn render_fence(&mut self, ctx: &FenceContext<'_>) -> Option<Result<String, FenceError>> {
        self(ctx)
    }
}

/// Cache of rendered fence HTML keyed by [`fence_cache_key`].
pub trait FenceCache {
    fn get(&mut self, key: &str) -> Option<String>;
    fn insert(&mut self, key: String, html: String);
}

impl<C> FenceCache for &mut C
where
    C: FenceCache + ?Sized,
{
    fn get(&mut self, key: &str) -> Option<String> {
        (**self).get(key)
    }

    fn insert(&mut self, key: String, html: String) {
        (**self).insert(key, html);
    }
}

/// Share a [`FenceCache`] across threads via [`std::sync::Mutex`], such as inside
/// [`std::thread::scope`] batch rendering.
impl<C> FenceCache for &std::sync::Mutex<C>
where
    C: FenceCache + ?Sized,
{
    fn get(&mut self, key: &str) -> Option<String> {
        self.lock().unwrap_or_else(|e| e.into_inner()).get(key)
    }

    fn insert(&mut self, key: String, html: String) {
        self.lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, html);
    }
}

/// In-memory deterministic cache for rendered fence HTML.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{MemoryFenceCache, RenderExtensions, RenderOptions, render_with_extensions};
///
/// let md = "```qr\nhttps://example.org\n```\n";
/// let mut cache = MemoryFenceCache::new();
/// {
///     let mut ext = RenderExtensions::new().with_cache(&mut cache);
///     let _ = render_with_extensions(md, &RenderOptions::default(), &mut ext)?;
/// }
/// {
///     let mut ext = RenderExtensions::new().with_cache(&mut cache);
///     let _ = render_with_extensions(md, &RenderOptions::default(), &mut ext)?;
/// }
/// assert_eq!(cache.misses(), 1);
/// assert_eq!(cache.hits(), 1);
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
#[derive(Debug, Clone, Default)]
pub struct MemoryFenceCache {
    entries: HashMap<String, String>,
    order: VecDeque<String>,
    max_entries: Option<usize>,
    hits: usize,
    misses: usize,
}

impl MemoryFenceCache {
    /// Create an unbounded in-memory fence cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Create an in-memory fence cache bounded by FIFO eviction at `max_entries`.
    pub fn with_max_entries(max_entries: usize) -> Self {
        Self {
            max_entries: Some(max_entries),
            ..Self::default()
        }
    }

    /// Number of cached fence entries currently stored.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no fence entries are cached.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Number of cache hits observed since creation or last [`Self::clear`].
    pub fn hits(&self) -> usize {
        self.hits
    }

    /// Number of cache misses observed since creation or last [`Self::clear`].
    pub fn misses(&self) -> usize {
        self.misses
    }

    /// Remove all cached entries and reset hit/miss counters.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.hits = 0;
        self.misses = 0;
    }
}

impl FenceCache for MemoryFenceCache {
    fn get(&mut self, key: &str) -> Option<String> {
        if let Some(html) = self.entries.get(key) {
            self.hits += 1;
            Some(html.clone())
        } else {
            self.misses += 1;
            None
        }
    }

    fn insert(&mut self, key: String, html: String) {
        if self.max_entries == Some(0) {
            return;
        }
        if let Some(existing) = self.entries.get_mut(&key) {
            *existing = html;
            return;
        }
        if let Some(limit) = self.max_entries {
            while self.entries.len() >= limit {
                let Some(evicted) = self.order.pop_front() else {
                    break;
                };
                self.entries.remove(&evicted);
            }
            self.order.push_back(key.clone());
        }
        self.entries.insert(key, html);
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod disk_cache {
    use std::{
        fs, io,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::FenceCache;

    const MAX_CACHE_ENTRY_BYTES: usize = 16 * 1024 * 1024;
    static WRITE_SEQ: AtomicU64 = AtomicU64::new(0);

    /// Persistent directory-backed cache for rendered fence HTML.
    ///
    /// Entries are sharded by key prefix into subdirectories under [`Self::dir`] and written
    /// atomically via temporary files and renames. Cache I/O errors are ignored on lookup and
    /// insert so rendering degrades gracefully when the cache directory is read-only or unavailable.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use sorane_mark::{DiskFenceCache, FenceCache};
    ///
    /// let unique = std::time::SystemTime::now()
    ///     .duration_since(std::time::UNIX_EPOCH)
    ///     .unwrap()
    ///     .as_nanos();
    /// let dir = std::env::temp_dir().join(format!("sorane-doc-disk-cache-{unique}"));
    /// let mut cache = DiskFenceCache::open(&dir)?;
    /// cache.insert("abc123".into(), "<div>ok</div>".into());
    /// assert_eq!(cache.get("abc123").as_deref(), Some("<div>ok</div>"));
    /// assert_eq!(cache.hits(), 1);
    /// let _ = std::fs::remove_dir_all(&dir);
    /// # Ok::<(), std::io::Error>(())
    /// ```
    #[derive(Debug, Clone)]
    pub struct DiskFenceCache {
        root: PathBuf,
        hits: usize,
        misses: usize,
    }

    impl DiskFenceCache {
        /// Open or create a persistent fence cache directory at `dir`.
        pub fn open(dir: impl AsRef<Path>) -> io::Result<Self> {
            let root = dir.as_ref().to_path_buf();
            fs::create_dir_all(&root)?;
            if !fs::metadata(&root)?.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "fence cache path is not a directory",
                ));
            }
            Ok(Self {
                root,
                hits: 0,
                misses: 0,
            })
        }

        /// Directory backing this fence cache.
        pub fn dir(&self) -> &Path {
            &self.root
        }

        /// Number of cache hits observed since opening or last [`Self::clear`].
        pub fn hits(&self) -> usize {
            self.hits
        }

        /// Number of cache misses observed since opening or last [`Self::clear`].
        pub fn misses(&self) -> usize {
            self.misses
        }

        /// Remove cached `.html` entries under shard subdirectories and reset hit/miss counters.
        pub fn clear(&mut self) -> io::Result<()> {
            for entry in fs::read_dir(&self.root)? {
                let entry = entry?;
                let file_type = entry.file_type()?;
                if !file_type.is_dir() {
                    continue;
                }
                let name = entry.file_name();
                let Some(name_str) = name.to_str() else {
                    continue;
                };
                if !is_shard_dir_name(name_str) {
                    continue;
                }
                let shard_dir = entry.path();
                for inner in fs::read_dir(&shard_dir)? {
                    let inner = inner?;
                    if inner.file_type()?.is_file()
                        && inner
                            .path()
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| ext == "html" || ext == "tmp")
                    {
                        let _ = fs::remove_file(inner.path());
                    }
                }
                let _ = fs::remove_dir(&shard_dir);
            }
            self.hits = 0;
            self.misses = 0;
            Ok(())
        }
    }

    impl FenceCache for DiskFenceCache {
        fn get(&mut self, key: &str) -> Option<String> {
            use std::io::Read as _;

            if !is_safe_cache_key(key) {
                self.misses += 1;
                return None;
            }
            let (dir, path) = cache_entry_paths(&self.root, key);
            if fs::symlink_metadata(&self.root)
                .map(|meta| meta.file_type().is_symlink() || !meta.is_dir())
                .unwrap_or(true)
                || fs::symlink_metadata(&dir)
                    .map(|meta| meta.file_type().is_symlink() || !meta.is_dir())
                    .unwrap_or(true)
            {
                self.misses += 1;
                return None;
            }
            if let Ok(meta) = fs::symlink_metadata(&path)
                && !meta.file_type().is_symlink()
                && meta.is_file()
                && meta.len() <= MAX_CACHE_ENTRY_BYTES as u64
                && let Ok(file) = fs::File::open(&path)
                && let Ok(file_meta) = file.metadata()
                && file_meta.is_file()
                && file_meta.len() <= MAX_CACHE_ENTRY_BYTES as u64
            {
                let mut buf = Vec::with_capacity(file_meta.len() as usize);
                if file
                    .take(MAX_CACHE_ENTRY_BYTES as u64 + 1)
                    .read_to_end(&mut buf)
                    .is_ok()
                    && buf.len() <= MAX_CACHE_ENTRY_BYTES
                    && let Ok(html) = String::from_utf8(buf)
                {
                    self.hits += 1;
                    return Some(html);
                }
            }
            self.misses += 1;
            None
        }

        fn insert(&mut self, key: String, html: String) {
            use std::io::Write as _;

            if !is_safe_cache_key(&key) || html.len() > MAX_CACHE_ENTRY_BYTES {
                return;
            }
            if fs::symlink_metadata(&self.root)
                .is_ok_and(|meta| meta.file_type().is_symlink() || !meta.is_dir())
            {
                return;
            }
            let (dir, dest) = cache_entry_paths(&self.root, &key);
            if fs::create_dir_all(&dir).is_err() {
                return;
            }
            if fs::symlink_metadata(&dir)
                .map(|meta| meta.file_type().is_symlink() || !meta.is_dir())
                .unwrap_or(true)
                || fs::symlink_metadata(&dest).is_ok_and(|meta| meta.file_type().is_symlink())
            {
                return;
            }
            let seq = WRITE_SEQ.fetch_add(1, Ordering::Relaxed);
            let tmp = dir.join(format!("{key}.{}.{seq}.tmp", std::process::id()));
            let written = (|| -> std::io::Result<()> {
                let mut file = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&tmp)?;
                file.write_all(html.as_bytes())?;
                file.flush()?;
                Ok(())
            })();
            if written.is_ok() {
                if fs::rename(&tmp, &dest).is_err() {
                    let _ = fs::remove_file(&tmp);
                }
            } else {
                let _ = fs::remove_file(&tmp);
            }
        }
    }

    fn is_safe_cache_key(key: &str) -> bool {
        !key.is_empty()
            && key.len() <= 128
            && key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    }

    fn is_shard_dir_name(name: &str) -> bool {
        name == "_"
            || (name.len() == 2
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
    }

    fn cache_entry_paths(root: &Path, key: &str) -> (PathBuf, PathBuf) {
        let shard = if key.len() >= 2 { &key[..2] } else { "_" };
        let dir = root.join(shard);
        let file = dir.join(format!("{key}.html"));
        (dir, file)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use disk_cache::DiskFenceCache;

/// Compute a deterministic 128-bit SHA-256 cache key for a fence and optional theme.
pub fn fence_cache_key(source: &str, info: &str, theme: Option<&Theme>) -> String {
    let theme_fp = theme.map_or(0, Theme::fingerprint);
    hash_key_parts(theme_fp, None, None, info, source)
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub(crate) fn fence_cache_key_with_tokens(
    source: &str,
    info: &str,
    theme_tokens: Option<&str>,
) -> String {
    hash_key_parts(0, theme_tokens, None, info, source)
}

fn active_feature_mask() -> u32 {
    let mut mask = 0u32;
    let flags = [
        cfg!(feature = "diagrams"),
        cfg!(feature = "maps"),
        cfg!(feature = "plantuml"),
        cfg!(feature = "specifications"),
        cfg!(feature = "browser-mockups"),
        cfg!(feature = "calendars"),
        cfg!(feature = "canvases"),
        cfg!(feature = "rdf"),
        cfg!(feature = "terminals"),
        cfg!(feature = "references"),
        cfg!(feature = "grammars"),
        cfg!(feature = "legacy-word-bibliography"),
        cfg!(feature = "typst-preview"),
        cfg!(feature = "wasm"),
        cfg!(feature = "wasm-fences"),
    ];
    for (idx, enabled) in flags.into_iter().enumerate() {
        if enabled {
            mask |= 1u32 << idx;
        }
    }
    mask
}

fn hash_key_parts(
    theme_fp: u64,
    theme_tokens: Option<&str>,
    ext_tag: Option<(&str, &str)>,
    info: &str,
    source: &str,
) -> String {
    use std::fmt::Write as _;

    let mut hasher = crate::util::Sha256::new();
    let mut feed = |bytes: &[u8]| {
        hasher.update(&(bytes.len() as u64).to_le_bytes());
        hasher.update(bytes);
    };

    feed(b"sorane-mark-fence-v1");
    feed(env!("CARGO_PKG_VERSION").as_bytes());
    feed(&active_feature_mask().to_le_bytes());
    feed(&theme_fp.to_le_bytes());
    if let Some(tokens) = theme_tokens {
        feed(b"tokens");
        feed(tokens.as_bytes());
    } else {
        feed(b"no-tokens");
    }
    if let Some((stage, renderer_key)) = ext_tag {
        feed(b"custom");
        feed(stage.as_bytes());
        feed(renderer_key.as_bytes());
    } else {
        feed(b"builtin");
    }
    feed(info.as_bytes());
    feed(source.as_bytes());

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}

/// Custom fence renderers and optional fence cache supplied by a host.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{
///     FenceContext, FenceError, FenceRenderer, MemoryFenceCache, RenderExtensions, RenderOptions,
///     render_with_extensions,
/// };
///
/// struct CalloutRenderer;
///
/// impl FenceRenderer for CalloutRenderer {
///     fn cache_key(&self, ctx: &FenceContext<'_>) -> Option<String> {
///         (ctx.language == "callout").then(|| "callout-v1".into())
///     }
///
///     fn render_fence(&mut self, ctx: &FenceContext<'_>) -> Option<Result<String, FenceError>> {
///         (ctx.language == "callout")
///             .then(|| Ok(format!("<aside>{}</aside>", ctx.source.trim())))
///     }
/// }
///
/// let mut cache = MemoryFenceCache::new();
/// let mut ext = RenderExtensions::new()
///     .before_builtin(CalloutRenderer)
///     .with_cache(&mut cache);
/// let doc = render_with_extensions("```callout\nNote\n```\n", &RenderOptions::default(), &mut ext)?;
/// assert!(doc.html.contains("<aside>Note</aside>"));
/// drop(ext);
/// assert_eq!(cache.misses(), 1);
/// # Ok::<(), sorane_mark::MetadataError>(())
/// ```
#[derive(Default)]
pub struct RenderExtensions<'a> {
    before_builtin: Vec<Box<dyn FenceRenderer + 'a>>,
    after_builtin: Vec<Box<dyn FenceRenderer + 'a>>,
    cache: Option<&'a mut dyn FenceCache>,
}

impl<'a> RenderExtensions<'a> {
    /// Create an empty set of extensions.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a custom renderer checked before built-in fence renderers.
    pub fn before_builtin(mut self, renderer: impl FenceRenderer + 'a) -> Self {
        self.before_builtin.push(Box::new(renderer));
        self
    }

    /// Register a custom renderer checked after built-in fence renderers.
    pub fn after_builtin(mut self, renderer: impl FenceRenderer + 'a) -> Self {
        self.after_builtin.push(Box::new(renderer));
        self
    }

    /// Attach a fence-level HTML cache.
    pub fn with_cache(mut self, cache: &'a mut dyn FenceCache) -> Self {
        self.cache = Some(cache);
        self
    }

    pub(crate) fn has_custom_renderers(&self) -> bool {
        !self.before_builtin.is_empty() || !self.after_builtin.is_empty()
    }

    /// Resolve unified [`FenceCapabilities`] across `before_builtin` extensions, built-in
    /// fences, and `after_builtin` extensions.
    pub fn fence_capabilities(&self, info: &str) -> Option<FenceCapabilities> {
        for renderer in &self.before_builtin {
            if let Some(caps) = renderer.capabilities(info) {
                return Some(caps);
            }
        }
        if let Some(caps) = crate::fence_capabilities(info) {
            return Some(caps);
        }
        for renderer in &self.after_builtin {
            if let Some(caps) = renderer.capabilities(info) {
                return Some(caps);
            }
        }
        None
    }

    /// Render a fence into a structured [`FenceBlockDocument`] across `before_builtin`
    /// extensions, built-in fences, and `after_builtin` extensions.
    ///
    /// For custom renderers, [`FenceRenderer::render_blocks`] is preferred; returning `None`
    /// falls back to [`FenceRenderer::render_fence`] converted via HTML block extraction.
    pub fn render_fence_blocks(
        &mut self,
        source: &str,
        info: &str,
        theme: Option<&Theme>,
    ) -> Option<Result<FenceBlockDocument, FenceError>> {
        let language = info.split_whitespace().next().unwrap_or_default();
        let ctx = FenceContext {
            offset: 0,
            language,
            info,
            source,
            theme,
        };
        if let Some(doc) = resolve_custom_blocks_stage(&mut self.before_builtin, &ctx) {
            return Some(doc);
        }
        if let Some(doc) = crate::fence_blocks::render_fence_blocks_inner(source, info, theme) {
            return Some(doc);
        }
        resolve_custom_blocks_stage(&mut self.after_builtin, &ctx)
    }

    pub(crate) fn resolve(
        &mut self,
        offset: usize,
        source: &str,
        info: &str,
        theme: Option<&Theme>,
    ) -> Option<Result<String, FenceError>> {
        let is_builtin = crate::fence::is_builtin_fence(info);
        if !self.has_custom_renderers() && !is_builtin {
            return None;
        }

        let language = info.split_whitespace().next().unwrap_or_default();
        let ctx = FenceContext {
            offset,
            language,
            info,
            source,
            theme,
        };
        let theme_fp = theme.map_or(0, Theme::fingerprint);

        if let Some(output) = resolve_custom_stage(
            &mut self.before_builtin,
            "before",
            &ctx,
            theme_fp,
            &mut self.cache,
        ) {
            return Some(output);
        }

        if is_builtin {
            let key = self
                .cache
                .as_ref()
                .map(|_| hash_key_parts(theme_fp, None, None, info, source));
            if let (Some(cache), Some(key)) = (self.cache.as_deref_mut(), key.as_deref())
                && let Some(html) = cache.get(key)
            {
                return Some(Ok(html));
            }
            let result = match theme {
                Some(theme) => render_fence_with_theme(source, info, theme),
                None => render_fence(source, info),
            };
            if let (Some(cache), Some(key), Some(Ok(html))) =
                (self.cache.as_deref_mut(), key, &result)
            {
                cache.insert(key, html.clone());
            }
            if let Some(output) = result {
                return Some(output);
            }
        }

        resolve_custom_stage(
            &mut self.after_builtin,
            "after",
            &ctx,
            theme_fp,
            &mut self.cache,
        )
    }
}

fn resolve_custom_stage(
    renderers: &mut [Box<dyn FenceRenderer + '_>],
    stage: &str,
    ctx: &FenceContext<'_>,
    theme_fp: u64,
    cache: &mut Option<&mut dyn FenceCache>,
) -> Option<Result<String, FenceError>> {
    for renderer in renderers {
        let key = cache
            .as_ref()
            .and_then(|_| renderer.cache_key(ctx))
            .map(|rk| {
                hash_key_parts(
                    theme_fp,
                    None,
                    Some((stage, rk.as_str())),
                    ctx.info,
                    ctx.source,
                )
            });
        if let (Some(cache), Some(key)) = (cache.as_deref_mut(), key.as_deref())
            && let Some(html) = cache.get(key)
        {
            return Some(Ok(html));
        }
        if let Some(output) = renderer.render_fence(ctx) {
            if let (Some(cache), Some(key), Ok(html)) = (cache.as_deref_mut(), key, &output) {
                cache.insert(key, html.clone());
            }
            return Some(output);
        }
    }
    None
}

fn resolve_custom_blocks_stage(
    renderers: &mut [Box<dyn FenceRenderer + '_>],
    ctx: &FenceContext<'_>,
) -> Option<Result<FenceBlockDocument, FenceError>> {
    for renderer in renderers {
        if let Some(doc) = renderer.render_blocks(ctx) {
            return Some(doc);
        }
        if let Some(res) = renderer.render_fence(ctx) {
            let caps = renderer.capabilities(ctx.info);
            return Some(res.map(|html| {
                FenceBlockDocument {
                    canonical: caps
                        .as_ref()
                        .map_or_else(|| ctx.language.to_owned(), |c| c.canonical.to_string()),
                    output_kind: caps
                        .as_ref()
                        .map_or(FenceOutputKind::StructuredBlocks, |c| c.output_kind),
                    blocks: crate::fence_blocks::html_to_blocks(&html),
                }
            }));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{FenceCache, MemoryFenceCache};

    #[test]
    fn unbounded_memory_fence_cache_omits_eviction_queue() {
        let mut unbounded = MemoryFenceCache::new();
        unbounded.insert("k1".into(), "v1".into());
        unbounded.insert("k2".into(), "v2".into());
        assert_eq!(unbounded.len(), 2);
        assert!(unbounded.order.is_empty());

        let mut bounded = MemoryFenceCache::with_max_entries(2);
        bounded.insert("k1".into(), "v1".into());
        assert_eq!(bounded.order.len(), 1);
    }
}
