// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{error::Error, fmt};

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::PreviewFormat;
use crate::inline::escape;

mod attrs;
#[cfg(feature = "diagrams")]
mod diagrams;
mod link;
#[cfg(any(feature = "diagrams", feature = "plantuml"))]
mod mermaid;
#[cfg(feature = "plantuml")]
mod plantuml;
mod qr;
mod registry;
mod svg;

#[cfg(feature = "diagrams")]
pub(crate) use attrs::optional_uint_attr;
pub(crate) use attrs::{attribute, nonempty_attr, uint_attr};
#[cfg(any(
    feature = "diagrams",
    feature = "specifications",
    feature = "rdf",
    feature = "canvases"
))]
#[allow(unused_imports)]
pub(crate) use attrs::{table, table_with_ids};
use link::render_link;
use qr::qr;
#[cfg(not(feature = "lsp"))]
pub(crate) use registry::default_alt_text;
pub use registry::{
    FenceCapabilities, FenceDocumentMode, FenceOutputKind, fence_capabilities,
    is_registered_fence_language,
};
#[cfg(feature = "lsp")]
pub use registry::{FenceSpec, default_alt_text, fence_specs, lookup_fence_spec};
use registry::{FenceTarget, InputLimit};
#[cfg(feature = "specifications")]
pub(crate) use registry::{catalog_title, is_registered as is_registered_fence};
#[cfg(feature = "browser-mockups")]
pub(crate) use svg::has_external_css_url;
pub(crate) use svg::{parse_xml, validate_svg};
use svg::{svg_bytes, validate_user_svg};

const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_SOURCE_LINES: usize = 800;
const MAX_IMAGE_BYTES: usize = 1024 * 1024;

pub(crate) enum DiagramImage {
    Svg(String),
    ValidatedSvg(String),
    #[cfg(feature = "browser-mockups")]
    Png(Vec<u8>),
}

/// A recognized fence could not be rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenceError {
    pub language: String,
    pub message: String,
}

impl fmt::Display for FenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} fence: {}", self.language, self.message)
    }
}

impl Error for FenceError {}

