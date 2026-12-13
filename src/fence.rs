// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{error::Error, fmt, sync::LazyLock};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use regex::Regex;

use crate::inline::{escape, safe_url};
use crate::{PreviewFormat, preview};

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

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FenceModule {
    Diagrams,
    Maps,
    Plantuml,
    Specifications,
    BrowserMockups,
    Calendars,
    Canvases,
    Rdf,
    Terminals,
    References,
    Grammars,
}

impl FenceModule {
    pub(crate) fn for_info(info: &str) -> Option<Self> {
        let (language, attrs) = fence_info(info)?;
        let preview = attrs.split_whitespace().next() == Some("preview");
        Some(match language {
            "mermaid" | "chart" | "bpmn" | "bpmn-yaml" | "structurizr" | "protobuf" | "proto"
            | "graphql" | "dbml" | "dot" | "graphviz" | "d2" | "wavedrom" | "c4" | "ascii-art"
            | "aasvg" | "ditaa" | "rfc-diagram" | "svgbob" | "tree" | "filetree" => Self::Diagrams,
            "plantuml" | "puml" => Self::Plantuml,
            "geojson" | "topojson" => Self::Maps,
            "gpx" if preview => Self::Maps,
            "icalendar" if preview => Self::Calendars,
            "jsoncanvas" => Self::Canvases,
            "turtle" | "ttl" | "ntriples" if preview => Self::Rdf,
            "ansi" | "asciicast" if preview => Self::Terminals,
            "bibtex" | "csl-json" if preview => Self::References,
            "abnf" if preview => Self::Grammars,
            "table-schema" | "cyclonedx" if preview => Self::Specifications,
            "browser" | "window" => Self::BrowserMockups,
            "openapi" | "json-schema" | "gherkin" | "decision-table" | "dmn" | "traceability"
            | "sql-ddl" => Self::Specifications,
            _ if catalog_title(language).is_some() => Self::Specifications,
            _ => return None,
        })
    }

    #[cfg(all(feature = "wasm", target_arch = "wasm32"))]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Diagrams => "diagrams",
            Self::Maps => "maps",
            Self::Plantuml => "plantuml",
            Self::Specifications => "specifications",
            Self::BrowserMockups => "browser-mockups",
            Self::Calendars => "calendars",
            Self::Canvases => "canvases",
            Self::Rdf => "rdf",
            Self::Terminals => "terminals",
            Self::References => "references",
            Self::Grammars => "grammars",
        }
    }

    #[cfg(not(all(
        feature = "diagrams",
        feature = "maps",
        feature = "plantuml",
        feature = "specifications",
        feature = "browser-mockups",
        feature = "calendars",
        feature = "canvases",
        feature = "rdf",
        feature = "terminals",
        feature = "references",
        feature = "grammars"
    )))]
    fn unavailable(self) -> String {
        match self {
            Self::BrowserMockups => "browser previews require the browser-mockups feature",
            Self::Diagrams => "diagram previews require the diagrams feature",
            Self::Maps => "map previews require the maps feature",
            Self::Plantuml => "PlantUML previews require the plantuml feature",
            Self::Specifications => "specification previews require the specifications feature",
            Self::Calendars => "iCalendar previews require the calendars feature",
            Self::Canvases => "JSON Canvas previews require the canvases feature",
            Self::Rdf => "RDF previews require the rdf feature",
            Self::Terminals => "terminal previews require the terminals feature",
            Self::References => "bibliography previews require the references feature",
            Self::Grammars => "ABNF previews require the grammars feature",
        }
        .into()
    }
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

