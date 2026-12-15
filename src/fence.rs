// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{error::Error, fmt, sync::LazyLock};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use regex::Regex;

use crate::PreviewFormat;
use crate::inline::{escape, safe_url};

#[cfg(feature = "diagrams")]
mod diagrams;
#[cfg(feature = "plantuml")]
mod plantuml;

const MAX_SOURCE_BYTES: usize = 64 * 1024;
const MAX_SOURCE_LINES: usize = 800;
const MAX_IMAGE_BYTES: usize = 1024 * 1024;

pub(crate) enum DiagramImage {
    Svg(String),
    #[cfg(feature = "browser-mockups")]
    Png(Vec<u8>),
}

static ATTR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:^|\s)([a-z][a-z0-9_-]*)=(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)'|([^\s"']+))"#,
    )
    .expect("fence attribute pattern")
});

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
            #[cfg(all(feature = "wasm", target_arch = "wasm32"))]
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
    #[cfg(all(feature = "wasm", target_arch = "wasm32"))]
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
            "abnf" if preview => Self::Grammars,
            "table-schema" | "cyclonedx" | "sarif" | "spdx" | "vex" | "har" | "http-exchange"
            | "jwt" | "jwks" | "cron" | "crontab" | "dotenv" | "env" | "ini" | "properties"
            | "prometheus" | "openmetrics" | "json-patch" | "json-merge-patch"
            | "github-actions" | "docker-compose" | "rss" | "atom"
                if preview =>
            {
                Self::Specifications
            }
            "browser" | "window" => Self::BrowserMockups,
            "openapi" | "json-schema" | "gherkin" | "decision-table" | "dmn" | "traceability"
            | "sql-ddl" => Self::Specifications,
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
                match crate::grammar::render_svg_only(source_stripped, attrs, _theme) {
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
    Some(
        svg_result
            .and_then(|svg| {
                validate_svg(&svg).map_err(str::to_owned)?;
                Ok(FenceSvg {
                    svg,
                    alt: alt_text(source_stripped, language, attrs),
                    caption: caption_text(language, attrs),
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
    (attrs.split_whitespace().next() == Some("preview"))
        .then(|| PreviewFormat::from_name(language))
        .flatten()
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
    let data_format = PreviewFormat::from_name(language).filter(|format| {
        attrs.split_whitespace().next() == Some("preview")
            || matches!(format, PreviewFormat::Csv | PreviewFormat::Tsv)
    });
    let publication_preview = matches!(
        language,
        "diff" | "patch" | "vtt" | "webvtt" | "srt" | "typst"
    ) && attrs.split_whitespace().next() == Some("preview");
    if data_format.is_none()
        && !publication_preview
        && !matches!(
            language,
            "link" | "url" | crate::bibliography::LEGACY | "qr" | "qrcode" | "svg" | "prompt"
        )
    {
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
        FenceModule::Grammars => crate::grammar::render(_source, attrs, _theme),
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
                DiagramImage::Svg(source.to_owned()),
            )?;
            crate::disclosure::maybe_append_source(&mut html, source, language, attrs)?;
            Ok(html)
        }
        "diff" | "patch" => crate::patch::render(source, attrs),
        "vtt" | "webvtt" | "srt" => crate::transcript::render(source, language != "srt", attrs),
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
    let Some((language, attrs)) = fence_info(info) else {
        return true;
    };
    if let Some(module) = FenceModule::for_parts(language, attrs) {
        return module.is_enabled();
    }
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
            FenceModule::Diagrams => !matches!(layout, Some("table" | "tree" | "source")),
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

pub(crate) fn parse_xml(
    source: &str,
    nodes_limit: u32,
) -> Result<roxmltree::Document<'_>, roxmltree::Error> {
    let options = roxmltree::ParsingOptions {
        allow_dtd: false,
        nodes_limit,
        ..Default::default()
    };
    roxmltree::Document::parse_with_options(source, options)
}

fn svg_bytes(svg: String) -> Result<Vec<u8>, String> {
    validate_svg(&svg)?;
    Ok(svg.into_bytes())
}

pub(crate) fn validate_svg(svg: &str) -> Result<(), &'static str> {
    if svg.len() > MAX_IMAGE_BYTES {
        return Err("diagram image exceeds 1 MiB");
    }
    let document = parse_xml(svg, 32_768).map_err(|_| "renderer returned invalid SVG")?;
    if !document
        .root_element()
        .has_tag_name(("http://www.w3.org/2000/svg", "svg"))
    {
        return Err("renderer did not return an SVG root");
    }
    Ok(())
}

fn validate_user_svg(svg: &str) -> Result<(), String> {
    if svg.len() > MAX_IMAGE_BYTES {
        return Err("diagram image exceeds 1 MiB".into());
    }
    let document = parse_xml(svg, 8_192).map_err(|_| "invalid SVG")?;
    if !document
        .root_element()
        .has_tag_name(("http://www.w3.org/2000/svg", "svg"))
    {
        return Err("SVG fence requires an <svg> root element".into());
    }
    let mut ids = std::collections::HashMap::new();
    let mut uses = Vec::new();
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        let tag = node.tag_name().name();
        if matches!(
            tag.to_ascii_lowercase().as_str(),
            "script" | "foreignobject" | "iframe" | "object" | "embed" | "handler" | "listener"
        ) {
            return Err(format!("SVG element <{tag}> is not allowed"));
        }
        if tag.eq_ignore_ascii_case("style") {
            let css: String = node
                .children()
                .filter(|child| child.is_text())
                .filter_map(|child| child.text())
                .collect();
            if css.to_ascii_lowercase().contains("@import") || has_external_css_url(&css) {
                return Err("SVG <style> cannot reference external resources".into());
            }
        }
        for attr in node.attributes() {
            let name = attr.name();
            if name.len() >= 2 && name[..2].eq_ignore_ascii_case("on") {
                return Err("SVG event handler attributes are not allowed".into());
            }
            let value = attr.value();
            if name.eq_ignore_ascii_case("href") && !value.trim().starts_with('#') {
                return Err("SVG href attributes must target local fragment IDs".into());
            }
            if has_external_css_url(value) {
                return Err("SVG url() references must target local fragment IDs".into());
            }
        }
        if let Some(id) = node
            .attribute("id")
            .or_else(|| node.attribute(("http://www.w3.org/XML/1998/namespace", "id")))
            .filter(|id| !id.is_empty())
        {
            ids.entry(id).or_insert(node);
        }
        if tag.eq_ignore_ascii_case("use") {
            uses.push(node);
            if uses.len() > 64 {
                return Err("SVG contains more than 64 <use> elements".into());
            }
        }
    }
    let mut budget = 256usize;
    let mut visiting = Vec::new();
    for use_node in uses {
        check_svg_use(use_node, &ids, &mut visiting, &mut budget)?;
    }
    Ok(())
}

fn has_external_css_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(pos) = rest.find("url(") {
        let after = rest[pos + 4..].trim_start();
        let target = after
            .strip_prefix(['\'', '"'])
            .unwrap_or(after)
            .trim_start();
        if !target.starts_with('#') {
            return true;
        }
        rest = &rest[pos + 4..];
    }
    false
}

fn check_svg_use<'a>(
    use_node: roxmltree::Node<'a, 'a>,
    ids: &std::collections::HashMap<&'a str, roxmltree::Node<'a, 'a>>,
    visiting: &mut Vec<roxmltree::NodeId>,
    budget: &mut usize,
) -> Result<(), String> {
    *budget = budget
        .checked_sub(1)
        .ok_or("SVG <use> expansion exceeds 256 elements")?;
    let Some(target_id) = use_node
        .attributes()
        .find(|attr| attr.name().eq_ignore_ascii_case("href"))
        .and_then(|attr| attr.value().trim().strip_prefix('#'))
    else {
        return Ok(());
    };
    let Some(&target) = ids.get(target_id) else {
        return Ok(());
    };
    if visiting.contains(&target.id()) {
        return Err("SVG contains cyclic <use> references".into());
    }
    visiting.push(target.id());
    for desc in target
        .descendants()
        .filter(|node| node.is_element() && node.tag_name().name().eq_ignore_ascii_case("use"))
    {
        check_svg_use(desc, ids, visiting, budget)?;
    }
    visiting.pop();
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum QrTransparent {
    None,
    Light,
    Dark,
}

#[derive(Clone, Copy)]
struct QrSvgPixel(QrTransparent);

struct QrSvgCanvas {
    svg: String,
    pending_run: Option<(u32, u32, u32, u32)>,
}

impl QrSvgCanvas {
    fn flush_run(&mut self) {
        use std::fmt::Write as _;

        if let Some((left, top, width, height)) = self.pending_run.take() {
            write!(self.svg, "M{left} {top}h{width}v{height}h-{width}z").unwrap();
        }
    }
}

impl qrcode::render::Pixel for QrSvgPixel {
    type Canvas = QrSvgCanvas;
    type Image = String;

    fn default_color(_color: qrcode::types::Color) -> Self {
        Self(QrTransparent::None)
    }
}

impl qrcode::render::Canvas for QrSvgCanvas {
    type Pixel = QrSvgPixel;
    type Image = String;

    fn new(width: u32, height: u32, dark_pixel: Self::Pixel, _light_pixel: Self::Pixel) -> Self {
        use std::fmt::Write as _;

        let mut svg = String::new();
        write!(
            svg,
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="{width}" height="{height}" viewBox="0 0 {width} {height}" shape-rendering="crispEdges">"#,
        )
        .unwrap();
        match dark_pixel.0 {
            QrTransparent::None => write!(
                svg,
                r##"<path d="M0 0h{width}v{height}H0z" fill="#fff"/><path fill="#000" d=""##,
            )
            .unwrap(),
            QrTransparent::Light => svg.push_str(r##"<path fill="#000" d=""##),
            QrTransparent::Dark => write!(
                svg,
                r##"<path fill="#fff" fill-rule="evenodd" d="M0 0h{width}v{height}H0z"##,
            )
            .unwrap(),
        }
        Self {
            svg,
            pending_run: None,
        }
    }

    fn draw_dark_pixel(&mut self, x: u32, y: u32) {
        self.draw_dark_rect(x, y, 1, 1);
    }

    fn draw_dark_rect(&mut self, left: u32, top: u32, width: u32, height: u32) {
        if let Some((run_left, run_top, run_w, run_h)) = &mut self.pending_run
            && top == *run_top
            && height == *run_h
            && left.checked_sub(*run_w) == Some(*run_left)
        {
            *run_w += width;
            return;
        }
        self.flush_run();
        self.pending_run = Some((left, top, width, height));
    }

    fn into_image(mut self) -> String {
        self.flush_run();
        self.svg.push_str(r#""/></svg>"#);
        self.svg
    }
}

fn qr(source: &str, attrs: &str) -> Result<String, String> {
    let data = source.trim();
    if data.is_empty() {
        return Err("QR data is empty".into());
    }
    let size = uint_attr(attrs, "size", 180, 64, 1_024, || {
        "expected QR size between 64 and 1024".into()
    })?;
    let ec = match attribute(attrs, "ec").as_deref() {
        None => qrcode::EcLevel::M,
        Some(raw) => match raw.trim().to_ascii_uppercase().as_str() {
            "L" => qrcode::EcLevel::L,
            "M" => qrcode::EcLevel::M,
            "Q" => qrcode::EcLevel::Q,
            "H" => qrcode::EcLevel::H,
            _ => return Err("expected ec=L, M, Q, or H".into()),
        },
    };
    let transparent = match attribute(attrs, "transparent").as_deref() {
        None => QrTransparent::None,
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "none" => QrTransparent::None,
            "light" | "white" => QrTransparent::Light,
            "dark" | "black" => QrTransparent::Dark,
            _ => return Err("expected transparent=none, light, white, dark, or black".into()),
        },
    };
    qrcode::QrCode::with_error_correction_level(data, ec)
        .map(|code| match transparent {
            QrTransparent::None => code
                .render::<qrcode::render::svg::Color<'_>>()
                .min_dimensions(size, size)
                .build(),
            mode => code
                .render::<QrSvgPixel>()
                .dark_color(QrSvgPixel(mode))
                .min_dimensions(size, size)
                .build(),
        })
        .map_err(|error| error.to_string())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkCard {
    #[serde(alias = "href", alias = "link")]
    url: String,
    #[serde(alias = "name")]
    title: Option<String>,
    #[serde(alias = "desc", alias = "summary")]
    description: Option<String>,
}

fn render_link(source: &str, attrs: &str) -> Result<String, String> {
    let body = source.trim();
    let card = if body.contains(char::is_whitespace) || body.starts_with('{') {
        Some(crate::metadata::parse_yaml::<LinkCard>(body).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let url = card.as_ref().map_or(body, |card| card.url.trim());
    if url.is_empty() || url.chars().any(char::is_whitespace) || !safe_url(url, false) {
        return Err("expected one safe URL".into());
    }
    let override_title = nonempty_attr(attrs, "title");
    let title = override_title
        .as_deref()
        .or_else(|| {
            card.as_ref()?
                .title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(url);
    let destination = escape(url);
    let mut link = format!(
        "<p class=\"sorane-link\"><a href=\"{destination}\">{}</a>",
        escape(title)
    );
    let Some(card) = &card else {
        return Ok(format!("{link}</p>\n"));
    };
    if title != url {
        link.push_str(&format!("<br><small>{destination}</small>"));
    }
    if let Some(text) = card
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        link.push_str(&format!("<br>{}", escape(text)));
    }
    // A QR code is useful on paper only when the destination stands alone.
    // Keep the readable link even when the URL exceeds the QR capacity.
    let mut html = format!("<div class=\"sorane-link-card\">{link}</p>");
    if let Some((scheme, rest)) = url.split_once("://")
        && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !rest.is_empty()
        && !rest.starts_with(['/', '?', '#'])
        && let Ok(svg) = qr(url, "")
    {
        html.push_str(&render_image(url, "qr", "", DiagramImage::Svg(svg))?);
    }
    html.push_str("</div>\n");
    Ok(html)
}

pub(crate) fn attribute(attrs: &str, name: &str) -> Option<String> {
    ATTR.captures_iter(attrs).find_map(|fields| {
        if &fields[1] != name {
            return None;
        }
        if let Some(double) = fields.get(2) {
            Some(unescape_attr(double.as_str(), '"'))
        } else if let Some(single) = fields.get(3) {
            Some(unescape_attr(single.as_str(), '\''))
        } else {
            fields.get(4).map(|plain| plain.as_str().to_owned())
        }
    })
}

fn unescape_attr(raw: &str, quote: char) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some(next) if next == quote => out.push(quote),
                Some(next) => {
                    out.push('\\');
                    out.push(next);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn nonempty_attr(attrs: &str, name: &str) -> Option<String> {
    attribute(attrs, name).filter(|value| !value.trim().is_empty())
}

#[allow(dead_code)]
pub(crate) fn uint_attr(
    attrs: &str,
    name: &str,
    default: u32,
    min: u32,
    max: u32,
    message: impl FnOnce() -> String,
) -> Result<u32, String> {
    match attribute(attrs, name) {
        Some(value) => value
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| value.parse::<u32>().ok())
            .flatten()
            .filter(|value| (min..=max).contains(value))
            .ok_or_else(message),
        None => Ok(default),
    }
}

pub(crate) fn catalog_title(language: &str) -> Option<&'static str> {
    Some(match language {
        "ui-spec" | "screen-spec" => "Screen specification",
        "rev-history" | "revision-history" => "Revision history",
        "raci" => "Responsibility matrix",
        "slo" | "sla" => "Service objectives",
        "stride" | "threat-model" => "Threat model",
        "adr" => "Architecture decision",
        "roadmap" | "gantt" => "Roadmap",
        "incident" | "postmortem" => "Incident report",
        "api" | "http" => "API specification",
        "arch" => "Architecture",
        "state-table" => "State transitions",
        "asyncapi" => "AsyncAPI",
        "test-vectors" => "Test vectors",
        "finding" | "vuln" => "Finding",
        "fw-rule" | "network-matrix" => "Network requirements",
        "iam-matrix" => "Access requirements",
        "terms" | "glossary" => "Terms",
        "references" | "normative-refs" => "References",
        "itu-header" => "ITU document information",
        "iana" => "IANA considerations",
        "conformance" | "ics" | "pics" => "Conformance",
        _ => return None,
    })
}

#[cfg(any(
    feature = "diagrams",
    feature = "specifications",
    feature = "rdf",
    feature = "canvases"
))]
pub(crate) fn table(
    caption: &str,
    headers: &[&str],
    rows: impl IntoIterator<Item = Vec<String>>,
) -> String {
    let mut out = format!(
        "<table class=\"sorane-spec\"><caption>{}</caption><thead><tr>",
        escape(caption)
    );
    for header in headers {
        out.push_str(&format!("<th scope=\"col\">{}</th>", escape(header)));
    }
    out.push_str("</tr></thead><tbody>\n");
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            out.push_str(&format!("<td>{}</td>", escape(&cell)));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table>\n");
    out
}
