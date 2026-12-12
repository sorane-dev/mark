// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{error::Error, fmt, sync::LazyLock};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use charts_rs::{DiagramLanguage, DiagramRenderOptions};
use regex::Regex;

use crate::inline::{escape, safe_url};
use crate::{PreviewFormat, ascii, bpmn, chart, map, preview, spec, structurizr};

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

/// Render a recognized diagram or specification fence as a safe HTML fragment.
/// Returns `None` for a language without a renderer.
pub fn render_fence(source: &str, info: &str) -> Option<Result<String, FenceError>> {
    let info = info.trim();
    let language = info.split_whitespace().next()?;
    let attrs = info[language.len()..].trim();
    let data_format = PreviewFormat::from_name(language).filter(|format| {
        attrs == "preview" || matches!(format, PreviewFormat::Csv | PreviewFormat::Tsv)
    });
    let diagram = diagram_language(language);
    let is_image = diagram.is_some()
        || matches!(
            language,
            "mermaid"
                | "plantuml"
                | "puml"
                | "chart"
                | "qr"
                | "qrcode"
                | "svg"
                | "bpmn"
                | "bpmn-yaml"
                | "browser"
                | "window"
                | "structurizr"
                | "protobuf"
                | "proto"
                | "graphql"
                | "geojson"
                | "topojson"
        );
    if !is_image
        && data_format.is_none()
        && !spec::supports(language)
        && !matches!(language, "link" | "url" | "word-bibliography")
    {
        return None;
    }
    let error = |message: String| FenceError {
        language: language.into(),
        message,
    };
    let map = matches!(language, "geojson" | "topojson");
    let rendered = if map && source.len() > 2 * 1024 * 1024 {
        Err("map source exceeds 2 MiB".into())
    } else if !map && (source.len() > MAX_SOURCE_BYTES || source.lines().count() > MAX_SOURCE_LINES)
    {
        Err("source exceeds 64 KiB or 800 lines".into())
    } else if attribute(attrs, "src").is_some() {
        Err("put the source in the fence body".into())
    } else if let Some(format) = data_format {
        preview(source, format)
            .map(|preview| preview.html)
            .map_err(|error| error.to_string())
    } else if language == "dbml" && attribute(attrs, "table").is_some() {
        spec::dbml_table(
            source,
            attribute(attrs, "table").as_deref().unwrap_or_default(),
        )
    } else if matches!(language, "ascii-art" | "aasvg" | "ditaa" | "rfc-diagram")
        && let Some(result) = ascii::packet(source)
    {
        result.and_then(|svg| render_image(source, language, attrs, DiagramImage::Svg(svg)))
    } else if let Some(diagram) = diagram {
        let mut options = DiagramRenderOptions::default();
        options.allow_links = false;
        charts_rs::render_diagram(diagram, source, &options)
            .map_err(|error| error.to_string())
            .and_then(|svg| render_image(source, language, attrs, DiagramImage::Svg(svg)))
    } else if language == "word-bibliography" {
        crate::bibliography::read(source)
            .map(|entries| crate::bibliography::list_html(&entries))
            .ok_or_else(|| "invalid Word bibliography".into())
    } else if spec::supports(language) {
        spec::render(language, source, attrs)
    } else if matches!(language, "link" | "url") {
        render_link(source, attrs)
    } else if matches!(language, "browser" | "window") {
        #[cfg(feature = "browser-mockups")]
        {
            crate::browser::render(source, attrs)
                .and_then(|image| render_image(source, language, attrs, image))
        }
        #[cfg(not(feature = "browser-mockups"))]
        {
            Err("browser previews require the browser-mockups feature".into())
        }
    } else {
        let svg = match language {
            "mermaid" => oxmaid::render(source).map_err(|error| error.to_string()),
            "plantuml" | "puml" => plantuml(source),
            "chart" => chart::render(source),
            "geojson" | "topojson" => map::render(
                source,
                language == "topojson",
                attribute(attrs, "labels").as_deref() != Some("false"),
                attribute(attrs, "legend").as_deref() == Some("true"),
            ),
            "bpmn" => bpmn::xml(source),
            "bpmn-yaml" => bpmn::yaml(source),
            "structurizr" => structurizr::render(source, attribute(attrs, "view").as_deref()),
            "protobuf" | "proto" => source_diagram(source, charts_rs::SourceFormat::Protobuf),
            "graphql" => source_diagram(source, charts_rs::SourceFormat::GraphqlSdl),
            "qr" | "qrcode" => qr(source),
            "svg" => Ok(source.to_owned()),
            _ => unreachable!("unsupported fence"),
        };
        svg.and_then(|svg| render_image(source, language, attrs, DiagramImage::Svg(svg)))
    };
    Some(
        rendered
            .and_then(|html| {
                if html.len() <= 2 * MAX_IMAGE_BYTES {
                    Ok(html)
                } else {
                    Err("fence output exceeds 2 MiB".into())
                }
            })
            .map_err(error),
    )
}

fn diagram_language(language: &str) -> Option<DiagramLanguage> {
    Some(match language {
        "dbml" => DiagramLanguage::Dbml,
        "dot" | "graphviz" => DiagramLanguage::Dot,
        "d2" => DiagramLanguage::D2,
        "wavedrom" => DiagramLanguage::WaveDrom,
        "c4" => DiagramLanguage::C4,
        "ascii-art" | "aasvg" | "ditaa" | "rfc-diagram" | "svgbob" | "tree" | "filetree" => {
            DiagramLanguage::Svgbob
        }
        _ => return None,
    })
}

fn source_diagram(source: &str, format: charts_rs::SourceFormat) -> Result<String, String> {
    let diagram = charts_rs::convert_source(format, source).map_err(|error| error.to_string())?;
    oxmaid::render(&diagram.source).map_err(|error| error.to_string())
}

fn render_image(
    source: &str,
    language: &str,
    attrs: &str,
    image: DiagramImage,
) -> Result<String, String> {
    let (media_type, bytes) = match image {
        #[cfg(feature = "browser-mockups")]
        DiagramImage::Png(bytes) => ("image/png", bytes),
        DiagramImage::Svg(svg) => {
            if svg.len() > MAX_IMAGE_BYTES {
                return Err("diagram image exceeds 1 MiB".into());
            }
            let doc =
                roxmltree::Document::parse(&svg).map_err(|_| "renderer returned invalid SVG")?;
            if !doc
                .root_element()
                .has_tag_name(("http://www.w3.org/2000/svg", "svg"))
            {
                return Err("renderer did not return an SVG root".into());
            }
            ("image/svg+xml", svg.into_bytes())
        }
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
            _ => format!("{language} diagram"),
        });
    let alt = escape(&alt);
    // SVG is an image document, isolated from the page (including IDs and CSS).
    let encoded = STANDARD.encode(bytes);
    let caption = if matches!(language, "geojson" | "topojson") {
        attribute(attrs, "attribution")
            .filter(|text| !text.trim().is_empty())
            .map(|text| format!("<figcaption>{}</figcaption>", escape(&text)))
            .unwrap_or_default()
    } else {
        String::new()
    };
    Ok(format!(
        "<figure class=\"diagram diagram--{language}\"><img src=\"data:{media_type};base64,{encoded}\" alt=\"{alt}\" decoding=\"async\">{caption}</figure>\n"
    ))
}

fn plantuml(source: &str) -> Result<String, String> {
    if source
        .lines()
        .any(|line| line.trim_start().starts_with('!'))
    {
        return Err("PlantUML preprocessor directives are disabled in Markdown fences".into());
    }
    puml::render_source_to_svg(source).map_err(|error| error.message)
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