fn render_fence_with_options(
    source: &str,
    info: &str,
    theme: Option<&crate::Theme>,
) -> Option<Result<String, FenceError>> {
    let (language, attrs) = fence_info(info)?;
    if let Some(module) = FenceModule::for_info(info) {
        return Some(render_module(module, source, language, attrs, theme));
    }
    let data_format = PreviewFormat::from_name(language).filter(|format| {
        attrs == "preview" || matches!(format, PreviewFormat::Csv | PreviewFormat::Tsv)
    });
    let publication_preview = matches!(
        language,
        "diff" | "patch" | "vtt" | "webvtt" | "srt" | "typst"
    ) && attrs.split_whitespace().next() == Some("preview");
    if data_format.is_none()
        && !publication_preview
        && !matches!(
            language,
            "link" | "url" | "word-bibliography" | "qr" | "qrcode" | "svg" | "prompt"
        )
    {
        return None;
    }
    Some(render_checked(source, language, attrs, false, || {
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
    let module = FenceModule::for_info(info)?;
    Some(render_module(module, source, language, attrs, theme))
}

fn fence_info(info: &str) -> Option<(&str, &str)> {
    let info = info.trim();
    let language = info.split_whitespace().next()?;
    Some((language, info[language.len()..].trim()))
}

fn render_module(
    module: FenceModule,
    source: &str,
    language: &str,
    attrs: &str,
    _theme: Option<&crate::Theme>,
) -> Result<String, FenceError> {
    render_checked(
        source,
        language,
        attrs,
        module == FenceModule::Maps,
        || match module {
            #[cfg(feature = "diagrams")]
            FenceModule::Diagrams => diagrams::render(source, language, attrs, _theme),
            #[cfg(feature = "plantuml")]
            FenceModule::Plantuml => plantuml::render(source, language, attrs),
            #[cfg(feature = "maps")]
            FenceModule::Maps if language == "gpx" => {
                crate::map::gpx_preview::render(source, attrs)
            }
            #[cfg(feature = "maps")]
            FenceModule::Maps => crate::map::render(
                source,
                language == "topojson",
                attribute(attrs, "labels").as_deref() != Some("false"),
                attribute(attrs, "legend").as_deref() == Some("true"),
            )
            .and_then(|svg| render_image(source, language, attrs, DiagramImage::Svg(svg))),
            #[cfg(feature = "browser-mockups")]
            FenceModule::BrowserMockups => crate::browser::render(source, attrs)
                .and_then(|image| render_image(source, language, attrs, image)),
            #[cfg(feature = "specifications")]
            FenceModule::Specifications => crate::spec::render(language, source, attrs),
            #[cfg(feature = "calendars")]
            FenceModule::Calendars => crate::calendar::render(source, attrs),
            #[cfg(feature = "canvases")]
            FenceModule::Canvases => crate::canvas::render(source, attrs)
                .and_then(|svg| render_image(source, language, attrs, DiagramImage::Svg(svg))),
            #[cfg(feature = "rdf")]
            FenceModule::Rdf => crate::rdf::render(source, language, attrs),
            #[cfg(feature = "terminals")]
            FenceModule::Terminals => crate::terminal::render(source, language, attrs),
            #[cfg(feature = "references")]
            FenceModule::References => crate::academic::render(source, language),
            #[cfg(feature = "grammars")]
            FenceModule::Grammars => crate::grammar::render(source, attrs),
            #[cfg(not(all(
                feature = "diagrams",
                feature = "maps",
                feature = "plantuml",
                feature = "specifications",
                feature = "browser-mockups",
                feature = "calendars",
                feature = "canvases",
                feature = "rdf",
                feature = "terminals",
                feature = "references",
                feature = "grammars"
            )))]
            module => Err(module.unavailable()),
        },
    )
}

