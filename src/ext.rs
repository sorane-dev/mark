// SPDX-License-Identifier: MIT OR Apache-2.0

//! Host extension hooks and deterministic fence caching.

use std::collections::{HashMap, VecDeque};

use crate::{FenceError, Theme, render_fence, render_fence_with_theme};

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
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, html);
    }
}

/// Compute a deterministic 128-bit FNV-1a cache key for a fence and optional theme.
pub fn fence_cache_key(source: &str, info: &str, theme: Option<&Theme>) -> String {
    let theme_fp = theme.map_or(0, Theme::fingerprint);
    hash_key_parts(theme_fp, None, info, source)
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
pub(crate) fn fence_cache_key_with_tokens(
    source: &str,
    info: &str,
    theme_tokens: Option<&str>,
) -> String {
    hash_key_parts(0, theme_tokens, info, source)
}

fn hash_key_parts(theme_fp: u64, theme_tokens: Option<&str>, info: &str, source: &str) -> String {
    const OFFSET_BASIS: u128 = 0x6c62272e07bb014262b821756295c58d;
    const PRIME: u128 = 0x0000000001000000000000000000013b;

    let mut hash = OFFSET_BASIS;
    let mut feed = |bytes: &[u8]| {
        for &byte in &(bytes.len() as u64).to_le_bytes() {
            hash = (hash ^ u128::from(byte)).wrapping_mul(PRIME);
        }
        for &byte in bytes {
            hash = (hash ^ u128::from(byte)).wrapping_mul(PRIME);
        }
    };

    feed(env!("CARGO_PKG_VERSION").as_bytes());
    feed(&theme_fp.to_le_bytes());
    if let Some(tokens) = theme_tokens {
        feed(b"tokens");
        feed(tokens.as_bytes());
    } else {
        feed(b"no-tokens");
    }
    feed(info.as_bytes());
    feed(source.as_bytes());
    format!("{hash:032x}")
}

/// Custom fence renderers and optional fence cache supplied by a host.
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{
///     FenceContext, MemoryFenceCache, RenderExtensions, RenderOptions, render_with_extensions,
/// };
///
/// let mut cache = MemoryFenceCache::new();
/// let mut ext = RenderExtensions::new()
///     .before_builtin(|ctx: &FenceContext<'_>| {
///         (ctx.language == "callout")
///             .then(|| Ok(format!("<aside>{}</aside>", ctx.source.trim())))
///     })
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

    pub(crate) fn resolve(
        &mut self,
        offset: usize,
        source: &str,
        info: &str,
        theme: Option<&Theme>,
    ) -> Option<Result<String, FenceError>> {
        let key = self
            .cache
            .as_ref()
            .map(|_| fence_cache_key(source, info, theme));
        if let (Some(cache), Some(key)) = (self.cache.as_deref_mut(), key.as_deref())
            && let Some(html) = cache.get(key)
        {
            return Some(Ok(html));
        }

        let language = info.split_whitespace().next().unwrap_or_default();
        let ctx = FenceContext {
            offset,
            language,
            info,
            source,
            theme,
        };

        let mut result = None;
        for renderer in &mut self.before_builtin {
            if let Some(output) = renderer.render_fence(&ctx) {
                result = Some(output);
                break;
            }
        }
        if result.is_none() {
            result = match theme {
                Some(theme) => render_fence_with_theme(source, info, theme),
                None => render_fence(source, info),
            };
        }
        if result.is_none() {
            for renderer in &mut self.after_builtin {
                if let Some(output) = renderer.render_fence(&ctx) {
                    result = Some(output);
                    break;
                }
            }
        }

        if let (Some(cache), Some(key), Some(Ok(html))) = (self.cache.as_deref_mut(), key, &result)
        {
            cache.insert(key, html.clone());
        }
        result
    }
}
