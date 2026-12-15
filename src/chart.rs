// SPDX-License-Identifier: MIT OR Apache-2.0

use std::sync::Once;

use charts_rs::{
    BarChart, BoxPlotChart, BoxPlotSeries, Color, DiagramLanguage, DiagramRenderOptions,
    HeatmapChart, HistogramChart, HorizontalBarChart, LineChart, PieChart, Position, RadarChart,
    RadarIndicator, ScatterChart, Series, YAxisConfig,
};
use serde::Deserialize;

use crate::{
    fence::{attribute, nonempty_attr},
    metadata::parse_yaml,
};

mod advanced;
mod extended;

use advanced::{CalendarDayInput, StatItemInput, WordCloudInput};
use extended::{
    BulletInput, CandleInput, GanttTaskInput, HierarchyItem, LinkInput, Moment, NodeInput,
    StepItem, TimelinePeriodInput,
};

pub(crate) fn quote(label: &str) -> String {
    serde_json::to_string(label).expect("strings can be encoded")
}

pub(crate) fn render_diagram(
    language: DiagramLanguage,
    source: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    const BASE_THEME_NAME: &str = "sorane-mark-transparent";
    static REGISTER_THEME: Once = Once::new();
    REGISTER_THEME.call_once(|| {
        let mut theme = (*charts_rs::get_theme(charts_rs::THEME_LIGHT)).clone();
        theme.background_color.a = 0;
        charts_rs::add_theme(BASE_THEME_NAME, theme);
    });

    let theme_name = match theme {
        Some(t)
            if !t.chart_colors().is_empty()
                || t.color("text").is_some()
                || t.color("primary").is_some()
                || t.color("surface_subtle").is_some()
                || t.is_dark() =>
        {
            let dark = t.is_dark();
            let mut hash = 0xcbf2_9ce4_8422_2325_u64;
            let mut mix = |tag: &str, value: &str| {
                for b in tag.bytes() {
                    hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
                }
                hash = (hash ^ u64::from(b':')).wrapping_mul(0x0100_0000_01b3);
                for b in value.bytes() {
                    hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
                }
                hash = (hash ^ u64::from(b';')).wrapping_mul(0x0100_0000_01b3);
            };
            if dark {
                mix("mode", "dark");
            }
            for c in t.chart_colors() {
                mix("chart", c);
            }
            for role in ["text", "primary", "surface_subtle"] {
                if let Some(v) = t.color(role) {
                    mix(role, v);
                }
            }
            let name = format!("sorane-mark-t-{hash:016x}");
            let base_theme = if dark {
                charts_rs::THEME_DARK
            } else {
                charts_rs::THEME_LIGHT
            };
            let mut custom = (*charts_rs::get_theme(base_theme)).clone();
            custom.background_color.a = 0;
            if !t.chart_colors().is_empty() {
                custom.series.colors = t
                    .chart_colors()
                    .iter()
                    .map(|c| Color::from(c.as_str()))
                    .collect();
            } else if let Some(primary) = t.color("primary")
                && !custom.series.colors.is_empty()
            {
                custom.series.colors[0] = Color::from(primary);
            }
            if let Some(ink) = t.color("text") {
                let c = Color::from(ink);
                custom.title.font.color = c;
                custom.sub_title.font.color = c;
                custom.legend.font.color = c;
                custom.x_axis.font.color = c;
                custom.y_axis.font.color = c;
            }
            if let Some(primary) = t.color("primary") {
                let c = Color::from(primary);
                custom.x_axis.stroke_color = c;
                custom.table_border_color = c;
            }
            if let Some(subtle) = t.color("surface_subtle") {
                custom.table_header_color = Color::from(subtle);
            }
            charts_rs::add_theme(&name, custom);
            name
        }
        _ => BASE_THEME_NAME.to_owned(),
    };

    // A theme default lets declarations such as DOT's bgcolor take precedence.
    let mut options = DiagramRenderOptions::default();
    options.theme = Some(theme_name);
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
    nodes: Vec<NodeInput>,
    #[serde(default)]
    links: Vec<LinkInput>,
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
    #[serde(default)]
    start_date: Option<String>,
    #[serde(default)]
    end_date: Option<String>,
    #[serde(default, alias = "entries", alias = "dates", alias = "calendar")]
    days: Vec<CalendarDayInput>,
    #[serde(default, alias = "stats", alias = "metrics", alias = "kpis")]
    cards: Vec<StatItemInput>,
    #[serde(default)]
    columns: Option<usize>,
    #[serde(default)]
    sparkline_type: Option<String>,
    #[serde(default)]
    link_gradient: Option<bool>,
    #[serde(default)]
    link_opacity: Option<f32>,
    #[serde(default)]
    start_angle: Option<f32>,
    #[serde(default)]
    orient: Option<String>,
    #[serde(default)]
    layout: Option<String>,
    #[serde(default)]
    edge_shape: Option<String>,
    #[serde(default)]
    category_axis: Option<String>,
    #[serde(default)]
    round_cap: Option<bool>,
    #[serde(default, alias = "tags", alias = "terms")]
    words: Vec<WordCloudInput>,
    #[serde(default)]
    seed: Option<u64>,
}