macro_rules! define_fence_modules {
    ($(($variant:ident, $name:literal, $unavailable:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub(crate) enum FenceModule {
            $($variant,)+
        }

        impl FenceModule {
            pub(crate) fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            #[allow(dead_code)]
            fn unavailable(self) -> String {
                match self {
                    $(Self::$variant => $unavailable,)+
                }
                .into()
            }

            pub(crate) fn is_enabled(self) -> bool {
                match self {
                    Self::Diagrams => cfg!(feature = "diagrams"),
                    Self::Maps => cfg!(feature = "maps"),
                    Self::Plantuml => cfg!(feature = "plantuml"),
                    Self::Specifications => cfg!(feature = "specifications"),
                    Self::BrowserMockups => cfg!(feature = "browser-mockups"),
                    Self::Calendars => cfg!(feature = "calendars"),
                    Self::Canvases => cfg!(feature = "canvases"),
                    Self::Rdf => cfg!(feature = "rdf"),
                    Self::Terminals => cfg!(feature = "terminals"),
                    Self::References => cfg!(feature = "references"),
                    Self::Grammars => cfg!(feature = "grammars"),
                }
            }
        }
    };
}

define_fence_modules!(
    (
        Diagrams,
        "diagrams",
        "diagram previews require the diagrams feature"
    ),
    (Maps, "maps", "map previews require the maps feature"),
    (
        Plantuml,
        "plantuml",
        "PlantUML previews require the plantuml feature"
    ),
    (
        Specifications,
        "specifications",
        "specification previews require the specifications feature"
    ),
    (
        BrowserMockups,
        "browser-mockups",
        "browser previews require the browser-mockups feature"
    ),
    (
        Calendars,
        "calendars",
        "iCalendar previews require the calendars feature"
    ),
    (
        Canvases,
        "canvases",
        "JSON Canvas previews require the canvases feature"
    ),
    (Rdf, "rdf", "RDF previews require the rdf feature"),
    (
        Terminals,
        "terminals",
        "terminal previews require the terminals feature"
    ),
    (
        References,
        "references",
        "bibliography previews require the references feature"
    ),
    (
        Grammars,
        "grammars",
        "ABNF previews require the grammars feature"
    ),
);

impl FenceModule {
    #[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
    pub(crate) fn for_info(info: &str) -> Option<Self> {
        let (language, attrs) = fence_info(info)?;
        Self::for_parts(language, attrs)
    }

    #[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
    pub(crate) fn for_parts(language: &str, attrs: &str) -> Option<Self> {
        registry::resolve(language, attrs).and_then(registry::ResolvedFence::module)
    }
}

/// A rendered SVG diagram or chart extracted from a fenced block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenceSvg {
    pub svg: String,
    pub alt: String,
    pub caption: Option<String>,
}

/// Render a recognized diagram, map, canvas, grammar, QR, or SVG fence directly to raw SVG.
/// Returns `None` for languages or layouts that do not produce a single SVG image.
pub fn render_fence_svg(source: &str, info: &str) -> Option<Result<FenceSvg, FenceError>> {
    render_fence_svg_with_options(source, info, None)
}

/// Render a recognized SVG fence using the selected document theme where supported.
pub fn render_fence_svg_with_theme(
    source: &str,
    info: &str,
    theme: &crate::Theme,
) -> Option<Result<FenceSvg, FenceError>> {
    render_fence_svg_with_options(source, info, Some(theme))
}

fn render_fence_svg_with_options(
    source: &str,
    info: &str,
    _theme: Option<&crate::Theme>,
) -> Option<Result<FenceSvg, FenceError>> {
    let (language, attrs) = fence_info(info)?;
    let resolved = registry::resolve(language, attrs)?;
    if !resolved.is_enabled() || !resolved.produces_svg(attrs) {
        return None;
    }
    let source_stripped = source.strip_prefix('\u{feff}').unwrap_or(source);
    if let Err(message) = validate_input(source_stripped, attrs, resolved.input_limit()) {
        return Some(Err(FenceError {
            language: language.into(),
            message,
        }));
    }
    let svg_result = match resolved.target {
        #[cfg(feature = "diagrams")]
        FenceTarget::Module(FenceModule::Diagrams) => {
            diagrams::render_svg(source_stripped, language, attrs, _theme)?
        }
        #[cfg(feature = "plantuml")]
        FenceTarget::Module(FenceModule::Plantuml) => plantuml::render_svg(source_stripped, _theme),
        #[cfg(feature = "maps")]
        FenceTarget::Module(FenceModule::Maps) if language == "gpx" => {
            crate::map::gpx_preview::render_svg_only(source_stripped, attrs, _theme)
        }
        #[cfg(feature = "maps")]
        FenceTarget::Module(FenceModule::Maps) => {
            crate::map::render(source_stripped, language == "topojson", attrs, _theme)
        }
        #[cfg(feature = "canvases")]
        FenceTarget::Module(FenceModule::Canvases) => {
            match crate::canvas::render_svg_only(source_stripped, attrs, _theme) {
                Ok(Some(svg)) => Ok(svg),
                Ok(None) => return None,
                Err(error) => Err(error),
            }
        }
        #[cfg(feature = "grammars")]
        FenceTarget::Module(FenceModule::Grammars) => {
            match crate::grammar::render_svg_only(source_stripped, language, attrs, _theme) {
                Ok(Some(svg)) => Ok(svg),
                Ok(None) => return None,
                Err(error) => Err(error),
            }
        }
        #[cfg(feature = "specifications")]
        FenceTarget::Module(FenceModule::Specifications) => {
            match crate::spec::render_svg_only(language, source_stripped, attrs, _theme) {
                Ok(Some(svg)) => Ok(svg),
                Ok(None) => return None,
                Err(error) => Err(error),
            }
        }
        FenceTarget::Core => match language {
            "qr" | "qrcode" => qr(source_stripped, attrs),
            "svg" => validate_user_svg(source_stripped).map(|()| source_stripped.to_owned()),
            _ => return None,
        },
        #[allow(unreachable_patterns)]
        _ => return None,
    };
    let alt_lang = if language == "gpx" && attribute(attrs, "view").as_deref() == Some("profile") {
        "gpx-profile"
    } else {
        language
    };
    Some(
        svg_result
            .and_then(|svg| {
                if language != "svg" {
                    validate_svg(&svg).map_err(str::to_owned)?;
                }
                Ok(FenceSvg {
                    svg,
                    alt: alt_text(source_stripped, alt_lang, attrs),
                    caption: caption_text(alt_lang, attrs),
                })
            })
            .map_err(|message| FenceError {
                language: language.into(),
                message,
            }),
    )
}

/// Render a recognized diagram or specification fence as a safe HTML fragment.
/// Returns `None` for a language without a renderer.
pub fn render_fence(source: &str, info: &str) -> Option<Result<String, FenceError>> {
    render_fence_with_options(source, info, None)
}

/// Render a fence using the selected document theme where supported.
pub fn render_fence_with_theme(
    source: &str,
    info: &str,
    theme: &crate::Theme,
) -> Option<Result<String, FenceError>> {
    render_fence_with_options(source, info, Some(theme))
}

pub(crate) fn structured_preview_format(info: &str) -> Option<PreviewFormat> {
    let (language, attrs) = fence_info(info)?;
    registry::resolve(language, attrs).and_then(registry::ResolvedFence::structured_preview_format)
}

pub(crate) fn is_builtin_fence(info: &str) -> bool {
    fence_info(info).is_some_and(|(language, attrs)| registry::resolve(language, attrs).is_some())
}

pub(crate) fn is_builtin_theme_sensitive(info: &str) -> bool {
    fence_info(info)
        .and_then(|(language, attrs)| registry::resolve(language, attrs).map(|r| (r, attrs)))
        .is_some_and(|(resolved, attrs)| resolved.is_theme_sensitive(attrs))
}

fn render_fence_with_options(
    source: &str,
    info: &str,
    theme: Option<&crate::Theme>,
) -> Option<Result<String, FenceError>> {
    let (language, attrs) = fence_info(info)?;
    let resolved = registry::resolve(language, attrs)?;
    let limit = resolved.input_limit();
    match resolved.target {
        FenceTarget::Module(module) => {
            Some(render_module(module, limit, source, language, attrs, theme))
        }
        FenceTarget::Core | FenceTarget::StructuredPreview(_) => {
            Some(render_checked(source, language, attrs, limit, |source| {
                render_core(
                    source,
                    language,
                    attrs,
                    resolved.structured_preview_format(),
                )
            }))
        }
    }
}

#[cfg(all(feature = "wasm-fences", not(feature = "wasm"), target_arch = "wasm32"))]
pub(crate) fn render_module_fence(
    source: &str,
    info: &str,
    theme: Option<&crate::Theme>,
) -> Option<Result<String, FenceError>> {
    let (language, attrs) = fence_info(info)?;
    let resolved = registry::resolve(language, attrs)?;
    let module = resolved.module()?;
    Some(render_module(
        module,
        resolved.input_limit(),
        source,
        language,
        attrs,
        theme,
    ))
}

pub(crate) fn fence_info(info: &str) -> Option<(&str, &str)> {
    let info = info.trim();
    let language = info.split_whitespace().next()?;
    Some((language, info[language.len()..].trim()))
}

#[derive(Clone, Copy)]
pub(crate) struct ResolvedSpecFence {
    pub(crate) canonical: &'static str,
    pub(crate) is_core: bool,
    pub(crate) is_specifications: bool,
}

pub(crate) fn resolve_spec_fence(info: &str) -> Option<(ResolvedSpecFence, &str)> {
    let (language, attrs) = fence_info(info)?;
    let resolved = registry::resolve(language, attrs)?;
    let (is_core, is_specifications) = match resolved.target {
        FenceTarget::Core => (true, false),
        FenceTarget::Module(FenceModule::Specifications) => (false, true),
        FenceTarget::Module(_) | FenceTarget::StructuredPreview(_) => (false, false),
    };
    Some((
        ResolvedSpecFence {
            canonical: resolved.entry.canonical,
            is_core,
            is_specifications,
        },
        attrs,
    ))
}

fn render_module(
    module: FenceModule,
    limit: InputLimit,
    source: &str,
    language: &str,
    attrs: &str,
    _theme: Option<&crate::Theme>,
) -> Result<String, FenceError> {
    render_checked(source, language, attrs, limit, |_source| match module {
        #[cfg(feature = "diagrams")]
        FenceModule::Diagrams => diagrams::render(_source, language, attrs, _theme),
        #[cfg(feature = "plantuml")]
        FenceModule::Plantuml => plantuml::render(_source, language, attrs, _theme),
        #[cfg(feature = "maps")]
        FenceModule::Maps if language == "gpx" => {
            crate::map::gpx_preview::render(_source, attrs, _theme)
        }
        #[cfg(feature = "maps")]
        FenceModule::Maps => crate::map::render(_source, language == "topojson", attrs, _theme)
            .and_then(|svg| {
                let mut html = render_image(_source, language, attrs, DiagramImage::Svg(svg))?;
                crate::disclosure::maybe_append_source(&mut html, _source, language, attrs)?;
                Ok(html)
            }),
        #[cfg(feature = "browser-mockups")]
        FenceModule::BrowserMockups => crate::browser::render(_source, attrs, _theme)
            .and_then(|image| render_image(_source, language, attrs, image)),
        #[cfg(feature = "specifications")]
        FenceModule::Specifications => crate::spec::render(language, _source, attrs, _theme),
        #[cfg(feature = "calendars")]
        FenceModule::Calendars => crate::calendar::render(_source, attrs),
        #[cfg(feature = "canvases")]
        FenceModule::Canvases => crate::canvas::render(_source, attrs, _theme),
        #[cfg(feature = "rdf")]
        FenceModule::Rdf => crate::rdf::render(_source, language, attrs),
        #[cfg(feature = "terminals")]
        FenceModule::Terminals => crate::terminal::render(_source, language, attrs),
        #[cfg(feature = "references")]
        FenceModule::References => crate::academic::render(_source, language, attrs),
        #[cfg(feature = "grammars")]
        FenceModule::Grammars => crate::grammar::render(_source, language, attrs, _theme),
        #[allow(unreachable_patterns)]
        module => Err(module.unavailable()),
    })
}

fn render_checked(
    source: &str,
    language: &str,
    attrs: &str,
    limit: InputLimit,
    render: impl FnOnce(&str) -> Result<String, String>,
) -> Result<String, FenceError> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    validate_input(source, attrs, limit)
        .and_then(|()| render(source))
        .and_then(|html| {
            if html.len() <= 2 * MAX_IMAGE_BYTES {
                Ok(html)
            } else {
                Err("fence output exceeds 2 MiB".into())
            }
        })
        .map_err(|message| FenceError {
            language: language.into(),
            message,
        })
}

