// SPDX-License-Identifier: MIT OR Apache-2.0

use charts_rs::{
    BarChart, HorizontalBarChart, LineChart, PieChart, RadarChart, RadarIndicator, Series,
};
use serde::Deserialize;

use crate::metadata::parse_yaml;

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
    #[serde(alias = "labels", alias = "x")]
    categories: Vec<Label>,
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
    Named { name: String, values: Vec<f32> },
    Mapping(std::collections::BTreeMap<String, Vec<f32>>),
}

pub(crate) fn render(source: &str) -> Result<String, String> {
    let chart: Chart = if source
        .lines()
        .find(|line| !line.trim().is_empty())
        .is_some_and(|line| line.contains(',') && !line.contains(':'))
    {
        from_csv(source)?
    } else {
        parse_yaml(source).map_err(|error| error.to_string())?
    };
    let categories: Vec<String> = chart
        .categories
        .into_iter()
        .map(|label| match label {
            Label::Text(label) => label,
            Label::Number(label) => label.to_string(),
        })
        .collect();
    let mut series = Vec::new();
    for data in chart.series {
        let (name, values) = match data {
            InputSeries::Named { name, values } => (name, values),
            InputSeries::Mapping(map) if map.len() == 1 => map.into_iter().next().unwrap(),
            InputSeries::Mapping(_) => return Err("each series needs one name".into()),
        };
        if values.len() != categories.len()
            || values
                .iter()
                .any(|value| !value.is_finite() || value.abs() > 1e15)
        {
            return Err("series values must be finite, in range and match the categories".into());
        }
        series.push(Series::from((name.as_str(), values)));
    }
    if categories.is_empty() || categories.len() > 100 || series.is_empty() || series.len() > 24 {
        return Err("expected 1–100 categories and 1–24 series".into());
    }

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

    macro_rules! draw {
        ($chart:expr) => {{
            let mut plot = $chart;
            plot.title.text = chart.title;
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
                .map(|value| value.trim().parse::<f32>())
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
        categories,
        series,
    })
}
