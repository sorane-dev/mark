// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashSet},
    sync::Once,
};

use charts_rs::{
    AxisType, BarChart, BoxPlotChart, BoxPlotSeries, Bullet, BulletChart, CandlestickChart,
    CandlestickStyle, Color, DiagramLanguage, DiagramRenderOptions, FunnelChart, GanttChart,
    GanttTask, GaugeChart, HeatmapChart, HistogramChart, HorizontalBarChart, LineChart, PieChart,
    Position, RadarChart, RadarIndicator, SankeyChart, SankeyLink, SankeyNode, ScatterChart,
    Series, SunburstChart, SunburstData, TimelineChart, TimelinePeriod, TreemapChart,
    WaterfallChart, WaterfallData, YAxisConfig,
};
use serde::Deserialize;

use crate::{
    fence::{attribute, nonempty_attr},
    metadata::parse_yaml,
};

pub(crate) fn quote(label: &str) -> String {
    serde_json::to_string(label).expect("strings can be encoded")
}

pub(crate) fn render_diagram(language: DiagramLanguage, source: &str) -> Result<String, String> {
    const THEME_NAME: &str = "sorane-mark-transparent";
    static REGISTER_THEME: Once = Once::new();
    REGISTER_THEME.call_once(|| {
        let mut theme = (*charts_rs::get_theme(charts_rs::THEME_LIGHT)).clone();
        theme.background_color.a = 0;
        charts_rs::add_theme(THEME_NAME, theme);
    });

    // A theme default lets declarations such as DOT's bgcolor take precedence.
    let mut options = DiagramRenderOptions::default();
    options.theme = Some(THEME_NAME.into());
    charts_rs::render_diagram(language, source, &options).map_err(|error| error.to_string())
}

#[derive(Deserialize)]
struct Chart {
    #[serde(rename = "type", alias = "kind", alias = "chart", default)]
    kind: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default, alias = "sub_title")]
    subtitle: String,
    #[serde(default, alias = "x_label")]
    x_title: String,
    #[serde(default, alias = "y_label")]
    y_title: String,
    #[serde(default)]
    unit: String,
    #[serde(default)]
    y_min: Option<f32>,
    #[serde(default)]
    y_max: Option<f32>,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default)]
    legend: Option<LegendOption>,
    #[serde(default)]
    smooth: bool,
    #[serde(default, alias = "data_labels", alias = "labels_show")]
    show_values: bool,
    #[serde(default, alias = "labels", alias = "x")]
    categories: Vec<Label>,
    #[serde(default)]
    bins: Option<usize>,
    #[serde(default, alias = "data")]
    series: Vec<InputSeries>,
    #[serde(default)]
    value: Option<f32>,
    #[serde(default)]
    min: Option<f32>,
    #[serde(default)]
    max: Option<f32>,
    #[serde(default)]
    thresholds: Vec<f32>,
    #[serde(default)]
    sort: Option<String>,
    #[serde(default)]
    totals: Vec<String>,
    #[serde(default, alias = "stages")]
    steps: Vec<StepItem>,
    #[serde(default)]
    nodes: Vec<SankeyNodeInput>,
    #[serde(default)]
    links: Vec<SankeyLinkInput>,
    #[serde(default, alias = "tree")]
    items: Vec<HierarchyItem>,
    #[serde(default, alias = "measures")]
    bullets: Vec<BulletInput>,
    #[serde(default, alias = "ohlc")]
    candles: Vec<CandleInput>,
    #[serde(default)]
    tasks: Vec<GanttTaskInput>,
    #[serde(default)]
    now: Option<Moment>,
    #[serde(default, alias = "milestones")]
    periods: Vec<TimelinePeriodInput>,
}

#[derive(Deserialize)]
struct StepItem {
    #[serde(alias = "name")]
    label: String,
    #[serde(default)]
    value: f32,
    #[serde(default, alias = "is_total")]
    total: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SankeyNodeInput {
    Name(String),
    Detailed {
        name: String,
        #[serde(default)]
        color: Option<String>,
    },
}

#[derive(Deserialize)]
struct SankeyLinkInput {
    #[serde(alias = "from")]
    source: String,
    #[serde(alias = "to")]
    target: String,
    value: f32,
}

#[derive(Deserialize)]
struct HierarchyItem {
    #[serde(alias = "label")]
    name: String,
    #[serde(default)]
    value: Option<f32>,
    #[serde(default)]
    children: Vec<HierarchyItem>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Deserialize)]
struct BulletInput {
    #[serde(alias = "label")]
    name: String,
    value: f32,
    #[serde(default)]
    target: Option<f32>,
    #[serde(default)]
    ranges: Vec<f32>,
    #[serde(default)]
    min: Option<f32>,
    #[serde(default)]
    max: Option<f32>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Deserialize)]
struct CandleInput {
    #[serde(default, alias = "date", alias = "name")]
    label: String,
    open: f32,
    high: f32,
    low: f32,
    close: f32,
}

