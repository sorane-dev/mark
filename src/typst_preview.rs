// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    env,
    fs::File,
    io::Read as _,
    sync::{Arc, Mutex},
};

use typst::{
    Library, LibraryExt, World,
    diag::{FileError, FileResult},
    foundations::{Bytes, Datetime, Duration},
    layout::Abs,
    syntax::{FileId, Source},
    text::{Font, FontBook},
    utils::LazyHash,
};
use typst_layout::PagedDocument;

use crate::fence::{DiagramImage, render_image, uint_attr};

struct Resources {
    library: LazyHash<Library>,
    book: LazyHash<FontBook>,
    fonts: Vec<Font>,
}

static RESOURCES: Mutex<Option<Arc<Resources>>> = Mutex::new(None);

fn resources() -> Result<Arc<Resources>, String> {
    let mut cache = RESOURCES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(loaded) = cache.as_ref() {
        return Ok(Arc::clone(loaded));
    }
    let loaded = Arc::new(Resources::load()?);
    *cache = Some(Arc::clone(&loaded));
    Ok(loaded)
}

impl Resources {
    fn load() -> Result<Self, String> {
        const MAX_FONT_BYTES: usize = 80 * 1024 * 1024;
        let mut fonts: Vec<_> = typst_assets::fonts()
            .flat_map(|data| Font::iter(Bytes::new(data)))
            .collect();
        if let Some(paths) = env::var_os("SORANE_TYPST_FONTS") {
            let mut total = 0;
            for path in env::split_paths(&paths) {
                let file = File::open(&path).map_err(|error| {
                    format!("cannot open Typst font {}: {error}", path.display())
                })?;
                if !file
                    .metadata()
                    .map_err(|error| error.to_string())?
                    .is_file()
                {
                    return Err("SORANE_TYPST_FONTS must list font files".into());
                }
                let remaining = MAX_FONT_BYTES.saturating_sub(total);
                let mut data = Vec::new();
                file.take((remaining + 1) as u64)
                    .read_to_end(&mut data)
                    .map_err(|error| error.to_string())?;
                total += data.len();
                if total > MAX_FONT_BYTES {
                    return Err("additional Typst fonts exceed 80 MiB".into());
                }
                let count = fonts.len();
                fonts.extend(Font::iter(Bytes::new(data)).take(129));
                if fonts.len() == count || fonts.len() > 128 {
                    return Err(format!(
                        "invalid Typst font or too many font faces: {}",
                        path.display()
                    ));
                }
            }
        }
        Ok(Self {
            library: LazyHash::new(Library::default()),
            book: LazyHash::new(FontBook::from_fonts(&fonts)),
            fonts,
        })
    }
}

struct FenceWorld<'a> {
    source: Source,
    resources: &'a Resources,
}

impl World for FenceWorld<'_> {
    fn library(&self) -> &LazyHash<Library> {
        &self.resources.library
    }
    fn book(&self) -> &LazyHash<FontBook> {
        &self.resources.book
    }
    fn main(&self) -> FileId {
        self.source.id()
    }
    fn source(&self, id: FileId) -> FileResult<Source> {
        if id == self.main() {
            return Ok(self.source.clone());
        }
        Err(FileError::AccessDenied)
    }
    fn file(&self, _: FileId) -> FileResult<Bytes> {
        Err(FileError::AccessDenied)
    }
    fn font(&self, index: usize) -> Option<Font> {
        self.resources.fonts.get(index).cloned()
    }
    fn today(&self, _: Option<Duration>) -> Option<Datetime> {
        None
    }
}

pub(crate) fn render(source: &str, attrs: &str) -> Result<String, String> {
    if source.trim().is_empty() {
        return Err("expected Typst document content".into());
    }
    let width = uint_attr(attrs, "width", 480, 120, 1200, || {
        "expected width in points from 120 to 1200".into()
    })?;
    let resources = resources()?;
    let content =
        format!("#set page(width: {width}pt, height: auto, margin: 16pt, fill: none)\n{source}");
    let world = FenceWorld {
        source: Source::detached(content),
        resources: &resources,
    };
    let document = typst::compile::<PagedDocument>(&world)
        .output
        .map_err(|errors| {
            errors.first().map_or_else(
                || "cannot compile Typst source".into(),
                |error| error.message.to_string(),
            )
        })?;
    let pages = document.pages();
    if pages.is_empty()
        || pages.len() > 4
        || pages.iter().any(|page| {
            let size = page.frame.size();
            !(1.0..=2400.0).contains(&size.x.to_pt()) || !(1.0..=2400.0).contains(&size.y.to_pt())
        })
    {
        return Err("expected up to four Typst pages of at most 2400 × 2400 pt".into());
    }
    let svg = typst_svg::svg_merged(&document, &typst_svg::SvgOptions::default(), Abs::pt(12.0));
    render_image(source, "typst", attrs, DiagramImage::Svg(svg))
}