pub(crate) fn validate_default_input(source: &str, attrs: &str) -> Result<(), String> {
    validate_input(source, attrs, InputLimit::Default)
}

fn validate_input(source: &str, attrs: &str, limit: InputLimit) -> Result<(), String> {
    let bounds = match limit {
        InputLimit::Map => Some((2 * 1024 * 1024, None, "map source exceeds 2 MiB")),
        InputLimit::CycloneDx => Some((
            256 * 1024,
            Some(6_000),
            "CycloneDX source exceeds 256 KiB or 6000 lines",
        )),
        InputLimit::LargeSpec => Some((
            256 * 1024,
            Some(6_000),
            "specification source exceeds 256 KiB or 6000 lines",
        )),
        InputLimit::Default => Some((
            MAX_SOURCE_BYTES,
            Some(MAX_SOURCE_LINES),
            "source exceeds 64 KiB or 800 lines",
        )),
        InputLimit::StructuredPreview => None,
    };
    if let Some((bytes, lines, message)) = bounds
        && (source.len() > bytes || lines.is_some_and(|lines| source.lines().nth(lines).is_some()))
    {
        return Err(message.into());
    }
    if attribute(attrs, "src").is_some() {
        return Err("put the source in the fence body".into());
    }
    Ok(())
}

fn render_core(
    source: &str,
    language: &str,
    attrs: &str,
    format: Option<PreviewFormat>,
) -> Result<String, String> {
    if let Some(format) = format {
        return crate::preview::preview_fence(source, format, attrs)
            .map_err(|error| error.to_string());
    }
    match language {
        "prompt" => {
            let title = nonempty_attr(attrs, "title");
            Ok(format!(
                "<figure class=\"prompt-preview\"><figcaption>{}</figcaption><pre><code>{}</code></pre></figure>\n",
                escape(title.as_deref().unwrap_or("Prompt")),
                escape(source),
            ))
        }
        #[cfg(not(feature = "legacy-word-bibliography"))]
        crate::bibliography::LEGACY => {
            Err("Word bibliography import requires the legacy-word-bibliography feature".into())
        }
        #[cfg(feature = "legacy-word-bibliography")]
        crate::bibliography::LEGACY => crate::bibliography::read_legacy(source)
            .map(|entries| crate::bibliography::list_html(&entries, false))
            .ok_or_else(|| "invalid Word bibliography".into()),
        "link" | "url" => render_link(source, attrs),
        "qr" | "qrcode" => {
            let svg = qr(source, attrs)?;
            let mut html = render_image(source, language, attrs, DiagramImage::Svg(svg))?;
            crate::disclosure::maybe_append_source(&mut html, source, language, attrs)?;
            Ok(html)
        }
        "svg" => {
            validate_user_svg(source)?;
            let mut html = render_image(
                source,
                language,
                attrs,
                DiagramImage::ValidatedSvg(source.to_owned()),
            )?;
            crate::disclosure::maybe_append_source(&mut html, source, language, attrs)?;
            Ok(html)
        }
        "diff" | "patch" => crate::patch::render(source, attrs),
        "vtt" | "webvtt" | "srt" => crate::transcript::render(source, language != "srt", attrs),
        "policy" | "policy-list" => crate::analysis::policy::render_policy_html(source, attrs),
        "policy-refs" => crate::analysis::policy::render_policy_refs_html(
            source,
            attrs,
            &std::collections::BTreeMap::new(),
        ),
        "sheet" | "overview-sheet" | "policy-sheet" => crate::sheet::render_sheet_html(source),
        "era-timeline" | "policy-timeline" => crate::visuals::render_era_timeline_html(source),
        "annotated-image" | "callout-image" => crate::visuals::render_annotated_image_html(source),
        #[cfg(all(feature = "typst-preview", not(target_arch = "wasm32")))]
        "typst" => crate::typst_preview::render(source, attrs),
        #[cfg(not(all(feature = "typst-preview", not(target_arch = "wasm32"))))]
        "typst" => {
            Err("Typst previews require a native build with the typst-preview feature".into())
        }
        _ => unreachable!("unknown core fence"),
    }
}

