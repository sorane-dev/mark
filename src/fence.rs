// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{error::Error, fmt};

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::PreviewFormat;
use crate::inline::escape;

mod attrs;
#[cfg(feature = "diagrams")]
mod diagrams;
mod link;
#[cfg(feature = "plantuml")]
mod plantuml;
mod qr;
mod svg;

#[cfg(feature = "diagrams")]
pub(crate) use attrs::optional_uint_attr;
#[cfg(any(
    feature = "diagrams",
    feature = "specifications",
    feature = "rdf",
    feature = "canvases"
))]
pub(crate) use attrs::table;
pub(crate) use attrs::{attribute, catalog_title, nonempty_attr, uint_attr};
use link::render_link;
use qr::qr;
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
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub(crate) enum FenceModule {
            $($variant,)+
        }

        impl FenceModule {
            #[cfg(any(test, all(feature = "wasm", target_arch = "wasm32")))]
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

    pub(crate) fn for_parts(language: &str, attrs: &str) -> Option<Self> {
        let first_attr = attrs.split_whitespace().next();
        let preview = first_attr == Some("preview");
        let diagram = first_attr == Some("diagram");
        Some(match language {
            "graphql" if preview => Self::Specifications,
            "mermaid" | "chart" | "bpmn" | "bpmn-yaml" | "structurizr" | "protobuf" | "proto"
            | "graphql" | "dbml" | "dot" | "graphviz" | "d2" | "wavedrom" | "c4" | "ascii-art"
            | "aasvg" | "ditaa" | "rfc-diagram" | "svgbob" | "tree" | "filetree"
            | "trace-waterfall" | "cargo-metadata" | "go-mod-graph" | "package-lock"
            | "markdown-outline" | "json-mindmap" | "packet" | "bitfield" => Self::Diagrams,
            "sql-ddl" | "openapi" | "json-schema" | "json" | "markdown" | "md" if diagram => {
                Self::Diagrams
            }
            "otel-trace" if preview => Self::Diagrams,
            "plantuml" | "puml" => Self::Plantuml,
            "geojson" | "topojson" => Self::Maps,
            "gpx" if preview => Self::Maps,
            "icalendar" if preview => Self::Calendars,
            "jsoncanvas" => Self::Canvases,
            "turtle" | "ttl" | "ntriples" if preview => Self::Rdf,
            "ansi" | "asciicast" if preview => Self::Terminals,
            "bibtex" | "csl-json" if preview => Self::References,
            "abnf" | "regex" if preview => Self::Grammars,
            "table-schema" | "cyclonedx" | "sarif" | "spdx" | "vex" | "har" | "http-exchange"
            | "jwt" | "jwks" | "cron" | "crontab" | "dotenv" | "env" | "ini" | "properties"
            | "prometheus" | "openmetrics" | "json-patch" | "json-merge-patch"
            | "github-actions" | "docker-compose" | "rss" | "atom" | "egov-law"
            | "law-provision" | "tfplan" | "terraform-plan" | "k8s" | "kubernetes" | "csp"
            | "dns" | "zonefile" | "dockerfile" | "containerfile" | "systemd" | "systemd-unit"
            | "nginx" | "robots" | "robots-txt" | "sitemap"
                if preview =>
            {
                Self::Specifications
            }
            "browser" | "window" => Self::BrowserMockups,
            "openapi" | "json-schema" | "gherkin" | "decision-table" | "dmn" | "traceability"
            | "sql-ddl" | "amendment" | "law-diff" => Self::Specifications,
            _ if catalog_title(language).is_some() => Self::Specifications,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum InputLimit {
    Default,
    Map,
    CycloneDx,
    LargeSpec,
    StructuredPreview,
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
    let svg_result = if let Some(module) = FenceModule::for_parts(language, attrs) {
        let non_svg_layout = match module {
            FenceModule::Diagrams => {
                (language == "dbml" && attribute(attrs, "table").is_some())
                    || (matches!(language, "otel-trace" | "trace-waterfall")
                        && matches!(
                            attribute(attrs, "layout").as_deref(),
                            Some("table" | "tree" | "source")
                        ))
            }
            FenceModule::Canvases => matches!(
                attribute(attrs, "layout").as_deref(),
                Some("table" | "tree" | "source")
            ),
            FenceModule::Grammars => attribute(attrs, "layout").as_deref() == Some("source"),
            _ => false,
        };
        if !module.is_enabled()
            || !matches!(
                module,
                FenceModule::Diagrams
                    | FenceModule::Plantuml
                    | FenceModule::Maps
                    | FenceModule::Canvases
                    | FenceModule::Grammars
            )
            || non_svg_layout
        {
            return None;
        }
        let limit = module_input_limit(module, language);
        let source_stripped = source.strip_prefix('\u{feff}').unwrap_or(source);
        if let Err(message) = validate_input(source_stripped, attrs, limit) {
            return Some(Err(FenceError {
                language: language.into(),
                message,
            }));
        }
        match module {
            #[cfg(feature = "diagrams")]
            FenceModule::Diagrams => {
                diagrams::render_svg(source_stripped, language, attrs, _theme)?
            }
            #[cfg(feature = "plantuml")]
            FenceModule::Plantuml => plantuml::render_svg(source_stripped, _theme),
            #[cfg(feature = "maps")]
            FenceModule::Maps if language == "gpx" => {
                crate::map::gpx_preview::render_svg_only(source_stripped, attrs, _theme)
            }
            #[cfg(feature = "maps")]
            FenceModule::Maps => {
                crate::map::render(source_stripped, language == "topojson", attrs, _theme)
            }
            #[cfg(feature = "canvases")]
            FenceModule::Canvases => {
                match crate::canvas::render_svg_only(source_stripped, attrs, _theme) {
                    Ok(Some(svg)) => Ok(svg),
                    Ok(None) => return None,
                    Err(error) => Err(error),
                }
            }
            #[cfg(feature = "grammars")]
            FenceModule::Grammars => {
                match crate::grammar::render_svg_only(source_stripped, language, attrs, _theme) {
                    Ok(Some(svg)) => Ok(svg),
                    Ok(None) => return None,
                    Err(error) => Err(error),
                }
            }
            #[allow(unreachable_patterns)]
            _ => return None,
        }
    } else if matches!(language, "qr" | "qrcode" | "svg") {
        let source_stripped = source.strip_prefix('\u{feff}').unwrap_or(source);
        if let Err(message) = validate_input(source_stripped, attrs, InputLimit::Default) {
            return Some(Err(FenceError {
                language: language.into(),
                message,
            }));
        }
        match language {
            "qr" | "qrcode" => qr(source_stripped, attrs),
            "svg" => validate_user_svg(source_stripped).map(|()| source_stripped.to_owned()),
            _ => unreachable!(),
        }
    } else {
        return None;
    };
    let source_stripped = source.strip_prefix('\u{feff}').unwrap_or(source);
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

fn structured_preview_format_parts(language: &str, attrs: &str) -> Option<PreviewFormat> {
    PreviewFormat::from_name(language).filter(|format| {
        attrs.split_whitespace().next() == Some("preview")
            || matches!(format, PreviewFormat::Csv | PreviewFormat::Tsv)
    })
}

pub(crate) fn structured_preview_format(info: &str) -> Option<PreviewFormat> {
    let (language, attrs) = fence_info(info)?;
    structured_preview_format_parts(language, attrs)
}

fn is_core_fence_parts(language: &str, attrs: &str) -> bool {
    let data_format = structured_preview_format_parts(language, attrs);
    let publication_preview = matches!(
        language,
        "diff" | "patch" | "vtt" | "webvtt" | "srt" | "typst"
    ) && attrs.split_whitespace().next() == Some("preview");
    data_format.is_some()
        || publication_preview
        || matches!(
            language,
            "link"
                | "url"
                | crate::bibliography::LEGACY
                | "qr"
                | "qrcode"
                | "svg"
                | "prompt"
                | "policy"
                | "policy-list"
                | "policy-refs"
                | "sheet"
                | "overview-sheet"
                | "policy-sheet"
                | "era-timeline"
                | "policy-timeline"
                | "annotated-image"
                | "callout-image"
        )
}

pub(crate) fn is_core_fence(info: &str) -> bool {
    fence_info(info).is_some_and(|(language, attrs)| is_core_fence_parts(language, attrs))
}

pub(crate) fn is_builtin_fence(info: &str) -> bool {
    fence_info(info)
        .is_some_and(|(language, attrs)| FenceModule::for_parts(language, attrs).is_some())
        || is_core_fence(info)
}

pub(crate) fn is_builtin_theme_sensitive(info: &str) -> bool {
    let Some((language, attrs)) = fence_info(info) else {
        return false;
    };
    let Some(module) = FenceModule::for_parts(language, attrs) else {
        return false;
    };
    matches!(
        module,
        FenceModule::Diagrams
            | FenceModule::Plantuml
            | FenceModule::Maps
            | FenceModule::BrowserMockups
            | FenceModule::Canvases
            | FenceModule::Grammars
    )
}

fn render_fence_with_options(
    source: &str,
    info: &str,
    theme: Option<&crate::Theme>,
) -> Option<Result<String, FenceError>> {
    let (language, attrs) = fence_info(info)?;
    if let Some(module) = FenceModule::for_parts(language, attrs) {
        return Some(render_module(module, source, language, attrs, theme));
    }
    let data_format = structured_preview_format_parts(language, attrs);
    if !is_core_fence_parts(language, attrs) {
        return None;
    }
    let limit = if data_format.is_some() {
        InputLimit::StructuredPreview
    } else {
        InputLimit::Default
    };
    Some(render_checked(source, language, attrs, limit, |source| {
        render_core(source, language, attrs, data_format)
    }))
}

#[cfg(all(feature = "wasm-fences", not(feature = "wasm"), target_arch = "wasm32"))]
pub(crate) fn render_module_fence(
    source: &str,
    info: &str,
    theme: Option<&crate::Theme>,
) -> Option<Result<String, FenceError>> {
    let (language, attrs) = fence_info(info)?;
    let module = FenceModule::for_parts(language, attrs)?;
    Some(render_module(module, source, language, attrs, theme))
}

pub(crate) fn fence_info(info: &str) -> Option<(&str, &str)> {
    let info = info.trim();
    let language = info.split_whitespace().next()?;
    Some((language, info[language.len()..].trim()))
}

fn module_input_limit(module: FenceModule, language: &str) -> InputLimit {
    if module == FenceModule::Maps {
        InputLimit::Map
    } else if language == "cyclonedx" {
        InputLimit::CycloneDx
    } else if matches!(
        language,
        "sarif"
            | "spdx"
            | "har"
            | "otel-trace"
            | "trace-waterfall"
            | "cargo-metadata"
            | "go-mod-graph"
            | "package-lock"
            | "prometheus"
            | "openmetrics"
            | "rss"
            | "atom"
            | "egov-law"
            | "law-provision"
            | "tfplan"
            | "terraform-plan"
            | "k8s"
            | "kubernetes"
            | "dns"
            | "zonefile"
            | "nginx"
            | "sitemap"
    ) {
        InputLimit::LargeSpec
    } else {
        InputLimit::Default
    }
}

fn render_module(
    module: FenceModule,
    source: &str,
    language: &str,
    attrs: &str,
    _theme: Option<&crate::Theme>,
) -> Result<String, FenceError> {
    let limit = module_input_limit(module, language);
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
        FenceModule::Specifications => crate::spec::render(language, _source, attrs),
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
        "policy" | "policy-list" => crate::policy::render_policy_html(source, attrs),
        "policy-refs" => crate::policy::render_policy_refs_html(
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

#[allow(clippy::needless_bool)]
pub(crate) fn is_renderer_enabled(info: &str) -> bool {
    let Some((language, attrs)) = fence_info(info) else {
        return true;
    };
    if let Some(module) = FenceModule::for_parts(language, attrs) {
        return module.is_enabled();
    }
    // cfg!(feature = "typst-preview") expands to false when the feature is disabled.
    if language == "typst" && attrs.split_whitespace().next() == Some("preview") {
        return cfg!(all(feature = "typst-preview", not(target_arch = "wasm32")));
    }
    true
}

pub(crate) fn is_visual_fence(info: &str) -> bool {
    let Some((language, attrs)) = fence_info(info) else {
        return false;
    };
    let layout = attribute(attrs, "layout");
    let layout = layout.as_deref();
    if let Some(module) = FenceModule::for_parts(language, attrs) {
        return match module {
            FenceModule::Diagrams => {
                if language == "dbml" && attribute(attrs, "table").is_some() {
                    false
                } else if matches!(language, "otel-trace" | "trace-waterfall") {
                    !matches!(layout, Some("table" | "tree" | "source"))
                } else {
                    true
                }
            }
            FenceModule::Plantuml | FenceModule::Maps | FenceModule::BrowserMockups => true,
            FenceModule::Canvases => !matches!(layout, Some("table" | "tree" | "source")),
            FenceModule::Grammars => !matches!(layout, Some("source")),
            _ => false,
        };
    }
    matches!(language, "svg" | "qr" | "qrcode")
        || (language == "typst" && attrs.split_whitespace().next() == Some("preview"))
}

fn alt_text(source: &str, language: &str, attrs: &str) -> String {
    explicit_alt_text(source, language, attrs).unwrap_or_else(|| match language {
        "mermaid" => "Mermaid diagram".into(),
        "plantuml" | "puml" => "PlantUML diagram".into(),
        "qr" | "qrcode" => "QR code".into(),
        "chart" => "Chart".into(),
        "gpx" => "GPX route map".into(),
        "gpx-profile" => "GPX elevation profile".into(),
        "jsoncanvas" => "JSON Canvas diagram".into(),
        "typst" => "Typst document fragment".into(),
        "abnf" => "ABNF grammar railroad diagram".into(),
        "regex" => "Regular expression railroad diagram".into(),
        "otel-trace" | "trace-waterfall" => "OpenTelemetry trace waterfall".into(),
        "cargo-metadata" => "Cargo dependency graph".into(),
        "go-mod-graph" => "Go module dependency graph".into(),
        "package-lock" => "npm dependency graph".into(),
        "markdown-outline" | "markdown" | "md" => "Markdown outline diagram".into(),
        "json-mindmap" | "json" => "JSON mindmap diagram".into(),
        "sql-ddl" => "SQL schema diagram".into(),
        "openapi" => "OpenAPI schema diagram".into(),
        "json-schema" => "JSON Schema diagram".into(),
        "packet" => "Packet bitfield diagram".into(),
        "bitfield" => "Register bitfield diagram".into(),
        _ => format!("{language} diagram"),
    })
}

fn caption_text(language: &str, attrs: &str) -> Option<String> {
    match language {
        "geojson" | "topojson" | "gpx" | "gpx-profile" => {
            nonempty_attr(attrs, "attribution").or_else(|| nonempty_attr(attrs, "caption"))
        }
        _ => nonempty_attr(attrs, "caption"),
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
