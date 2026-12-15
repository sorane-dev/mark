// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use charts_rs::{Color, Position, YAxisConfig};
use serde::Deserialize;

use crate::fence::attribute;

use super::advanced::{CalendarDayInput, StatItemInput, WordCloudInput};
use super::extended::{
    BulletInput, CandleInput, GanttTaskInput, HierarchyItem, LinkInput, Moment, NodeInput,
    StepItem, TimelinePeriodInput,
};

#[derive(Deserialize)]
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
    let Some(value) = attribute(attrs, name) else {
        return Ok(None);
    };
    value
        .bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| value.parse::<u32>().ok())
        .flatten()
        .map(Some)
        .ok_or_else(|| format!("expected integer {name} attribute"))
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

pub(in crate::chart) fn apply_y_axis(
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
        kind: None,
        title: String::new(),
        subtitle: String::new(),
        x_title: String::new(),
        y_title: String::new(),
        unit: String::new(),
        y_min: None,
        y_max: None,
        width: None,
        height: None,
        legend: None,
        smooth: false,
        show_values: false,
        bins: None,
        categories,
        series,
        value: None,
        min: None,
        max: None,
        thresholds: Vec::new(),
        sort: None,
        totals: Vec::new(),
        steps: Vec::new(),
        nodes: Vec::new(),
        links: Vec::new(),
        items: Vec::new(),
        bullets: Vec::new(),
        candles: Vec::new(),
        tasks: Vec::new(),
        now: None,
        periods: Vec::new(),
        start_date: None,
        end_date: None,
        days: Vec::new(),
        cards: Vec::new(),
        columns: None,
        sparkline_type: None,
        link_gradient: None,
        link_opacity: None,
        start_angle: None,
        orient: None,
        layout: None,
        edge_shape: None,
        category_axis: None,
        round_cap: None,
        words: Vec::new(),
        seed: None,
    })
}
