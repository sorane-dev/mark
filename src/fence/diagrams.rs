// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, sync::OnceLock};

use charts_rs::DiagramLanguage;
use oxmaid::{Diagram, RenderOptions, config::Value};

use super::{DiagramImage, attribute, render_image};
use crate::{ascii, bpmn, chart, structurizr};

mod labels;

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

fn normalize_svg(svg: String) -> String {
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

fn mermaid(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    static DEFAULT_OPTIONS: OnceLock<RenderOptions> = OnceLock::new();
    let themed = theme.filter(|t| {
        t.color("primary").is_some()
            || t.color("surface_subtle").is_some()
            || t.color("text").is_some()
    });
    let custom_options = themed.map(|t| {
        let mut opts = RenderOptions::default();
        if let Some(primary) = t.color("primary") {
            opts.theme.node_stroke = primary.to_owned();
            opts.theme.cluster_stroke = primary.to_owned();
        }
        if let Some(subtle) = t.color("surface_subtle") {
            opts.theme.node_fill = subtle.to_owned();
            opts.theme.cluster_fill = subtle.to_owned();
            opts.theme.edge_label_background = subtle.to_owned();
        }
        if let Some(ink) = t.color("text") {
            opts.theme.text = ink.to_owned();
            opts.theme.line = ink.to_owned();
        }
        opts
    });
    let options = custom_options
        .as_ref()
        .unwrap_or_else(|| DEFAULT_OPTIONS.get_or_init(RenderOptions::default));

    let mut diagram = oxmaid::parse_with(source, options)
        .or_else(|error| labels::retry(source, options).ok_or(error))
        .map_err(|error| error.to_string())?;
    if let Diagram::Flowchart(chart) = &mut diagram {
        labels::preserve_node_labels(chart);
    }
    if let Some(t) = themed
        && let Some(config) = diagram_config_mut(&mut diagram)
    {
        let vars = map_value(
            map_value(config.raw.get_or_insert_with(empty_map))
                .entry("themeVariables".into())
                .or_insert_with(empty_map),
        );
        let has_user_primary_color = vars.contains_key("primaryColor");
        let has_user_primary_border = vars.contains_key("primaryBorderColor");
        let insert_if_absent = |map: &mut BTreeMap<String, Value>, key: &str, val: &str| {
            map.entry(key.into())
                .or_insert_with(|| Value::Str(val.to_owned()));
        };
        if let Some(subtle) = t.color("surface_subtle") {
            if !has_user_primary_color {
                insert_if_absent(vars, "mainBkg", subtle);
                insert_if_absent(vars, "actorBkg", subtle);
            }
            insert_if_absent(vars, "primaryColor", subtle);
            insert_if_absent(vars, "clusterBkg", subtle);
            insert_if_absent(vars, "compositeBackground", subtle);
        } else if let Some(primary) = t.color("primary") {
            insert_if_absent(vars, "primaryColor", primary);
        }
        if let Some(primary) = t.color("primary") {
            if !has_user_primary_border {
                insert_if_absent(vars, "nodeBorder", primary);
                insert_if_absent(vars, "actorBorder", primary);
            }
            insert_if_absent(vars, "primaryBorderColor", primary);
            insert_if_absent(vars, "clusterBorder", primary);
        }
        if let Some(ink) = t.color("text") {
            insert_if_absent(vars, "textColor", ink);
            insert_if_absent(vars, "primaryTextColor", ink);
            insert_if_absent(vars, "lineColor", ink);
            insert_if_absent(vars, "actorTextColor", ink);
            insert_if_absent(vars, "signalColor", ink);
            insert_if_absent(vars, "signalTextColor", ink);
        }
    }

    if let Some((config, section)) = match &mut diagram {
        Diagram::Wardley(map) => Some((&mut map.config, "wardley")),
        Diagram::XYChart(chart) => Some((&mut chart.config, "xyChart")),
        _ => None,
    } {
        let vars = config
            .raw
            .as_ref()
            .and_then(|raw| raw.get("themeVariables"));
        let has_background = vars.is_some_and(|vars| {
            let background = vars
                .get(section)
                .and_then(|group| group.get("backgroundColor"));
            background.is_some_and(|value| !matches!(value, Value::Null))
                || (section == "wardley"
                    && vars
                        .get("background")
                        .is_some_and(|value| !matches!(value, Value::Null)))
        });
        if !has_background {
            let vars = map_value(config.raw.get_or_insert_with(empty_map))
                .entry("themeVariables".into())
                .or_insert_with(empty_map);
            let group = map_value(vars)
                .entry(section.into())
                .or_insert_with(empty_map);
            map_value(group).insert("backgroundColor".into(), Value::Str("transparent".into()));
        }
    }
    let zenuml_background = if let Diagram::ZenUml(zen) = &diagram {
        let explicit = zen
            .sequence
            .config
            .raw
            .as_ref()
            .and_then(|raw| raw.get("themeVariables"))
            .and_then(|vars| {
                vars.get("zenuml")
                    .and_then(|group| group.get("backgroundColor"))
                    .or_else(|| {
                        vars.get("sequence")
                            .and_then(|group| group.get("backgroundColor"))
                    })
                    .or_else(|| vars.get("backgroundColor"))
                    .or_else(|| vars.get("background"))
            })
            .and_then(|value| match value {
                Value::Str(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
                _ => None,
            });
        Some(explicit)
    } else {
        None
    };

    let mut svg = diagram.to_svg(options);
    if let Some(explicit_bg) = zenuml_background {
        svg = normalize_zenuml_svg(svg, explicit_bg.as_deref(), themed);
    }
    let needs_fix = (svg.contains("<br>") || svg.contains("&nbsp;") || svg.contains("xlink:"))
        && super::parse_xml(&svg, 32_768).is_err();
    Ok(if needs_fix { normalize_svg(svg) } else { svg })
}

fn normalize_zenuml_svg(
    mut svg: String,
    explicit_bg: Option<&str>,
    themed: Option<&crate::Theme>,
) -> String {
    let border = themed.and_then(|t| t.color("primary")).unwrap_or("#666");
    let box_fill = themed
        .and_then(|t| t.color("surface_subtle"))
        .unwrap_or("#fff");
    let frame_fill = match explicit_bg {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("transparent") {
                "none".to_owned()
            } else {
                crate::theme::color_literal(trimmed).unwrap_or_else(|| "none".to_owned())
            }
        }
        None => "none".to_owned(),
    };

    let outer_rule = ".zenuml .frame-border-outer { fill: #666; }";
    let inner_rule = ".zenuml .frame-border-inner, .zenuml .participant-box { fill: #fff; }";
    let outer_replacement = ".zenuml .frame-border-outer { fill: none; }";
    let inner_replacement = format!(
        ".zenuml .frame-border-inner {{ fill: {frame_fill}; stroke: {border}; stroke-width: 1; }}\n.zenuml .participant-box {{ fill: {box_fill}; }}"
    );

    let replaced_outer = svg.contains(outer_rule);
    if replaced_outer {
        svg = svg.replacen(outer_rule, outer_replacement, 1);
    }
    let replaced_inner = svg.contains(inner_rule);
    if replaced_inner {
        svg = svg.replacen(inner_rule, &inner_replacement, 1);
    }

    let mut extra_css = String::new();
    if !replaced_outer {
        extra_css.push('\n');
        extra_css.push_str(outer_replacement);
    }
    if !replaced_inner {
        extra_css.push('\n');
        extra_css.push_str(&inner_replacement);
    }
    if let Some(t) = themed {
        use std::fmt::Write as _;
        if let Some(ink) = t.color("text") {
            let _ = write!(
                extra_css,
                "\n.zenuml, .zenuml .seq-number {{ color: {ink}; fill: {ink}; }}\n\
                 .zenuml .participant-icon, .zenuml .message-line, .zenuml .return-line {{ stroke: {ink}; }}\n\
                 .zenuml .arrow-head {{ fill: {ink}; stroke: {ink}; }}"
            );
        }
        if let Some(primary) = t.color("primary") {
            let _ = write!(
                extra_css,
                "\n.zenuml .frame-header-line, .zenuml .lifeline, .zenuml .participant-box, \
                 .zenuml .fragment-border, .zenuml .group-outline, .zenuml .occurrence {{ stroke: {primary}; }}"
            );
        }
        if let Some(subtle) = t.color("surface_subtle") {
            let _ = write!(extra_css, "\n.zenuml .occurrence {{ fill: {subtle}; }}");
        }
    }
    if !extra_css.is_empty()
        && let Some(pos) = svg.find("</style>")
    {
        svg.insert_str(pos, &extra_css);
    }
    svg
}

fn diagram_config_mut(diagram: &mut Diagram) -> Option<&mut oxmaid::config::DiagramConfig> {
    Some(match diagram {
        Diagram::Flowchart(d) => &mut d.config,
        Diagram::Sequence(d) => &mut d.config,
        Diagram::ZenUml(d) => &mut d.sequence.config,
        Diagram::Class(d) => &mut d.config,
        Diagram::Wardley(d) => &mut d.config,
        Diagram::Mindmap(d) => &mut d.config,
        Diagram::Agentflow(d) => &mut d.graph.config,
        Diagram::EventModeling(d) => &mut d.config,
        Diagram::Block(d) => &mut d.config,
        Diagram::Railroad(d) => &mut d.config,
        Diagram::GitGraph(d) => &mut d.config,
        Diagram::UseCase(d) => &mut d.config,
        Diagram::Cynefin(d) => &mut d.config,
        Diagram::Architecture(d) => &mut d.config,
        Diagram::Ishikawa(d) => &mut d.config,
        Diagram::C4(d) => &mut d.config,
        Diagram::Treemap(d) => &mut d.config,
        Diagram::Requirement(d) => &mut d.config,
        Diagram::State(d) => &mut d.config,
        Diagram::Er(d) => &mut d.config,
        Diagram::TreeView(d) => &mut d.config,
        Diagram::Sankey(d) => &mut d.config,
        Diagram::Gantt(d) => &mut d.config,
        Diagram::Venn(d) => &mut d.config,
        Diagram::Timeline(d) => &mut d.config,
        Diagram::Journey(d) => &mut d.config,
        Diagram::Kanban(d) => &mut d.config,
        Diagram::XYChart(d) => &mut d.config,
        Diagram::Radar(d) => &mut d.config,
        Diagram::Quadrant(d) => &mut d.config,
        Diagram::Packet(d) => &mut d.config,
        Diagram::Pie(d) => &mut d.config,
        _ => return None,
    })
}

fn empty_map() -> Value {
    Value::Map(BTreeMap::new())
}

fn map_value(value: &mut Value) -> &mut BTreeMap<String, Value> {
    if !matches!(value, Value::Map(_)) {
        *value = empty_map();
    }
    let Value::Map(map) = value else {
        unreachable!()
    };
    map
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