fn render_checked(
    source: &str,
    language: &str,
    attrs: &str,
    map: bool,
    render: impl FnOnce() -> Result<String, String>,
) -> Result<String, FenceError> {
    validate_input(source, language, attrs, map)
        .and_then(|()| render())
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

fn validate_input(source: &str, language: &str, attrs: &str, map: bool) -> Result<(), String> {
    let (bytes, lines, limit) = if map {
        (2 * 1024 * 1024, None, "map source exceeds 2 MiB")
    } else if language == "cyclonedx" {
        (
            256 * 1024,
            Some(6_000),
            "CycloneDX source exceeds 256 KiB or 6000 lines",
        )
    } else {
        (
            MAX_SOURCE_BYTES,
            Some(MAX_SOURCE_LINES),
            "source exceeds 64 KiB or 800 lines",
        )
    };
    if source.len() > bytes || lines.is_some_and(|lines| source.lines().nth(lines).is_some()) {
        return Err(limit.into());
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
        return preview(source, format)
            .map(|preview| preview.html)
            .map_err(|error| error.to_string());
    }
    match language {
        "prompt" => {
            let title = attribute(attrs, "title").filter(|title| !title.trim().is_empty());
            Ok(format!(
                "<figure class=\"prompt-preview\"><figcaption>{}</figcaption><pre><code>{}</code></pre></figure>\n",
                escape(title.as_deref().unwrap_or("Prompt")),
                escape(source),
            ))
        }
        "word-bibliography" => crate::bibliography::read(source)
            .map(|entries| crate::bibliography::list_html(&entries, false))
            .ok_or_else(|| "invalid Word bibliography".into()),
        "link" | "url" => render_link(source, attrs),
        "qr" | "qrcode" => {
            qr(source).and_then(|svg| render_image(source, language, attrs, DiagramImage::Svg(svg)))
        }
        "svg" => render_image(
            source,
            language,
            attrs,
            DiagramImage::Svg(source.to_owned()),
        ),
        "diff" | "patch" => crate::patch::render(source, attribute(attrs, "title").as_deref()),
        "vtt" | "webvtt" | "srt" => crate::transcript::render(
            source,
            language != "srt",
            attribute(attrs, "title").as_deref(),
        ),
        #[cfg(all(feature = "typst-preview", not(target_arch = "wasm32")))]
        "typst" => crate::typst_preview::render(source, attrs),
        #[cfg(not(all(feature = "typst-preview", not(target_arch = "wasm32"))))]
        "typst" => {
            Err("Typst previews require a native build with the typst-preview feature".into())
        }
        _ => unreachable!("unknown core fence"),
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
        DiagramImage::Svg(svg) => ("image/svg+xml", svg_bytes(svg, language)?),
    };
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err("diagram image exceeds 1 MiB".into());
    }
    let alt = attribute(attrs, "alt")
        .filter(|alt| !alt.trim().is_empty())
        .or_else(|| {
            source.lines().find_map(|line| {
                line.trim()
                    .strip_prefix("%%")?
                    .trim_start()
                    .strip_prefix("alt:")
                    .map(str::trim)
                    .filter(|label| !label.is_empty())
                    .map(str::to_owned)
            })
        })
        .unwrap_or_else(|| match language {
            "mermaid" => "Mermaid diagram".into(),
            "plantuml" | "puml" => "PlantUML diagram".into(),
            "qr" | "qrcode" => "QR code".into(),
            "chart" => "Chart".into(),
            "gpx" => "GPX route map".into(),
            "gpx-profile" => "GPX elevation profile".into(),
            "jsoncanvas" => "JSON Canvas diagram".into(),
            "typst" => "Typst document fragment".into(),
            "abnf" => "ABNF grammar railroad diagram".into(),
            _ => format!("{language} diagram"),
        });
    let alt = escape(&alt);
    // SVG is an image document, isolated from the page (including IDs and CSS).
    let encoded = STANDARD.encode(bytes);
    let caption = match language {
        "geojson" | "topojson" | "gpx" => attribute(attrs, "attribution"),
        "typst" => attribute(attrs, "caption"),
        _ => None,
    }
    .filter(|text| !text.trim().is_empty())
    .map(|text| format!("<figcaption>{}</figcaption>", escape(&text)))
    .unwrap_or_default();
    Ok(format!(
        "<figure class=\"diagram diagram--{language}\"><img src=\"data:{media_type};base64,{encoded}\" alt=\"{alt}\" decoding=\"async\">{caption}</figure>\n"
    ))
}

fn svg_bytes(svg: String, language: &str) -> Result<Vec<u8>, String> {
    let validation = validate_svg(&svg);
    #[cfg(feature = "diagrams")]
    if language == "mermaid" && validation == Err("renderer returned invalid SVG") {
        let repaired = diagrams::normalize_svg(svg);
        validate_svg(&repaired)?;
        return Ok(repaired.into_bytes());
    }
    #[cfg(not(feature = "diagrams"))]
    let _ = language;
    validation?;
    Ok(svg.into_bytes())
}

fn validate_svg(svg: &str) -> Result<(), &'static str> {
    if svg.len() > MAX_IMAGE_BYTES {
        return Err("diagram image exceeds 1 MiB");
    }
    let document = roxmltree::Document::parse(svg).map_err(|_| "renderer returned invalid SVG")?;
    if !document
        .root_element()
        .has_tag_name(("http://www.w3.org/2000/svg", "svg"))
    {
        return Err("renderer did not return an SVG root");
    }
    Ok(())
}

fn qr(source: &str) -> Result<String, String> {
    let data = source.trim();
    if data.is_empty() {
        return Err("QR data is empty".into());
    }
    qrcode::QrCode::new(data)
        .map(|code| {
            code.render::<qrcode::render::svg::Color<'_>>()
                .min_dimensions(180, 180)
                .build()
        })
        .map_err(|error| error.to_string())
}

fn render_link(source: &str, attrs: &str) -> Result<String, String> {
    let url = source.trim();
    if url.is_empty() || url.chars().any(char::is_whitespace) || !safe_url(url, false) {
        return Err("expected one safe URL".into());
    }
    let title = attribute(attrs, "title").unwrap_or_else(|| url.into());
    Ok(format!(
        "<p class=\"sorane-link\"><a href=\"{}\">{}</a></p>\n",
        escape(url),
        escape(&title)
    ))
}

pub(crate) fn attribute(attrs: &str, name: &str) -> Option<String> {
    ATTR.captures_iter(attrs).find_map(|fields| {
        if &fields[1] != name {
            return None;
        }
        let value = fields
            .get(2)
            .or_else(|| fields.get(3))
            .or_else(|| fields.get(4))?;
        Some(value.as_str().replace("\\\"", "\"").replace("\\'", "'"))
    })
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

#[cfg(any(feature = "diagrams", feature = "specifications", feature = "rdf"))]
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
