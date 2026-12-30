// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, HashSet};

use charts_rs::{Color, Position, Series, YAxisConfig};
use serde::Deserialize;

use crate::fence::optional_uint_attr;

use super::advanced::{CalendarDayInput, StatItemInput, WordCloudInput};
use super::extended::{
    BulletInput, CandleInput, GanttTaskInput, HierarchyItem, Moment, StepItem, TimelinePeriodInput,
};

#[derive(Default, Deserialize)]
pub(super) struct Chart {
    #[serde(rename = "type", alias = "kind", alias = "chart", default)]
    pub(super) kind: Option<String>,
    #[serde(default)]
    pub(super) title: String,
    #[serde(default, alias = "sub_title")]
    pub(super) subtitle: String,
    #[serde(default, alias = "x_label")]
    pub(super) x_title: String,
    #[serde(default, alias = "y_label")]
    pub(super) y_title: String,
    #[serde(default)]
    pub(super) unit: String,
    #[serde(default)]
    pub(super) y_min: Option<f32>,
    #[serde(default)]
    pub(super) y_max: Option<f32>,
    #[serde(default)]
    pub(super) width: Option<u32>,
    #[serde(default)]
    pub(super) height: Option<u32>,
    #[serde(default)]
    pub(super) legend: Option<LegendOption>,
    #[serde(default)]
    pub(super) smooth: bool,
    #[serde(default, alias = "data_labels", alias = "labels_show")]
    pub(super) show_values: bool,
    #[serde(default, alias = "labels", alias = "x")]
    pub(super) categories: Vec<Label>,
    #[serde(default)]
    pub(super) bins: Option<usize>,
    #[serde(default, alias = "data")]
    pub(super) series: Vec<InputSeries>,
    #[serde(default)]
    pub(super) value: Option<f32>,
    #[serde(default)]
    pub(super) min: Option<f32>,
    #[serde(default)]
    pub(super) max: Option<f32>,
    #[serde(default)]
    pub(super) thresholds: Vec<f32>,
    #[serde(default)]
    pub(super) sort: Option<String>,
    #[serde(default)]
    pub(super) totals: Vec<String>,
    #[serde(default, alias = "stages")]
    pub(super) steps: Vec<StepItem>,
    #[serde(default)]
    pub(super) nodes: Vec<NodeInput>,
    #[serde(default)]
    pub(super) links: Vec<LinkInput>,
    #[serde(default, alias = "tree")]
    pub(super) items: Vec<HierarchyItem>,
    #[serde(default, alias = "measures")]
    pub(super) bullets: Vec<BulletInput>,
    #[serde(default, alias = "ohlc")]
    pub(super) candles: Vec<CandleInput>,
    #[serde(default)]
    pub(super) tasks: Vec<GanttTaskInput>,
    #[serde(default)]
    pub(super) now: Option<Moment>,
    #[serde(default, alias = "milestones")]
    pub(super) periods: Vec<TimelinePeriodInput>,
    #[serde(default)]
    pub(super) start_date: Option<String>,
    #[serde(default)]
    pub(super) end_date: Option<String>,
    #[serde(default, alias = "entries", alias = "dates", alias = "calendar")]
    pub(super) days: Vec<CalendarDayInput>,
    #[serde(default, alias = "stats", alias = "metrics", alias = "kpis")]
    pub(super) cards: Vec<StatItemInput>,
    #[serde(default)]
    pub(super) columns: Option<usize>,
    #[serde(default)]
    pub(super) sparkline_type: Option<String>,
    #[serde(default)]
    pub(super) link_gradient: Option<bool>,
    #[serde(default)]
    pub(super) link_opacity: Option<f32>,
    #[serde(default)]
    pub(super) start_angle: Option<f32>,
    #[serde(default)]
    pub(super) orient: Option<String>,
    #[serde(default)]
    pub(super) layout: Option<String>,
    #[serde(default)]
    pub(super) edge_shape: Option<String>,
    #[serde(default)]
    pub(super) category_axis: Option<String>,
    #[serde(default)]
    pub(super) round_cap: Option<bool>,
    #[serde(default, alias = "tags", alias = "terms")]
    pub(super) words: Vec<WordCloudInput>,
    #[serde(default)]
    pub(super) seed: Option<u64>,
}