pub(super) struct ChartCommon {
    pub(super) kind: String,
    pub(super) title: String,
    pub(super) subtitle: String,
    pub(super) x_title: String,
    pub(super) y_title: String,
    pub(super) y_min: Option<f32>,
    pub(super) y_max: Option<f32>,
    pub(super) y_formatter: Option<String>,
    pub(super) width: Option<u32>,
    pub(super) height: Option<u32>,
    pub(super) legend_show: Option<bool>,
    pub(super) legend_position: Option<Position>,
    pub(super) show_values: bool,
    pub(super) palette: Vec<Color>,
    pub(super) theme_primary: Option<Color>,
    pub(super) theme_text: Option<Color>,
    pub(super) theme_surface_subtle: Option<Color>,
    pub(super) is_dark: bool,
}

impl ChartCommon {
    pub(super) fn y_axis_text(&self) -> Option<Color> {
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
pub(super) enum Sample {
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

pub(super) fn scalars(samples: &[Option<Sample>]) -> Result<Vec<f32>, String> {
    samples
        .iter()
        .map(|sample| match sample {
            Some(Sample::Scalar(value)) => Ok(*value),
            Some(Sample::Tuple(_)) => Err("expected scalar series values".into()),
            None => Err("expected finite numeric values without gaps for this chart type".into()),
        })
        .collect()
}

pub(super) fn nullable_scalars(samples: &[Option<Sample>]) -> Result<Vec<Option<f32>>, String> {
    samples
        .iter()
        .map(|sample| match sample {
            Some(Sample::Scalar(value)) => Ok(Some(*value)),
            Some(Sample::Tuple(_)) => Err("expected scalar series values".into()),
            None => Ok(None),
        })
        .collect()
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

pub(super) fn apply_common_base(base: &mut charts_rs::ChartBase, common: ChartCommon) {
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

pub(super) fn apply_y_axis(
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
    let theme_color = |role: &str| theme.and_then(|t| t.color(role)).map(Color::from);
    let common = ChartCommon {
        kind,
        title,
        subtitle,
        x_title,
        y_title,
        y_min: chart.y_min,
        y_max: chart.y_max,
        y_formatter,
        width,
        height,
        legend_show,
        legend_position,
        show_values,
        palette,
        theme_primary: theme_color("primary"),
        theme_text: theme_color("text"),
        theme_surface_subtle: theme_color("surface_subtle"),
        is_dark: theme.is_some_and(crate::Theme::is_dark),
    };

    if extended::is_extended_kind(&common.kind) {
        return extended::render(
            extended::ExtendedInput {
                sort: chart.sort,
                totals: chart.totals,
                steps: chart.steps,
                nodes: chart.nodes,
                links: chart.links,
                items: chart.items,
                value: chart.value,
                min: chart.min,
                max: chart.max,
                thresholds: chart.thresholds,
                bullets: chart.bullets,
                candles: chart.candles,
                tasks: chart.tasks,
                now: chart.now,
                periods: chart.periods,
            },
            categories,
            &inputs,
            common,
        );
    }

    if advanced::is_advanced_kind(&common.kind) {
        return advanced::render(
            advanced::AdvancedInput {
                start_date: chart.start_date,
                end_date: chart.end_date,
                min: chart.min,
                max: chart.max,
                thresholds: chart.thresholds,
                days: chart.days,
                cards: chart.cards,
                items: chart.items,
                columns: chart.columns,
                sparkline_type: chart.sparkline_type,
                nodes: chart.nodes,
                links: chart.links,
                link_gradient: chart.link_gradient,
                link_opacity: chart.link_opacity,
                start_angle: chart.start_angle,
                orient: chart.orient,
                layout: chart.layout,
                edge_shape: chart.edge_shape,
                category_axis: chart.category_axis,
                round_cap: chart.round_cap,
                words: chart.words,
                seed: chart.seed,
            },
            categories,
            &inputs,
            common,
        );
    }

    macro_rules! draw {
        ($chart:expr) => {{
            let mut plot = $chart;
            apply_common_base(&mut plot, common);
            plot.svg().map_err(|error| error.to_string())
        }};
    }

    if inputs.is_empty() {
        return Err("expected at most 100 categories and 1–24 series".into());
    }

    match common.kind.as_str() {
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
                    s.label_show = common.show_values;
                    Ok(s)
                })
                .collect::<Result<_, _>>()?;
            let mut plot = ScatterChart::new(series);
            apply_y_axis(
                &mut plot.y_axis_configs,
                &common.y_title,
                common.y_min,
                common.y_max,
                common.y_formatter.as_deref(),
                common.y_axis_text(),
            );
            return draw!(plot);
        }
        "histogram" => {
            let series = inputs
                .iter()
                .map(|(name, samples)| {
                    let mut s = Series::from((name.as_str(), scalars(samples)?));
                    s.label_show = common.show_values;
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
                &common.y_title,
                common.y_min,
                common.y_max,
                common.y_formatter.as_deref(),
                common.y_axis_text(),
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
    if common.kind == "boxplot" || common.kind == "box-plot" {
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
            &common.y_title,
            common.y_min,
            common.y_max,
            common.y_formatter.as_deref(),
            common.y_axis_text(),
        );
        return draw!(plot);
    }
    if common.kind == "heatmap" {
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
        if common.palette.len() >= 2 {
            plot.heatmap_series.colors.clone_from(&common.palette);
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
        common.kind.as_str(),
        "percent-stacked-column"
            | "100%-stacked-column"
            | "percent-stacked-bar"
            | "100%-stacked-bar"
    );
    let require_complete =
        percent || matches!(common.kind.as_str(), "pie" | "doughnut" | "donut" | "radar");
    let mut series = inputs
        .iter()
        .map(|(name, samples)| {
            let mut s = if require_complete {
                Series::from((name.as_str(), scalars(samples)?))
            } else {
                Series::from((name.as_str(), nullable_scalars(samples)?))
            };
            s.label_show = common.show_values;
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
    if common.kind.contains("stacked") {
        for series in &mut series {
            series.stack = Some("total".into());
        }
    }

    match common.kind.as_str() {
        "column"
        | "clustered-column"
        | "stacked-column"
        | "percent-stacked-column"
        | "100%-stacked-column" => {
            let mut plot = BarChart::new(series, categories);
            apply_y_axis(
                &mut plot.y_axis_configs,
                &common.y_title,
                common.y_min,
                common.y_max,
                common.y_formatter.as_deref(),
                common.y_axis_text(),
            );
            draw!(plot)
        }
        "bar" | "clustered-bar" | "stacked-bar" | "percent-stacked-bar" | "100%-stacked-bar" => {
            let mut plot = HorizontalBarChart::new(series, categories);
            apply_y_axis(
                &mut plot.y_axis_configs,
                &common.y_title,
                common.y_min,
                common.y_max,
                common.y_formatter.as_deref(),
                common.y_axis_text(),
            );
            draw!(plot)
        }
        "line" | "stacked-line" | "area" | "stacked-area" => {
            let mut plot = LineChart::new(series, categories);
            plot.series.fill = common.kind.ends_with("area");
            plot.series.smooth = smooth;
            apply_y_axis(
                &mut plot.y_axis_configs,
                &common.y_title,
                common.y_min,
                common.y_max,
                common.y_formatter.as_deref(),
                common.y_axis_text(),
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
                    s.label_show = common.show_values;
                    s
                })
                .collect();
            let mut plot = PieChart::new(slices);
            plot.rose_type = Some(false);
            plot.inner_radius = if common.kind == "pie" { 0.0 } else { 30.0 };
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
        _ => Err(format!("unsupported chart type {}", common.kind)),
    }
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
