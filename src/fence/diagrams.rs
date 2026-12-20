// SPDX-License-Identifier: MIT OR Apache-2.0

use charts_rs::DiagramLanguage;

use super::{DiagramImage, attribute, mermaid::render_mermaid as mermaid, render_image};
use crate::{ascii, bpmn, chart, structurizr};

pub(super) fn render(
    source: &str,
    language: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    if language == "dbml"
        && let Some(name) = attribute(attrs, "table")
    {
        let mut html = dbml_table(source, &name)?;
        crate::disclosure::maybe_append_source(&mut html, source, language, attrs)?;
        return Ok(html);
    }
    if matches!(language, "otel-trace" | "trace-waterfall") {
        return crate::trace::render(source, language, attrs, theme);
    }

    let svg = render_diagram_svg(source, language, attrs, theme)?;
    let mut html = render_image(source, language, attrs, DiagramImage::Svg(svg))?;
    crate::disclosure::maybe_append_source(&mut html, source, language, attrs)?;
    Ok(html)
}

pub(super) fn render_svg(
    source: &str,
    language: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Option<Result<String, String>> {
    if language == "dbml" && attribute(attrs, "table").is_some() {
        return None;
    }
    if matches!(language, "otel-trace" | "trace-waterfall") {
        return crate::trace::render_svg_only(source, attrs, theme).transpose();
    }
    Some(render_diagram_svg(source, language, attrs, theme))
}

fn render_diagram_svg(
    source: &str,
    language: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    if matches!(language, "ascii-art" | "aasvg" | "ditaa" | "rfc-diagram")
        && let Some(packet) = ascii::packet(source, theme)
    {
        packet
    } else if matches!(language, "packet" | "bitfield") {
        ascii::structured_packet(source, language, attrs, theme)
    } else if let Some(diagram) = diagram_language(language) {
        chart::render_diagram(diagram, source, theme)
    } else {
        match language {
            "mermaid" => mermaid(source, theme),
            "chart" => chart::render(source, attrs, theme),
            "bpmn" => bpmn::xml(source, theme),
            "bpmn-yaml" => bpmn::yaml(source, theme),
            "structurizr" => {
                structurizr::render(source, attribute(attrs, "view").as_deref(), theme)
            }
            "protobuf" | "proto" => {
                source_diagram(source, charts_rs::SourceFormat::Protobuf, theme)
            }
            "graphql" => source_diagram(source, charts_rs::SourceFormat::GraphqlSdl, theme),
            "cargo-metadata" => {
                source_diagram(source, charts_rs::SourceFormat::CargoMetadata, theme)
            }
            "go-mod-graph" => source_diagram(source, charts_rs::SourceFormat::GoModGraph, theme),
            "package-lock" => source_diagram(source, charts_rs::SourceFormat::PackageLock, theme),
            "sql-ddl" => source_diagram(source, charts_rs::SourceFormat::SqlDdl, theme),
            "openapi" => source_diagram(source, charts_rs::SourceFormat::OpenApi, theme),
            "json-schema" => source_diagram(source, charts_rs::SourceFormat::JsonSchema, theme),
            "markdown-outline" | "markdown" | "md" => {
                source_diagram(source, charts_rs::SourceFormat::MarkdownOutline, theme)
            }
            "json-mindmap" | "json" => source_diagram(source, charts_rs::SourceFormat::Json, theme),
            _ => Err(format!("unknown diagram {language}")),
        }
    }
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

fn source_diagram(
    source: &str,
    format: charts_rs::SourceFormat,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    let normalized = if matches!(
        format,
        charts_rs::SourceFormat::OpenApi | charts_rs::SourceFormat::JsonSchema
    ) && !source
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with('{')
    {
        let value: serde_json::Value =
            crate::metadata::parse_yaml(source).map_err(|error| error.to_string())?;
        let json = serde_json::to_string(&value).map_err(|error| error.to_string())?;
        std::borrow::Cow::Owned(json)
    } else {
        std::borrow::Cow::Borrowed(source)
    };
    let diagram = charts_rs::convert_source(format, normalized.as_ref())
        .map_err(|error| error.to_string())?;
    match diagram.language {
        DiagramLanguage::Mermaid => mermaid(&diagram.source, theme),
        other => chart::render_diagram(other, &diagram.source, theme),
    }
}

fn dbml_table(source: &str, selected: &str) -> Result<String, String> {
    let schema = dbml_rs::parse_dbml_unchecked(source).map_err(|error| error.to_string())?;
    let table = schema
        .tables()
        .into_iter()
        .find(|table| {
            let name = &table.ident.name.to_string;
            let full = table
                .ident
                .schema
                .as_ref()
                .map(|schema| format!("{}.{}", schema.to_string, name));
            selected == name || full.as_deref() == Some(selected)
        })
        .ok_or_else(|| format!("DBML table {selected} was not found"))?;
    let rows = table.cols.iter().map(|column| {
        let settings = column
            .settings
            .as_ref()
            .map(|settings| {
                source
                    .get(settings.span_range.start..settings.span_range.end)
                    .unwrap_or_default()
                    .to_owned()
            })
            .unwrap_or_default();
        vec![
            column.name.to_string.clone(),
            column.r#type.raw.clone(),
            settings,
        ]
    });
    Ok(super::table(
        selected,
        &["Column", "Type", "Settings"],
        rows,
    ))
}