pub(in crate::chart) struct ChartCommon {
    pub(in crate::chart) kind: String,
    pub(in crate::chart) title: String,
    pub(in crate::chart) subtitle: String,
    pub(in crate::chart) x_title: String,
    pub(in crate::chart) y_title: String,
    pub(in crate::chart) y_min: Option<f32>,
    pub(in crate::chart) y_max: Option<f32>,
    pub(in crate::chart) y_formatter: Option<String>,
    pub(in crate::chart) width: Option<u32>,
    pub(in crate::chart) height: Option<u32>,
    pub(in crate::chart) legend_show: Option<bool>,
    pub(in crate::chart) legend_position: Option<Position>,
    pub(in crate::chart) show_values: bool,
    pub(in crate::chart) palette: Vec<Color>,
    pub(in crate::chart) theme_primary: Option<Color>,
    pub(in crate::chart) theme_text: Option<Color>,
    pub(in crate::chart) theme_surface_subtle: Option<Color>,
    pub(in crate::chart) theme_font_family: Option<String>,
    pub(in crate::chart) is_dark: bool,
}

impl ChartCommon {
    pub(in crate::chart) fn y_axis_text(&self) -> Option<Color> {
        self.theme_text.or_else(|| {
            self.is_dark.then(|| {
                charts_rs::get_theme(charts_rs::THEME_DARK)
                    .y_axis
                    .font
                    .color
            })
        })
    }

    pub(in crate::chart) fn apply_y_axis(&self, y_axes: &mut Vec<YAxisConfig>) {
        apply_y_axis(
            y_axes,
            &self.y_title,
            self.y_min,
            self.y_max,
            self.y_formatter.as_deref(),
            self.y_axis_text(),
        );
    }
}

macro_rules! draw_chart {
    ($chart:expr, $common:expr) => {{
        let mut plot = $chart;
        let font_family = $common.theme_font_family.clone();
        $crate::chart::config::apply_common_base(&mut plot, $common);
        plot.svg()
            .map(|svg| $crate::chart::cjk_svg::fix_cjk_chart_svg(svg, font_family.as_deref()))
            .map_err(|error| error.to_string())
    }};
}
pub(in crate::chart) use draw_chart;

#[derive(Deserialize)]
#[serde(untagged)]
pub(in crate::chart) enum NodeInput {
    Name(String),
    Detailed {
        name: String,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        value: Option<f32>,
        #[serde(default)]
        category: Option<usize>,
    },
}