pub(crate) fn explicit_alt_text(source: &str, language: &str, attrs: &str) -> Option<String> {
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    nonempty_attr(attrs, "alt").or_else(|| {
        (language == "mermaid").then(|| {
            source.lines().find_map(|line| {
                line.trim()
                    .strip_prefix("%%")?
                    .trim_start()
                    .strip_prefix("alt:")
                    .map(str::trim)
                    .filter(|label| !label.is_empty())
                    .map(str::to_owned)
            })
        })?
    })
}

pub(crate) fn is_renderer_enabled(info: &str) -> bool {
    fence_info(info)
        .and_then(|(language, attrs)| registry::resolve(language, attrs))
        .is_none_or(registry::ResolvedFence::is_enabled)
}

pub(crate) fn is_visual_fence(info: &str) -> bool {
    let Some((language, attrs)) = fence_info(info) else {
        return false;
    };
    registry::resolve(language, attrs).is_some_and(|resolved| resolved.is_visual(attrs))
}

fn alt_text(source: &str, language: &str, attrs: &str) -> String {
    explicit_alt_text(source, language, attrs).unwrap_or_else(|| default_alt_text(language))
}

fn caption_text(language: &str, attrs: &str) -> Option<String> {
    if registry::is_map_language(language) {
        nonempty_attr(attrs, "attribution").or_else(|| nonempty_attr(attrs, "caption"))
    } else {
        nonempty_attr(attrs, "caption")
    }
}

pub(crate) fn render_image(
    source: &str,
    language: &str,
    attrs: &str,
    image: DiagramImage,
) -> Result<String, String> {
    let (media_type, bytes) = match image {
        #[cfg(feature = "browser-mockups")]
        DiagramImage::Png(bytes) => ("image/png", bytes),
        DiagramImage::Svg(svg) => ("image/svg+xml", svg_bytes(svg)?),
        DiagramImage::ValidatedSvg(svg) => ("image/svg+xml", svg.into_bytes()),
    };
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("diagram image exceeds 1 MiB".into());
    }
    let alt = escape(&alt_text(source, language, attrs));
    // SVG is an image document, isolated from the page (including IDs and CSS).
    let encoded = STANDARD.encode(bytes);
    let caption = caption_text(language, attrs)
        .map(|text| format!("<figcaption>{}</figcaption>", escape(&text)))
        .unwrap_or_default();
    Ok(format!(
        "<figure class=\"diagram diagram--{language}\"><img src=\"data:{media_type};base64,{encoded}\" alt=\"{alt}\" decoding=\"async\">{caption}</figure>\n"
    ))
}
