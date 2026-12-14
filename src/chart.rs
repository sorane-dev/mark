// SPDX-License-Identifier: MIT OR Apache-2.0

use std::sync::Once;

use charts_rs::{
    BarChart, BoxPlotChart, BoxPlotSeries, Color, DiagramLanguage, DiagramRenderOptions,
    HeatmapChart, HistogramChart, HorizontalBarChart, LineChart, PieChart, RadarChart,
    RadarIndicator, ScatterChart, Series,
};
use serde::Deserialize;

use crate::metadata::parse_yaml;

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
    #[serde(rename = "type", alias = "kind", alias = "chart", default = "column")]
    kind: String,
    #[serde(default)]
    title: String,
    #[serde(default)]
    width: Option<u32>,
    #[serde(default)]
    height: Option<u32>,
    #[serde(default, alias = "labels", alias = "x")]
    categories: Vec<Label>,
    #[serde(default)]
    bins: Option<usize>,
    #[serde(alias = "data")]
    series: Vec<InputSeries>,
}

fn column() -> String {
    "column".into()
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
    Named { name: String, values: Vec<Sample> },
    Mapping(std::collections::BTreeMap<String, Vec<Sample>>),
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

fn scalars(samples: &[Sample]) -> Result<Vec<f32>, String> {
    samples
        .iter()
        .map(|sample| match sample {
            Sample::Scalar(value) => Ok(*value),
            Sample::Tuple(_) => Err("expected scalar series values".into()),
        })
        .collect()
}

pub(crate) fn render(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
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
            || values.iter().any(|sample| sample.numbers().len() > 5)
            || values
                .iter()
                .flat_map(Sample::numbers)
                .any(|value| !value.is_finite() || value.abs() > 1e15)
        {
            return Err("expected 1–1,000 finite values or tuples per series".into());
        }
        inputs.push((name, values));
    }
    if categories.len() > 100 || inputs.is_empty() || inputs.len() > 24 {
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
            plot.title.text = chart.title;
            plot.background_color.a = 0;
            if !palette.is_empty() {
                plot.series.colors.clone_from(&palette);
            }
            if let Some(width) = chart.width {
                plot.width = width.clamp(160, 1600) as f32;
            }
            if let Some(height) = chart.height {
                plot.height = height.clamp(120, 1200) as f32;
            }
            plot.svg().map_err(|error| error.to_string())
        }};
    }

    match chart.kind.as_str() {
        "scatter" => {
            let series = inputs
                .iter()
                .map(|(name, samples)| {
                    let mut points = Vec::with_capacity(samples.len() * 2);
                    for sample in samples {
                        let [x, y] = sample.numbers() else {
                            return Err("scatter points must be [x, y] pairs");
                        };
                        points.extend([*x, *y]);
                    }
                    Ok(Series::from((name.as_str(), points)))
                })
                .collect::<Result<_, _>>()?;
            return draw!(ScatterChart::new(series));
        }
        "histogram" => {
            let series = inputs
                .iter()
                .map(|(name, samples)| {
                    Ok::<_, String>(Series::from((name.as_str(), scalars(samples)?)))
                })
                .collect::<Result<_, _>>()?;
            let mut plot = HistogramChart::new(series);
            if let Some(bins) = chart.bins {
                if !(1..=100).contains(&bins) {
                    return Err("expected 1–100 histogram bins".into());
                }
                plot.bin_count = bins;
            }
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
    if chart.kind == "boxplot" || chart.kind == "box-plot" {
        let series = inputs
            .into_iter()
            .map(|(name, samples)| {
                let data = samples
                    .iter()
                    .map(|sample| {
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
        return draw!(BoxPlotChart::new(series, categories));
    }
    if chart.kind == "heatmap" {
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
    let mut series = inputs
        .iter()
        .map(|(name, samples)| Ok::<_, String>(Series::from((name.as_str(), scalars(samples)?))))
        .collect::<Result<Vec<_>, _>>()?;

    let percent = matches!(
        chart.kind.as_str(),
        "percent-stacked-column"
            | "100%-stacked-column"
            | "percent-stacked-bar"
            | "100%-stacked-bar"
    );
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
    if chart.kind.contains("stacked") {
        for series in &mut series {
            series.stack = Some("total".into());
        }
    }

    match chart.kind.as_str() {
        "column"
        | "clustered-column"
        | "stacked-column"
        | "percent-stacked-column"
        | "100%-stacked-column" => draw!(BarChart::new(series, categories)),
        "bar" | "clustered-bar" | "stacked-bar" | "percent-stacked-bar" | "100%-stacked-bar" => {
            draw!(HorizontalBarChart::new(series, categories))
        }
        "line" | "stacked-line" | "area" | "stacked-area" => {
            let mut plot = LineChart::new(series, categories);
            plot.series.fill = chart.kind.ends_with("area");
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
                .map(|(name, value)| Series::from((name.as_str(), vec![*value])))
                .collect();
            let mut plot = PieChart::new(slices);
            plot.rose_type = Some(false);
            plot.inner_radius = if chart.kind == "pie" { 0.0 } else { 30.0 };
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
        _ => Err(format!("unsupported chart type {}", chart.kind)),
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
                .map(|value| value.trim().parse::<f32>().map(Sample::Scalar))
                .collect::<Result<_, _>>()
                .map_err(|error| error.to_string())?;
            Ok::<_, String>(InputSeries::Named { name, values })
        })
        .collect::<Result<_, _>>()?;
    Ok(Chart {
        kind: column(),
        title: String::new(),
        width: None,
        height: None,
        bins: None,
        categories,
        series,
    })
}