#[derive(Deserialize)]
pub(in crate::chart) struct LinkInput {
    #[serde(alias = "from")]
    pub(in crate::chart) source: String,
    #[serde(alias = "to")]
    pub(in crate::chart) target: String,
    #[serde(default)]
    pub(in crate::chart) value: Option<f32>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum LegendOption {
    Show(bool),
    Position(String),
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Label {
    Text(String),
    Number(serde_json::Number),
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum InputSeries {
    Named {
        name: String,
        values: Vec<Option<Sample>>,
    },
    Mapping(BTreeMap<String, Vec<Option<Sample>>>),
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(in crate::chart) enum Sample {
    Scalar(f32),
    Tuple(Vec<f32>),
}

impl Sample {
    pub(super) fn numbers(&self) -> &[f32] {
        match self {
            Self::Scalar(value) => std::slice::from_ref(value),
            Self::Tuple(tuple) => tuple,
        }
    }
}

pub(in crate::chart) fn scalars(samples: &[Option<Sample>]) -> Result<Vec<f32>, String> {
    samples
        .iter()
        .map(|sample| match sample {
            Some(Sample::Scalar(value)) => Ok(*value),
            Some(Sample::Tuple(_)) => Err("expected scalar series values".into()),
            None => Err("expected finite numeric values without gaps for this chart type".into()),
        })
        .collect()
}

pub(in crate::chart) fn nullable_scalars(
    samples: &[Option<Sample>],
) -> Result<Vec<Option<f32>>, String> {
    samples
        .iter()
        .map(|sample| match sample {
            Some(Sample::Scalar(value)) => Ok(Some(*value)),
            Some(Sample::Tuple(_)) => Err("expected scalar series values".into()),
            None => Ok(None),
        })
        .collect()
}

pub(super) fn optional_u32_attr(attrs: &str, name: &str) -> Result<Option<u32>, String> {
    optional_uint_attr(attrs, name, || format!("expected integer {name} attribute"))
}

pub(in crate::chart) fn parse_finite(value: f32, label: &str) -> Result<f32, String> {
    if value.is_finite() && value.abs() <= 1e15 {
        Ok(value)
    } else {
        Err(format!("{label} must be finite"))
    }
}

pub(in crate::chart) fn parse_optional_color(raw: Option<&str>) -> Result<Option<Color>, String> {
    let Some(raw) = trimmed_nonempty(raw) else {
        return Ok(None);
    };
    crate::theme::color_literal(raw)
        .map(|hex| Some(Color::from(hex.as_str())))
        .ok_or_else(|| format!("unsupported color {raw}"))
}

pub(in crate::chart) fn trimmed_nonempty(raw: Option<&str>) -> Option<&str> {
    raw.map(str::trim).filter(|s| !s.is_empty())
}

pub(in crate::chart) fn parse_enum_opt<T: Copy>(
    raw: Option<&str>,
    label: &str,
    allowed: &[(&str, T)],
) -> Result<Option<T>, String> {
    let Some(raw) = trimmed_nonempty(raw) else {
        return Ok(None);
    };
    allowed
        .iter()
        .find(|(name, _)| raw.eq_ignore_ascii_case(name))
        .map(|(_, value)| Some(*value))
        .ok_or_else(|| format!("unsupported {label} {raw}"))
}

pub(in crate::chart) fn single_category_series<'a>(
    categories: &[String],
    inputs: &'a [(String, Vec<Option<Sample>>)],
) -> Option<(&'a str, &'a [Option<Sample>])> {
    (!categories.is_empty() && inputs.len() == 1 && inputs[0].1.len() == categories.len())
        .then(|| (inputs[0].0.as_str(), inputs[0].1.as_slice()))
}

pub(in crate::chart) fn build_series(
    inputs: &[(String, Vec<Option<Sample>>)],
    require_complete: bool,
    show_values: bool,
    stacked: bool,
) -> Result<Vec<Series>, String> {
    inputs
        .iter()
        .map(|(name, samples)| {
            let mut s = if require_complete {
                Series::from((name.as_str(), scalars(samples)?))
            } else {
                Series::from((name.as_str(), nullable_scalars(samples)?))
            };
            s.label_show = show_values;
            if stacked {
                s.stack = Some("total".into());
            }
            Ok(s)
        })
        .collect()
}

pub(in crate::chart) struct NetworkSpec<'a> {
    pub(in crate::chart) kind: &'static str,
    pub(in crate::chart) allow_self_loop: bool,
    pub(in crate::chart) missing_link_value_err: Option<&'static str>,
    pub(in crate::chart) require_positive_link_value: bool,
    pub(in crate::chart) node_categories: Option<&'a [String]>,
}

pub(in crate::chart) struct ParsedNode {
    pub(in crate::chart) name: String,
    pub(in crate::chart) color: Option<Color>,
    pub(in crate::chart) value: f32,
    pub(in crate::chart) category: Option<usize>,
}

pub(in crate::chart) struct ParsedLink {
    pub(in crate::chart) source: String,
    pub(in crate::chart) target: String,
    pub(in crate::chart) value: f32,
}

pub(in crate::chart) fn parse_network(
    input_nodes: Vec<NodeInput>,
    input_links: Vec<LinkInput>,
    spec: NetworkSpec<'_>,
) -> Result<(Vec<ParsedNode>, Vec<ParsedLink>), String> {
    let mut seen_nodes = HashSet::new();
    let mut nodes = Vec::new();
    for node in input_nodes {
        let (name, color, value, category) = match node {
            NodeInput::Name(name) => (name, None, None, None),
            NodeInput::Detailed {
                name,
                color,
                value,
                category,
            } => (name, color, value, category),
        };
        let name = name.trim().to_owned();
        if name.is_empty() {
            return Err(format!("{} nodes require non-empty names", spec.kind));
        }
        if !seen_nodes.insert(name.clone()) {
            return Err(format!("duplicate {} node {name}", spec.kind));
        }
        let node_value = if let Some(cats) = spec.node_categories {
            let v = match value {
                Some(v) => {
                    let finite = parse_finite(v, "graph node value")?;
                    if finite < 0.0 {
                        return Err("graph node values must be nonnegative".into());
                    }
                    finite
                }
                None => 0.0,
            };
            if let Some(idx) = category
                && !cats.is_empty()
                && idx >= cats.len()
            {
                return Err(format!(
                    "{} node {name} category {idx} is out of range",
                    spec.kind
                ));
            }
            v
        } else {
            0.0
        };
        nodes.push(ParsedNode {
            name,
            color: parse_optional_color(color.as_deref())?,
            value: node_value,
            category: spec.node_categories.is_some().then_some(category).flatten(),
        });
    }
    let mut links = Vec::with_capacity(input_links.len());
    for link in input_links {
        let source = link.source.trim().to_owned();
        let target = link.target.trim().to_owned();
        if source.is_empty() || target.is_empty() {
            return Err(format!(
                "{} links require non-empty source and target",
                spec.kind
            ));
        }
        if !spec.allow_self_loop && source == target {
            return Err(format!("{} links cannot self-loop on {source}", spec.kind));
        }
        let value = match link.value {
            Some(raw_value) => {
                let value = parse_finite(raw_value, &format!("{} link value", spec.kind))?;
                if spec.require_positive_link_value {
                    if value <= 0.0 {
                        return Err(format!("{} link values must be positive", spec.kind));
                    }
                } else if value < 0.0 {
                    return Err(format!("{} link values must be nonnegative", spec.kind));
                }
                value
            }
            None => match spec.missing_link_value_err {
                Some(err) => return Err(err.to_owned()),
                None => 0.0,
            },
        };
        for endpoint in [&source, &target] {
            if seen_nodes.insert(endpoint.clone()) {
                nodes.push(ParsedNode {
                    name: endpoint.clone(),
                    color: None,
                    value: 0.0,
                    category: None,
                });
            }
        }
        links.push(ParsedLink {
            source,
            target,
            value,
        });
    }
    if nodes.len() > 64 {
        return Err(format!("{} charts support at most 64 nodes", spec.kind));
    }
    Ok((nodes, links))
}

pub(super) fn parse_legend_str(raw: &str) -> Result<(Option<bool>, Option<Position>), String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "show" => Ok((Some(true), None)),
        "false" | "none" | "hide" => Ok((Some(false), None)),
        "top" => Ok((Some(true), Some(Position::Top))),
        "bottom" => Ok((Some(true), Some(Position::Bottom))),
        "left" => Ok((Some(true), Some(Position::Left))),
        "right" => Ok((Some(true), Some(Position::Right))),
        _ => Err(format!("unsupported legend setting {raw}")),
    }
}