#[derive(Deserialize)]
struct GanttTaskInput {
    #[serde(alias = "label")]
    name: String,
    start: Moment,
    #[serde(default)]
    end: Option<Moment>,
    #[serde(default)]
    row: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    progress: Option<f32>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Moment {
    Number(f64),
    Text(String),
}

#[derive(Deserialize)]
struct TimelinePeriodInput {
    #[serde(alias = "name", alias = "period")]
    label: String,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    section: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum LegendOption {
    Show(bool),
    Position(String),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Label {
    Text(String),
    Number(serde_json::Number),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum InputSeries {
    Named {
        name: String,
        values: Vec<Option<Sample>>,
    },
    Mapping(std::collections::BTreeMap<String, Vec<Option<Sample>>>),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Sample {
    Scalar(f32),
    Tuple(Vec<f32>),
}

impl Sample {
    fn numbers(&self) -> &[f32] {
        match self {
            Self::Scalar(value) => std::slice::from_ref(value),
            Self::Tuple(tuple) => tuple,
        }
    }
}

fn scalars(samples: &[Option<Sample>]) -> Result<Vec<f32>, String> {
    samples
        .iter()
        .map(|sample| match sample {
            Some(Sample::Scalar(value)) => Ok(*value),
            Some(Sample::Tuple(_)) => Err("expected scalar series values".into()),
            None => Err("expected finite numeric values without gaps for this chart type".into()),
        })
        .collect()
}

fn nullable_scalars(samples: &[Option<Sample>]) -> Result<Vec<Option<f32>>, String> {
    samples
        .iter()
        .map(|sample| match sample {
            Some(Sample::Scalar(value)) => Ok(Some(*value)),
            Some(Sample::Tuple(_)) => Err("expected scalar series values".into()),
            None => Ok(None),
        })
        .collect()
}

fn parse_finite(value: f32, label: &str) -> Result<f32, String> {
    if value.is_finite() && value.abs() <= 1e15 {
        Ok(value)
    } else {
        Err(format!("{label} must be finite"))
    }
}

fn parse_optional_color(raw: Option<&str>) -> Result<Option<Color>, String> {
    let Some(raw) = raw.map(str::trim).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };
    crate::theme::color_literal(raw)
        .map(|hex| Some(Color::from(hex.as_str())))
        .ok_or_else(|| format!("unsupported color {raw}"))
}

fn parse_moment(moment: &Moment) -> Result<(f64, bool), String> {
    match moment {
        Moment::Number(value) => {
            if value.is_finite() && value.abs() <= 1e15 {
                Ok((*value, false))
            } else {
                Err("gantt moment numbers must be finite".into())
            }
        }
        Moment::Text(raw) => {
            let text = raw.trim();
            let (date_str, time_str) = match text.split_once(['T', 't', ' ']) {
                Some((date, time)) => (date, Some(time)),
                None => (text, None),
            };
            let (year, month, day) = parse_iso_date(date_str)?;
            let mut seconds = days_from_civil(year, month, day) as f64 * 86_400.0;
            if let Some(time_raw) = time_str {
                let time = time_raw.strip_suffix(['Z', 'z']).unwrap_or(time_raw);
                let parts: Vec<&str> = time.split(':').collect();
                if !matches!(parts.len(), 2 | 3)
                    || parts
                        .iter()
                        .any(|part| part.len() != 2 || !part.bytes().all(|b| b.is_ascii_digit()))
                {
                    return Err(format!("invalid gantt timestamp {raw}"));
                }
                let hour: u32 = parts[0]
                    .parse()
                    .map_err(|_| format!("invalid hour in {raw}"))?;
                let minute: u32 = parts[1]
                    .parse()
                    .map_err(|_| format!("invalid minute in {raw}"))?;
                let second: u32 = if parts.len() == 3 {
                    parts[2]
                        .parse()
                        .map_err(|_| format!("invalid second in {raw}"))?
                } else {
                    0
                };
                if hour > 23 || minute > 59 || second > 59 {
                    return Err(format!("invalid gantt time {raw}"));
                }
                seconds += f64::from(hour * 3_600 + minute * 60 + second);
            }
            Ok((seconds, true))
        }
    }
}

fn parse_iso_date(raw: &str) -> Result<(i64, i64, i64), String> {
    let bytes = raw.as_bytes();
    if bytes.len() != 10
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || !bytes[..4].iter().all(u8::is_ascii_digit)
        || !bytes[5..7].iter().all(u8::is_ascii_digit)
        || !bytes[8..10].iter().all(u8::is_ascii_digit)
    {
        return Err(format!("invalid gantt date {raw}"));
    }
    let year: i64 = raw[..4]
        .parse()
        .map_err(|_| format!("invalid year in {raw}"))?;
    let month: i64 = raw[5..7]
        .parse()
        .map_err(|_| format!("invalid month in {raw}"))?;
    let day: i64 = raw[8..10]
        .parse()
        .map_err(|_| format!("invalid day in {raw}"))?;
    if !(1..=12).contains(&month) {
        return Err(format!("invalid month in {raw}"));
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1..=max_day).contains(&day) {
        return Err(format!("invalid day in {raw}"));
    }
    Ok((year, month, day))
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn optional_u32_attr(attrs: &str, name: &str) -> Result<Option<u32>, String> {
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

fn parse_legend_str(raw: &str) -> Result<(Option<bool>, Option<Position>), String> {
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

fn apply_y_axis(
    y_axes: &mut Vec<YAxisConfig>,
    y_title: &str,
    y_min: Option<f32>,
    y_max: Option<f32>,
    y_formatter: Option<&str>,
) {
    if y_title.is_empty() && y_min.is_none() && y_max.is_none() && y_formatter.is_none() {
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
}

pub(crate) fn render(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    let chart: Chart = match parse_yaml(source) {
        Ok(chart) => chart,
        Err(yaml_error) => match from_csv(source) {
            Ok(chart) => chart,
            Err(csv_error) => {
                let looks_csv = source
                    .lines()
                    .find(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
                    .is_some_and(|line| line.contains(',') && !line.contains(':'));
                return Err(if looks_csv {
                    csv_error
                } else {
                    yaml_error.to_string()
                });
            }
        },
    };
    let kind = chart
        .kind
        .or_else(|| attribute(attrs, "type"))
        .unwrap_or_else(|| "column".into());
    let title = if chart.title.is_empty() {
        nonempty_attr(attrs, "title").unwrap_or_default()
    } else {
        chart.title
    };
    let subtitle = if chart.subtitle.is_empty() {
        nonempty_attr(attrs, "subtitle").unwrap_or_default()
    } else {
        chart.subtitle
    };
    let x_title = if chart.x_title.is_empty() {
        nonempty_attr(attrs, "x_title").unwrap_or_default()
    } else {
        chart.x_title
    };
    let y_title = if chart.y_title.is_empty() {
        nonempty_attr(attrs, "y_title").unwrap_or_default()
    } else {
        chart.y_title
    };
    let unit = if chart.unit.is_empty() {
        nonempty_attr(attrs, "unit").unwrap_or_default()
    } else {
        chart.unit
    };
    let attr_width = optional_u32_attr(attrs, "width")?;
    let attr_height = optional_u32_attr(attrs, "height")?;
    let width = chart.width.or(attr_width);
    let height = chart.height.or(attr_height);
    let (legend_show, legend_position) = match chart.legend {
        Some(LegendOption::Show(show)) => (Some(show), None),
        Some(LegendOption::Position(raw)) => parse_legend_str(&raw)?,
        None => match attribute(attrs, "legend") {
            Some(raw) => parse_legend_str(&raw)?,
            None => (None, None),
        },
    };
    let smooth = chart.smooth || attribute(attrs, "smooth").as_deref() == Some("true");
    let show_values = chart.show_values || attribute(attrs, "values").as_deref() == Some("true");

    for (name, val) in [("y_min", chart.y_min), ("y_max", chart.y_max)] {
        if let Some(v) = val
            && (!v.is_finite() || v.abs() > 1e15)
        {
            return Err(format!("{name} must be finite"));
        }
    }
    if let (Some(min), Some(max)) = (chart.y_min, chart.y_max)
        && min >= max
    {
        return Err("expected y_min < y_max".into());
    }
    let y_formatter = (!unit.is_empty()).then(|| {
        if unit == "%"
            || unit.starts_with('°')
            || !unit
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphanumeric())
        {
            format!("{{c}}{unit}")
        } else {
            format!("{{c}} {unit}")
        }
    });

    let categories: Vec<String> = chart
        .categories
        .into_iter()
        .map(|label| match label {
            Label::Text(label) => label,
            Label::Number(label) => label.to_string(),
        })
        .collect();
    let mut inputs = Vec::new();
    for data in chart.series {
        let (name, values) = match data {
            InputSeries::Named { name, values } => (name, values),
            InputSeries::Mapping(map) if map.len() == 1 => map.into_iter().next().unwrap(),
            InputSeries::Mapping(_) => return Err("each series needs one name".into()),
        };
        if values.is_empty()
            || values.len() > 1_000
            || values.iter().all(Option::is_none)
            || values
                .iter()
                .flatten()
                .any(|sample| sample.numbers().len() > 5)
            || values
                .iter()
                .flatten()
                .flat_map(Sample::numbers)
                .any(|value| !value.is_finite() || value.abs() > 1e15)
        {
            return Err("expected 1–1,000 finite values or tuples per series".into());
        }
        inputs.push((name, values));
    }
    if categories.len() > 100 || inputs.len() > 24 {
        return Err("expected at most 100 categories and 1–24 series".into());
    }

    let palette: Vec<_> = theme
        .into_iter()
        .flat_map(crate::Theme::chart_colors)
        .map(|color| Color::from(color.as_str()))
        .collect();
    macro_rules! draw {
        ($chart:expr) => {{
            let mut plot = $chart;
            plot.title.text = title;
            if !subtitle.is_empty() {
                plot.sub_title.text = subtitle;
            }
            if !x_title.is_empty() {
                plot.x_axis.title = x_title;
            }
            if legend_show.is_some() {
                plot.legend.show = legend_show;
            }
            if let Some(pos) = legend_position {
                plot.legend.position = Some(pos);
            }
            if show_values {
                plot.series.label.hide_overlap = true;
            }
            plot.background_color.a = 0;
            if !palette.is_empty() {
                plot.series.colors.clone_from(&palette);
            }
            if let Some(width) = width {
                plot.width = width.clamp(160, 1600) as f32;
            }
            if let Some(height) = height {
                plot.height = height.clamp(120, 1200) as f32;
            }
            plot.svg().map_err(|error| error.to_string())
        }};
    }

    match kind.as_str() {
        "waterfall" => {
            let (data, labels) = if !chart.steps.is_empty() {
                if chart.steps.len() > 100 {
                    return Err("waterfall charts support at most 100 steps".into());
                }
                let mut data = Vec::with_capacity(chart.steps.len());
                let mut labels = Vec::with_capacity(chart.steps.len());
                for step in chart.steps {
                    let label = step.label.trim().to_owned();
                    if label.is_empty() {
                        return Err("waterfall steps require non-empty labels".into());
                    }
                    let value = parse_finite(step.value, "waterfall value")?;
                    labels.push(label);
                    data.push(WaterfallData {
                        value,
                        is_total: step.total,
                    });
                }
                (data, labels)
            } else {
                if inputs.len() != 1
                    || categories.is_empty()
                    || inputs[0].1.len() != categories.len()
                {
                    return Err(
                        "waterfall charts require steps or categories with one scalar series"
                            .into(),
                    );
                }
                let total_names: HashSet<&str> = chart.totals.iter().map(String::as_str).collect();
                let values = scalars(&inputs[0].1)?;
                let data = categories
                    .iter()
                    .zip(values)
                    .map(|(label, value)| WaterfallData {
                        value,
                        is_total: total_names.contains(label.as_str()),
                    })
                    .collect();
                (data, categories)
            };
            let mut plot = if !y_title.is_empty()
                || chart.y_min.is_some()
                || chart.y_max.is_some()
                || y_formatter.is_some()
            {
                let mut axis = serde_json::Map::new();
                if !y_title.is_empty() {
                    axis.insert("axis_title".into(), serde_json::Value::String(y_title));
                }
                if let Some(min) = chart.y_min {
                    axis.insert("axis_min".into(), serde_json::json!(min));
                }
                if let Some(max) = chart.y_max {
                    axis.insert("axis_max".into(), serde_json::json!(max));
                }
                if let Some(ref fmt) = y_formatter {
                    axis.insert(
                        "axis_formatter".into(),
                        serde_json::Value::String(fmt.clone()),
                    );
                }
                let mut wf = WaterfallChart::from_json(
                    &serde_json::json!({ "y_axis_configs": [axis] }).to_string(),
                )
                .map_err(|error| error.to_string())?;
                wf.data = data;
                wf.x_axis.data = labels;
                wf
            } else {
                WaterfallChart::new(data, labels)
            };
            if !palette.is_empty() {
                plot.increase_color = palette[0];
                plot.decrease_color = palette.get(1).copied().unwrap_or(palette[0]);
                plot.total_color = palette.get(2).copied().unwrap_or(palette[0]);
            }
            plot.label_show = show_values || plot.label_show;
            return draw!(plot);
        }
        "funnel" => {
            let sort_ascending = match chart.sort.as_deref().map(str::trim) {
                None | Some("descending") => false,
                Some("ascending") => true,
                Some(other) => {
                    return Err(format!(
                        "expected sort=ascending or descending, got {other}"
                    ));
                }
            };
            let stage_pairs: Vec<(String, f32)> = if !chart.steps.is_empty() {
                if chart.steps.len() > 50 {
                    return Err("funnel charts support at most 50 stages".into());
                }
                chart
                    .steps
                    .into_iter()
                    .map(|step| {
                        let label = step.label.trim().to_owned();
                        if label.is_empty() {
                            return Err("funnel stages require non-empty labels".into());
                        }
                        let value = parse_finite(step.value, "funnel stage value")?;
                        if value < 0.0 {
                            return Err("funnel stage values must be nonnegative".into());
                        }
                        Ok((label, value))
                    })
                    .collect::<Result<Vec<_>, String>>()?
            } else if !categories.is_empty()
                && inputs.len() == 1
                && inputs[0].1.len() == categories.len()
            {
                let values = scalars(&inputs[0].1)?;
                if values.iter().any(|value| *value < 0.0) {
                    return Err("funnel stage values must be nonnegative".into());
                }
                categories.into_iter().zip(values).collect()
            } else if categories.is_empty()
                && !inputs.is_empty()
                && inputs.iter().all(|(_, values)| values.len() == 1)
            {
                inputs
                    .iter()
                    .map(|(name, values)| {
                        let value = scalars(values)?[0];
                        if value < 0.0 {
                            return Err("funnel stage values must be nonnegative".into());
                        }
                        Ok((name.clone(), value))
                    })
                    .collect::<Result<Vec<_>, String>>()?
            } else {
                return Err(
                    "funnel charts require stages/steps, categories with one series, or single-value series"
                        .into(),
                );
            };
            if stage_pairs.is_empty() || stage_pairs.iter().all(|(_, value)| *value == 0.0) {
                return Err("funnel charts require at least one positive stage value".into());
            }
            let series = stage_pairs
                .into_iter()
                .map(|(name, value)| {
                    let mut s = Series::from((name.as_str(), vec![value]));
                    s.label_show = show_values;
                    s
                })
                .collect();
            let mut plot = FunnelChart::new(series);
            plot.sort_ascending = sort_ascending;
            return draw!(plot);
        }
        "sankey" => {
            if chart.links.is_empty() || chart.links.len() > 200 {
                return Err("sankey charts require 1–200 links".into());
            }
            let mut seen_nodes = HashSet::new();
            let mut nodes = Vec::new();
            for node in chart.nodes {
                let (name, color) = match node {
                    SankeyNodeInput::Name(name) => (name, None),
                    SankeyNodeInput::Detailed { name, color } => (name, color),
                };
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Err("sankey nodes require non-empty names".into());
                }
                if !seen_nodes.insert(name.clone()) {
                    return Err(format!("duplicate sankey node {name}"));
                }
                nodes.push(SankeyNode {
                    name,
                    color: parse_optional_color(color.as_deref())?,
                });
            }
            let mut links = Vec::with_capacity(chart.links.len());
            for link in chart.links {
                let source = link.source.trim().to_owned();
                let target = link.target.trim().to_owned();
                if source.is_empty() || target.is_empty() {
                    return Err("sankey links require non-empty source and target".into());
                }
                if source == target {
                    return Err(format!("sankey links cannot self-loop on {source}"));
                }
                let value = parse_finite(link.value, "sankey link value")?;
                if value <= 0.0 {
                    return Err("sankey link values must be positive".into());
                }
                for endpoint in [&source, &target] {
                    if seen_nodes.insert(endpoint.clone()) {
                        nodes.push(SankeyNode {
                            name: endpoint.clone(),
                            color: None,
                        });
                    }
                }
                links.push(SankeyLink {
                    source,
                    target,
                    value,
                });
            }
            if nodes.len() > 64 {
                return Err("sankey charts support at most 64 nodes".into());
            }
            check_sankey_acyclic(&nodes, &links)?;
            return draw!(SankeyChart::new(nodes, links));
        }
        "treemap" | "sunburst" => {
            let mut has_children = false;
            let tree_nodes = if !chart.items.is_empty() {
                let mut count = 0usize;
                let nodes = convert_hierarchy(&chart.items, 1, &mut count, &mut has_children)?;
                if nodes.is_empty() {
                    return Err(format!("{kind} charts require at least one item"));
                }
                nodes
            } else if !categories.is_empty()
                && inputs.len() == 1
                && inputs[0].1.len() == categories.len()
            {
                let values = scalars(&inputs[0].1)?;
                if values.iter().any(|value| *value <= 0.0) {
                    return Err(format!("{kind} values must be positive"));
                }
                categories
                    .into_iter()
                    .zip(values)
                    .map(|(name, value)| SunburstData {
                        name,
                        value,
                        children: Vec::new(),
                        color: None,
                    })
                    .collect()
            } else {
                return Err(format!(
                    "{kind} charts require items or categories with one series"
                ));
            };
            if kind == "treemap" {
                let mut plot = TreemapChart::new(vec![]);
                plot.series_data = tree_nodes;
                plot.show_group_header = has_children;
                return draw!(plot);
            }
            return draw!(SunburstChart::new(tree_nodes));
        }
        "gauge" => {
            let min = chart.min.or(chart.y_min).unwrap_or(0.0);
            let max = chart.max.or(chart.y_max).unwrap_or(100.0);
            parse_finite(min, "gauge min")?;
            parse_finite(max, "gauge max")?;
            if min >= max {
                return Err("expected gauge min < max".into());
            }
            if chart.thresholds.len() > 12 {
                return Err("gauge charts support at most 12 thresholds".into());
            }
            let mut prev = min;
            for &threshold in &chart.thresholds {
                parse_finite(threshold, "gauge threshold")?;
                if threshold <= prev || threshold >= max {
                    return Err(
                        "gauge thresholds must be strictly increasing within (min, max)".into(),
                    );
                }
                prev = threshold;
            }
            let gauge_series: Vec<Series> = if let Some(value) = chart.value {
                parse_finite(value, "gauge value")?;
                let label = categories.first().map(String::as_str).unwrap_or_default();
                vec![Series::from((label, vec![value]))]
            } else if inputs.len() == 1 {
                let values = scalars(&inputs[0].1)?;
                if values.is_empty() || values.len() > 6 {
                    return Err("gauge charts support 1–6 values".into());
                }
                if values.len() == 1 {
                    let label = categories.first().unwrap_or(&inputs[0].0).as_str();
                    vec![Series::from((label, values))]
                } else {
                    values
                        .into_iter()
                        .enumerate()
                        .map(|(index, value)| {
                            let label = categories
                                .get(index)
                                .map(String::as_str)
                                .unwrap_or(inputs[0].0.as_str());
                            Series::from((label, vec![value]))
                        })
                        .collect()
                }
            } else if (2..=6).contains(&inputs.len())
                && inputs.iter().all(|(_, values)| values.len() == 1)
            {
                inputs
                    .iter()
                    .map(|(name, values)| {
                        Ok::<_, String>(Series::from((name.as_str(), scalars(values)?)))
                    })
                    .collect::<Result<_, _>>()?
            } else {
                return Err("gauge charts require a value or 1–6 scalar series".into());
            };
            let multi_ring = gauge_series.len() > 1;
            let mut plot = GaugeChart::new(gauge_series);
            plot.min = min;
            plot.max = max;
            if !chart.thresholds.is_empty() {
                plot.thresholds = chart.thresholds;
            }
            if let Some(ref fmt) = y_formatter {
                plot.value_formatter = fmt.clone();
            }
            if !palette.is_empty() {
                plot.colors.clone_from(&palette);
            }
            if multi_ring {
                plot.multi_ring = true;
            }
            return draw!(plot);
        }
        "bullet" => {
            if chart.bullets.is_empty() || chart.bullets.len() > 24 {
                return Err("bullet charts require 1–24 bullets".into());
            }
            let mut bullets = Vec::with_capacity(chart.bullets.len());
            for item in chart.bullets {
                let name = item.name.trim().to_owned();
                if name.is_empty() {
                    return Err("bullet items require non-empty names".into());
                }
                let value = parse_finite(item.value, "bullet value")?;
                let target = item
                    .target
                    .map(|v| parse_finite(v, "bullet target"))
                    .transpose()?;
                let min = item
                    .min
                    .map(|v| parse_finite(v, "bullet min"))
                    .transpose()?;
                let max = item
                    .max
                    .map(|v| parse_finite(v, "bullet max"))
                    .transpose()?;
                if let (Some(lo), Some(hi)) = (min, max)
                    && lo >= hi
                {
                    return Err("expected bullet min < max".into());
                }
                if item.ranges.len() > 8 {
                    return Err("bullet items support at most 8 qualitative ranges".into());
                }
                for &range in &item.ranges {
                    parse_finite(range, "bullet range")?;
                }
                bullets.push(Bullet {
                    name,
                    value,
                    target,
                    ranges: item.ranges,
                    min,
                    max,
                    color: parse_optional_color(item.color.as_deref())?,
                });
            }
            let mut plot = BulletChart::new(bullets);
            plot.label_show = show_values || plot.label_show;
            apply_y_axis(
                &mut plot.y_axis_configs,
                &y_title,
                chart.y_min,
                chart.y_max,
                y_formatter.as_deref(),
            );
            return draw!(plot);
        }
        "candlestick" | "ohlc" => {
            let (series_name, labels, flat) = if !chart.candles.is_empty() {
                if chart.candles.len() > 100 {
                    return Err("candlestick charts support at most 100 candles".into());
                }
                let mut labels = Vec::with_capacity(chart.candles.len());
                let mut flat = Vec::with_capacity(chart.candles.len() * 4);
                for (index, candle) in chart.candles.into_iter().enumerate() {
                    let open = parse_finite(candle.open, "candle open")?;
                    let close = parse_finite(candle.close, "candle close")?;
                    let low = parse_finite(candle.low, "candle low")?;
                    let high = parse_finite(candle.high, "candle high")?;
                    if low > open.min(close) || high < open.max(close) {
                        return Err(
                            "candle high must be >= max(open, close) and low <= min(open, close)"
                                .into(),
                        );
                    }
                    let label = if !candle.label.trim().is_empty() {
                        candle.label.trim().to_owned()
                    } else if let Some(cat) = categories.get(index) {
                        cat.clone()
                    } else {
                        (index + 1).to_string()
                    };
                    labels.push(label);
                    flat.extend([open, close, low, high]);
                }
                (kind.as_str(), labels, flat)
            } else if !categories.is_empty()
                && inputs.len() == 1
                && inputs[0].1.len() == categories.len()
            {
                let mut flat = Vec::with_capacity(categories.len() * 4);
                for sample in &inputs[0].1 {
                    let Some(sample) = sample else {
                        return Err("candlestick samples must be [open, close, low, high]".into());
                    };
                    let &[open, close, low, high] = sample.numbers() else {
                        return Err("candlestick samples must be [open, close, low, high]".into());
                    };
                    if low > open.min(close) || high < open.max(close) {
                        return Err(
                            "candle high must be >= max(open, close) and low <= min(open, close)"
                                .into(),
                        );
                    }
                    flat.extend([open, close, low, high]);
                }
                (inputs[0].0.as_str(), categories, flat)
            } else {
                return Err(
                    "candlestick charts require candles/ohlc or categories with [open, close, low, high] tuples"
                        .into(),
                );
            };
            let mut plot = CandlestickChart::new(vec![Series::from((series_name, flat))], labels);
            if kind == "ohlc" {
                plot.candlestick_style = CandlestickStyle::Ohlc;
            }
            if palette.len() >= 2 {
                plot.candlestick_up_color = palette[0];
                plot.candlestick_up_border_color = palette[0];
                plot.candlestick_down_color = palette[1];
                plot.candlestick_down_border_color = palette[1];
            }
            apply_y_axis(
                &mut plot.y_axis_configs,
                &y_title,
                chart.y_min,
                chart.y_max,
                y_formatter.as_deref(),
            );
            return draw!(plot);
        }
        "gantt" => {
            if chart.tasks.is_empty() || chart.tasks.len() > 100 {
                return Err("gantt charts require 1–100 tasks".into());
            }
            let mut mode: Option<bool> = None;
            let mut check_mode = |is_time: bool| -> Result<(), String> {
                if let Some(expected) = mode
                    && expected != is_time
                {
                    return Err(
                        "gantt tasks and `now` must consistently use dates or numbers".into(),
                    );
                }
                mode = Some(is_time);
                Ok(())
            };
            let mut tasks = Vec::with_capacity(chart.tasks.len());
            for item in chart.tasks {
                let name = item.name.trim().to_owned();
                if name.is_empty() {
                    return Err("gantt tasks require non-empty names".into());
                }
                let (start, start_time) = parse_moment(&item.start)?;
                check_mode(start_time)?;
                let end = match item.end.as_ref() {
                    Some(end_moment) => {
                        let (end, end_time) = parse_moment(end_moment)?;
                        check_mode(end_time)?;
                        if end < start {
                            return Err(format!("gantt task {name} has end before start"));
                        }
                        end
                    }
                    None => start,
                };
                if let Some(progress) = item.progress
                    && (!progress.is_finite() || !(0.0..=1.0).contains(&progress))
                {
                    return Err(format!(
                        "gantt task {name} progress must be between 0 and 1"
                    ));
                }
                tasks.push(GanttTask {
                    name,
                    start,
                    end,
                    row: item.row.filter(|text| !text.trim().is_empty()),
                    category: item.category.filter(|text| !text.trim().is_empty()),
                    progress: item.progress,
                    color: parse_optional_color(item.color.as_deref())?,
                });
            }
            let now = match chart.now.as_ref() {
                Some(now_moment) => {
                    let (now_val, now_time) = parse_moment(now_moment)?;
                    check_mode(now_time)?;
                    Some(now_val)
                }
                None => None,
            };
            let mut plot = GanttChart::new(tasks);
            if !mode.unwrap_or(false) {
                plot.x_axis.kind = AxisType::Value;
            }
            plot.now = now;
            return draw!(plot);
        }
        "timeline" => {
            if chart.periods.is_empty() || chart.periods.len() > 40 {
                return Err("timeline charts require 1–40 periods".into());
            }
            let mut periods = Vec::with_capacity(chart.periods.len());
            for item in chart.periods {
                let label = item.label.trim().to_owned();
                if label.is_empty() {
                    return Err("timeline periods require non-empty labels".into());
                }
                if item.events.len() > 20 {
                    return Err("timeline periods support at most 20 events".into());
                }
                periods.push(TimelinePeriod {
                    label,
                    events: item.events,
                    section: item.section.filter(|text| !text.trim().is_empty()),
                    color: parse_optional_color(item.color.as_deref())?,
                });
            }
            let mut plot = TimelineChart::new(periods);
            plot.title.text = title;
            if !subtitle.is_empty() {
                plot.sub_title.text = subtitle;
            }
            if legend_show.is_some() {
                plot.legend.show = legend_show;
            }
            if let Some(pos) = legend_position {
                plot.legend.position = Some(pos);
            }
            plot.background_color.a = 0;
            if !palette.is_empty() {
                plot.series.colors.clone_from(&palette);
            }
            if let Some(width) = width {
                plot.width = width.clamp(160, 1600) as f32;
            }
            plot.height = match height {
                Some(height) => height.clamp(120, 1200) as f32,
                None => plot.natural_height().clamp(120.0, 1200.0),
            };
            return plot.svg().map_err(|error| error.to_string());
        }
        _ => {}
    }

    if inputs.is_empty() {
        return Err("expected at most 100 categories and 1–24 series".into());
    }

    match kind.as_str() {
        "scatter" => {
            let series = inputs
                .iter()
                .map(|(name, samples)| {
                    let mut points = Vec::with_capacity(samples.len() * 2);
                    for sample in samples {
                        let Some(sample) = sample else {
                            return Err("scatter points must be [x, y] pairs");
                        };
                        let [x, y] = sample.numbers() else {
                            return Err("scatter points must be [x, y] pairs");
                        };
                        points.extend([*x, *y]);
                    }
                    let mut s = Series::from((name.as_str(), points));
                    s.label_show = show_values;
                    Ok(s)
                })
                .collect::<Result<_, _>>()?;
            let mut plot = ScatterChart::new(series);
            apply_y_axis(
                &mut plot.y_axis_configs,
                &y_title,
                chart.y_min,
                chart.y_max,
                y_formatter.as_deref(),
            );
            return draw!(plot);
        }
        "histogram" => {
            let series = inputs
                .iter()
                .map(|(name, samples)| {
                    let mut s = Series::from((name.as_str(), scalars(samples)?));
                    s.label_show = show_values;
                    Ok::<_, String>(s)
                })
                .collect::<Result<_, _>>()?;
            let mut plot = HistogramChart::new(series);
            if let Some(bins) = chart.bins {
                if !(1..=100).contains(&bins) {
                    return Err("expected 1–100 histogram bins".into());
                }
                plot.bin_count = bins;
            }
            apply_y_axis(
                &mut plot.y_axis_configs,
                &y_title,
                chart.y_min,
                chart.y_max,
                y_formatter.as_deref(),
            );
            return draw!(plot);
        }
        _ => {}
    }

    if categories.is_empty()
        || inputs
            .iter()
            .any(|(_, values)| values.len() != categories.len())
    {
        return Err("series values must match the chart categories".into());
    }
    if kind == "boxplot" || kind == "box-plot" {
        let series = inputs
            .into_iter()
            .map(|(name, samples)| {
                let data = samples
                    .iter()
                    .map(|sample| {
                        let Some(sample) = sample else {
                            return Err("box plots require [min, q1, median, q3, max]");
                        };
                        let values: [f32; 5] = sample
                            .numbers()
                            .try_into()
                            .map_err(|_| "box plots require [min, q1, median, q3, max]")?;
                        if !values.is_sorted() {
                            return Err("box plot statistics must be ordered");
                        }
                        Ok(values)
                    })
                    .collect::<Result<_, _>>()?;
                Ok::<_, &str>(BoxPlotSeries {
                    name,
                    data,
                    index: None,
                })
            })
            .collect::<Result<_, _>>()?;
        let mut plot = BoxPlotChart::new(series, categories);
        apply_y_axis(
            &mut plot.y_axis_configs,
            &y_title,
            chart.y_min,
            chart.y_max,
            y_formatter.as_deref(),
        );
        return draw!(plot);
    }
    if kind == "heatmap" {
        let mut rows = Vec::with_capacity(inputs.len());
        let mut cells = Vec::with_capacity(inputs.len() * categories.len());
        for (name, samples) in inputs {
            rows.push(name);
            let offset = cells.len();
            cells.extend(
                scalars(&samples)?
                    .into_iter()
                    .enumerate()
                    .map(|(index, value)| (offset + index, value)),
            );
        }
        let (min, max) = cells.iter().fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(min, max), &(_, value)| (min.min(value), max.max(value)),
        );
        let mut plot = HeatmapChart::new(cells, categories, rows);
        if palette.len() >= 2 {
            plot.heatmap_series.colors.clone_from(&palette);
        }
        plot.heatmap_series.min = min;
        plot.heatmap_series.max = if min == max {
            max + max.abs().max(1.0) / 2.0
        } else {
            max
        };
        return draw!(plot);
    }

    let percent = matches!(
        kind.as_str(),
        "percent-stacked-column"
            | "100%-stacked-column"
            | "percent-stacked-bar"
            | "100%-stacked-bar"
    );
    let require_complete =
        percent || matches!(kind.as_str(), "pie" | "doughnut" | "donut" | "radar");
    let mut series = inputs
        .iter()
        .map(|(name, samples)| {
            let mut s = if require_complete {
                Series::from((name.as_str(), scalars(samples)?))
            } else {
                Series::from((name.as_str(), nullable_scalars(samples)?))
            };
            s.label_show = show_values;
            Ok::<_, String>(s)
        })
        .collect::<Result<Vec<_>, _>>()?;

    if percent {
        for index in 0..categories.len() {
            let total: f32 = series.iter().filter_map(|series| series.data[index]).sum();
            if total <= 0.0
                || series
                    .iter()
                    .any(|series| series.data[index].is_some_and(|value| value < 0.0))
            {
                return Err(
                    "100% stacks require nonnegative values and a positive total in every category"
                        .into(),
                );
            }
            for series in &mut series {
                series.data[index] = series.data[index].map(|value| value / total * 100.0);
            }
        }
    }
    if kind.contains("stacked") {
        for series in &mut series {
            series.stack = Some("total".into());
        }
    }

    match kind.as_str() {
        "column"
        | "clustered-column"
        | "stacked-column"
        | "percent-stacked-column"
        | "100%-stacked-column" => {
            let mut plot = BarChart::new(series, categories);
            apply_y_axis(
                &mut plot.y_axis_configs,
                &y_title,
                chart.y_min,
                chart.y_max,
                y_formatter.as_deref(),
            );
            draw!(plot)
        }
        "bar" | "clustered-bar" | "stacked-bar" | "percent-stacked-bar" | "100%-stacked-bar" => {
            let mut plot = HorizontalBarChart::new(series, categories);
            apply_y_axis(
                &mut plot.y_axis_configs,
                &y_title,
                chart.y_min,
                chart.y_max,
                y_formatter.as_deref(),
            );
            draw!(plot)
        }
        "line" | "stacked-line" | "area" | "stacked-area" => {
            let mut plot = LineChart::new(series, categories);
            plot.series.fill = kind.ends_with("area");
            plot.series.smooth = smooth;
            apply_y_axis(
                &mut plot.y_axis_configs,
                &y_title,
                chart.y_min,
                chart.y_max,
                y_formatter.as_deref(),
            );
            draw!(plot)
        }
        "pie" | "doughnut" | "donut" => {
            if series.len() != 1
                || series[0].data.iter().flatten().any(|value| *value < 0.0)
                || series[0].data.iter().flatten().all(|value| *value == 0.0)
            {
                return Err(
                    "pie and doughnut charts need one nonnegative series with a positive total"
                        .into(),
                );
            }
            let slices = categories
                .into_iter()
                .zip(&series[0].data)
                .map(|(name, value)| {
                    let mut s = Series::from((name.as_str(), vec![*value]));
                    s.label_show = show_values;
                    s
                })
                .collect();
            let mut plot = PieChart::new(slices);
            plot.rose_type = Some(false);
            plot.inner_radius = if kind == "pie" { 0.0 } else { 30.0 };
            draw!(plot)
        }
        "radar" => {
            if categories.len() < 3
                || series
                    .iter()
                    .any(|series| series.data.iter().flatten().any(|value| *value < 0.0))
            {
                return Err("radar charts require at least three nonnegative categories".into());
            }
            let indicators = categories
                .into_iter()
                .enumerate()
                .map(|(index, name)| RadarIndicator {
                    name,
                    max: series
                        .iter()
                        .filter_map(|series| series.data[index])
                        .fold(1.0_f32, f32::max),
                    ..Default::default()
                })
                .collect();
            draw!(RadarChart::new(series, indicators))
        }
        _ => Err(format!("unsupported chart type {kind}")),
    }
}

fn check_sankey_acyclic(nodes: &[SankeyNode], links: &[SankeyLink]) -> Result<(), String> {
    let index: BTreeMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(idx, node)| (node.name.as_str(), idx))
        .collect();
    let mut adj = vec![Vec::new(); nodes.len()];
    for link in links {
        let from = index[link.source.as_str()];
        let to = index[link.target.as_str()];
        adj[from].push(to);
    }
    let mut state = vec![0_u8; nodes.len()];
    for start in 0..nodes.len() {
        if state[start] == 0 && has_cycle(start, &adj, &mut state) {
            return Err("sankey links must form an acyclic graph".into());
        }
    }
    Ok(())
}

fn has_cycle(node: usize, adj: &[Vec<usize>], state: &mut [u8]) -> bool {
    state[node] = 1;
    for &next in &adj[node] {
        if state[next] == 1 || (state[next] == 0 && has_cycle(next, adj, state)) {
            return true;
        }
    }
    state[node] = 2;
    false
}

fn convert_hierarchy(
    items: &[HierarchyItem],
    depth: usize,
    count: &mut usize,
    has_children: &mut bool,
) -> Result<Vec<SunburstData>, String> {
    if depth > 8 {
        return Err("hierarchy chart nesting exceeds 8 levels".into());
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        *count += 1;
        if *count > 256 {
            return Err("hierarchy charts support at most 256 items".into());
        }
        let name = item.name.trim().to_owned();
        if name.is_empty() {
            return Err("hierarchy items require non-empty names".into());
        }
        let color = parse_optional_color(item.color.as_deref())?;
        let children = convert_hierarchy(&item.children, depth + 1, count, has_children)?;
        let value = if children.is_empty() {
            let value = item
                .value
                .ok_or_else(|| format!("leaf item {name} requires a value"))?;
            parse_finite(value, "hierarchy item value")?;
            if value <= 0.0 {
                return Err(format!("leaf item {name} value must be positive"));
            }
            value
        } else {
            *has_children = true;
            if let Some(value) = item.value {
                parse_finite(value, "hierarchy item value")?;
                if value < 0.0 {
                    return Err("hierarchy item values must be nonnegative".into());
                }
            }
            children.iter().map(|child| child.value).sum()
        };
        out.push(SunburstData {
            name,
            value,
            children,
            color,
        });
    }
    Ok(out)
}

fn from_csv(source: &str) -> Result<Chart, String> {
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
    })
}
