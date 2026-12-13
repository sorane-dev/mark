// SPDX-License-Identifier: MIT OR Apache-2.0

use charts_rs::{DiagramLanguage, DiagramRenderOptions};

use super::{DiagramImage, attribute, render_image};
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
        return dbml_table(source, &name);
    }

    let svg = if matches!(language, "ascii-art" | "aasvg" | "ditaa" | "rfc-diagram")
        && let Some(packet) = ascii::packet(source)
    {
        packet
    } else if let Some(diagram) = diagram_language(language) {
        let mut options = DiagramRenderOptions::default();
        options.allow_links = false;
        charts_rs::render_diagram(diagram, source, &options).map_err(|error| error.to_string())
    } else {
        match language {
            "mermaid" => oxmaid::render(source).map_err(|error| error.to_string()),
            "chart" => chart::render(source, theme),
            "bpmn" => bpmn::xml(source),
            "bpmn-yaml" => bpmn::yaml(source),
            "structurizr" => structurizr::render(source, attribute(attrs, "view").as_deref()),
            "protobuf" | "proto" => source_diagram(source, charts_rs::SourceFormat::Protobuf),
            "graphql" => source_diagram(source, charts_rs::SourceFormat::GraphqlSdl),
            _ => return Err(format!("unknown diagram {language}")),
        }
    }?;
    render_image(source, language, attrs, DiagramImage::Svg(svg))
}

pub(super) fn normalize_svg(svg: String) -> String {
    // Oxmaid emits HTML line breaks and named spaces inside some SVG labels.
    // SVG served as an image uses XML syntax for both.
    let mut svg = svg.replace("<br>", "<br/>").replace("&nbsp;", "&#160;");
    if svg.starts_with("<svg ")
        && svg
            .split_once('>')
            .is_some_and(|(root, _)| !root.contains("xmlns:xlink"))
        && svg.contains("xlink:")
    {
        svg.insert_str(4, r#" xmlns:xlink="http://www.w3.org/1999/xlink""#);
    }
    svg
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