pub(in crate::chart) fn apply_common_base(base: &mut charts_rs::ChartBase, common: ChartCommon) {
    base.title.text = common.title;
    if !common.subtitle.is_empty() {
        base.sub_title.text = common.subtitle;
    }
    if !common.x_title.is_empty() {
        base.x_axis.title = common.x_title;
    }
    if common.is_dark {
        let dark = charts_rs::get_theme(charts_rs::THEME_DARK);
        base.is_light = false;
        base.title.font.color = dark.title.font.color;
        base.sub_title.font.color = dark.sub_title.font.color;
        base.legend.font.color = dark.legend.font.color;
        base.x_axis.font.color = dark.x_axis.font.color;
        base.x_axis.stroke_color = dark.x_axis.stroke_color;
        base.grid.stroke_color = dark.grid.stroke_color;
        base.series.label.font.color = dark.series.label.font.color;
    }
    if let Some(ink) = common.theme_text {
        base.title.font.color = ink;
        base.sub_title.font.color = ink;
        base.legend.font.color = ink;
        base.x_axis.font.color = ink;
        if common.is_dark {
            base.series.label.font.color = ink;
        }
    }
    if common.legend_show.is_some() {
        base.legend.show = common.legend_show;
    }
    if let Some(pos) = common.legend_position {
        base.legend.position = Some(pos);
    }
    if common.show_values {
        base.series.label.hide_overlap = true;
    }
    base.background_color.a = 0;
    if !common.palette.is_empty() {
        base.series.colors.clone_from(&common.palette);
    }
    if let Some(width) = common.width {
        base.width = width.clamp(160, 1600) as f32;
    }
    if let Some(height) = common.height {
        base.height = height.clamp(120, 1200) as f32;
    }
}

