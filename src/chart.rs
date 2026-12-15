// SPDX-License-Identifier: MIT OR Apache-2.0

use charts_rs::{
    BarChart, BoxPlotChart, BoxPlotSeries, Color, HeatmapChart, HistogramChart, HorizontalBarChart,
    LineChart, PieChart, RadarChart, RadarIndicator, ScatterChart, Series,
};

use crate::{
    fence::{attribute, nonempty_attr},
    metadata::parse_yaml,
};

mod advanced;
mod config;
mod diagram_theme;
mod extended;

use config::{
    Chart, ChartCommon, InputSeries, Label, LegendOption, Sample, apply_common_base, apply_y_axis,
    from_csv, nullable_scalars, optional_u32_attr, parse_legend_str, scalars,
};
pub(crate) use diagram_theme::{quote, render_diagram};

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