fn apply_y_axis(
    y_axes: &mut Vec<YAxisConfig>,
    y_title: &str,
    y_min: Option<f32>,
    y_max: Option<f32>,
    y_formatter: Option<&str>,
    theme_text: Option<Color>,
) {
    if y_title.is_empty()
        && y_min.is_none()
        && y_max.is_none()
        && y_formatter.is_none()
        && theme_text.is_none()
    {
        return;
    }
    if y_axes.is_empty() {
        y_axes.push(YAxisConfig::default());
    }
    let axis = &mut y_axes[0];
    if !y_title.is_empty() {
        axis.title = Some(y_title.to_owned());
    }
    if y_min.is_some() {
        axis.min = y_min;
    }
    if y_max.is_some() {
        axis.max = y_max;
    }
    if let Some(formatter) = y_formatter {
        axis.formatter = Some(formatter.to_owned());
    }
    if let Some(ink) = theme_text {
        for axis in y_axes.iter_mut() {
            axis.font.color = ink;
        }
    }
}

pub(super) fn from_csv(source: &str) -> Result<Chart, String> {
    let mut csv = csv::Reader::from_reader(source.as_bytes());
    let categories = csv
        .headers()
        .map_err(|error| error.to_string())?
        .iter()
        .skip(1)
        .map(|label| Label::Text(label.to_owned()))
        .collect();
    let series = csv
        .records()
        .map(|row| {
            let row = row.map_err(|error| error.to_string())?;
            let name = row.get(0).ok_or("missing series name")?.trim().to_owned();
            let values = row
                .iter()
                .skip(1)
                .map(|value| {
                    let trimmed = value.trim();
                    if trimmed.is_empty() {
                        Ok(None)
                    } else {
                        trimmed
                            .parse::<f32>()
                            .map(|v| Some(Sample::Scalar(v)))
                            .map_err(|error| error.to_string())
                    }
                })
                .collect::<Result<_, _>>()?;
            Ok::<_, String>(InputSeries::Named { name, values })
        })
        .collect::<Result<_, _>>()?;
    Ok(Chart {
        categories,
        series,
        ..Default::default()
    })
}
