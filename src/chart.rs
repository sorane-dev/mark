// SPDX-License-Identifier: MIT OR Apache-2.0

#[cfg(feature = "diagrams")]
use charts_rs::{
    BarChart, BoxPlotChart, BoxPlotSeries, Color, HeatmapChart, HistogramChart, HorizontalBarChart,
    LineChart, PieChart, RadarChart, RadarIndicator, ScatterChart, Series,
};

#[cfg(feature = "diagrams")]
use crate::{
    fence::{attribute, nonempty_attr},
    metadata::parse_yaml,
};

#[cfg(feature = "diagrams")]
mod advanced;
pub(crate) mod cjk_svg;
#[cfg(feature = "diagrams")]
mod config;
mod diagram_theme;
#[cfg(feature = "diagrams")]
mod extended;

#[cfg(feature = "diagrams")]
use config::{
    Chart, ChartCommon, InputSeries, Label, LegendOption, Sample, build_series, draw_chart,
    from_csv, optional_u32_attr, parse_finite, parse_legend_str, scalars,
};
#[cfg(feature = "diagrams")]
pub(crate) use diagram_theme::quote;
pub(crate) use diagram_theme::render_diagram;

#[cfg(feature = "diagrams")]
struct ParsedChartInput {
    chart: Chart,
    categories: Vec<String>,
    inputs: Vec<(String, Vec<Option<Sample>>)>,
    common: ChartCommon,
    legend_position_raw: Option<String>,
    unit: String,
    smooth: bool,
    palette_strings: Vec<String>,
}

#[cfg(feature = "diagrams")]
fn parse_input(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<ParsedChartInput, String> {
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
        .clone()
        .or_else(|| attribute(attrs, "type"))
        .unwrap_or_else(|| "column".into());
    let fill_attr = |val: &str, attr: &str| {
        if val.is_empty() {
            nonempty_attr(attrs, attr).unwrap_or_default()
        } else {
            val.to_owned()
        }
    };
    let title = fill_attr(&chart.title, "title");
    let subtitle = fill_attr(&chart.subtitle, "subtitle");
    let x_title = fill_attr(&chart.x_title, "x_title");
    let y_title = fill_attr(&chart.y_title, "y_title");
    let unit = fill_attr(&chart.unit, "unit");
    let attr_width = optional_u32_attr(attrs, "width")?;
    let attr_height = optional_u32_attr(attrs, "height")?;
    let width = chart.width.or(attr_width);
    let height = chart.height.or(attr_height);
    let legend_position_raw = match &chart.legend {
        Some(LegendOption::Position(raw)) => Some(raw.clone()),
        Some(LegendOption::Show(_)) => None,
        None => attribute(attrs, "legend"),
    };
    let (legend_show, legend_position) = match &chart.legend {
        Some(LegendOption::Show(show)) => (Some(*show), None),
        Some(LegendOption::Position(raw)) => parse_legend_str(raw)?,
        None => match attribute(attrs, "legend") {
            Some(raw) => parse_legend_str(&raw)?,
            None => (None, None),
        },
    };
    let smooth = chart.smooth || attribute(attrs, "smooth").as_deref() == Some("true");
    let show_values = chart.show_values || attribute(attrs, "values").as_deref() == Some("true");

    for (name, val) in [("y_min", chart.y_min), ("y_max", chart.y_max)] {
        if let Some(v) = val {
            parse_finite(v, name)?;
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
        .iter()
        .map(|label| match label {
            Label::Text(label) => label.clone(),
            Label::Number(label) => label.to_string(),
        })
        .collect();
    let mut chart = chart;
    let mut inputs = Vec::new();
    for data in std::mem::take(&mut chart.series) {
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

    let palette_strings: Vec<String> = theme
        .into_iter()
        .flat_map(crate::Theme::chart_colors)
        .cloned()
        .collect();
    let palette: Vec<_> = palette_strings
        .iter()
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
        theme_font_family: theme.and_then(crate::Theme::font_family).map(str::to_owned),
        is_dark: theme.is_some_and(crate::Theme::is_dark),
    };
    Ok(ParsedChartInput {
        chart,
        categories,
        inputs,
        common,
        legend_position_raw,
        unit,
        smooth,
        palette_strings,
    })
}

/// Parse a `chart` fence (YAML or CSV) into a structured [`crate::ChartSpec`] for native OOXML
/// chart generation or custom renderers.
#[cfg(feature = "diagrams")]
pub fn parse_chart_spec(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<crate::fence_blocks::ChartSpec, crate::FenceError> {
    parse_spec(source, attrs, theme).map_err(|message| crate::FenceError {
        language: "chart".into(),
        message,
    })
}

#[cfg(feature = "diagrams")]
pub(crate) fn parse_spec(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<crate::fence_blocks::ChartSpec, String> {
    let parsed = parse_input(source, attrs, theme)?;
    let opt = |s: String| (!s.trim().is_empty()).then_some(s);
    let series = parsed
        .inputs
        .into_iter()
        .enumerate()
        .map(|(idx, (name, samples))| {
            let mut values = Vec::with_capacity(samples.len());
            let mut tuples = Vec::new();
            let mut has_tuple = false;
            for sample in &samples {
                match sample {
                    None => {
                        values.push(None);
                    }
                    Some(Sample::Scalar(v)) => {
                        values.push(Some(f64::from(*v)));
                    }
                    Some(Sample::Tuple(nums)) => {
                        has_tuple = true;
                        values.push(nums.first().map(|v| f64::from(*v)));
                        tuples.push(nums.iter().map(|v| f64::from(*v)).collect());
                    }
                }
            }
            if !has_tuple {
                tuples.clear();
            }
            let color = parsed
                .palette_strings
                .get(idx % parsed.palette_strings.len().max(1))
                .cloned();
            crate::fence_blocks::ChartSeriesSpec {
                name,
                values,
                tuples,
                color,
            }
        })
        .collect();
    Ok(crate::fence_blocks::ChartSpec {
        kind: parsed.common.kind,
        title: opt(parsed.common.title),
        subtitle: opt(parsed.common.subtitle),
        x_title: opt(parsed.common.x_title),
        y_title: opt(parsed.common.y_title),
        unit: opt(parsed.unit),
        y_min: parsed.common.y_min.map(f64::from),
        y_max: parsed.common.y_max.map(f64::from),
        width: parsed.common.width,
        height: parsed.common.height,
        legend_show: parsed.common.legend_show,
        legend_position: parsed.legend_position_raw,
        smooth: parsed.smooth,
        show_values: parsed.common.show_values,
        categories: parsed.categories,
        series,
        palette: parsed.palette_strings,
        fallback_svg: None,
    })
}

#[cfg(feature = "diagrams")]
pub(crate) fn render(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    let ParsedChartInput {
        chart,
        categories,
        inputs,
        common,
        smooth,
        ..
    } = parse_input(source, attrs, theme)?;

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
            common.apply_y_axis(&mut plot.y_axis_configs);
            return draw_chart!(plot, common);
        }
        "histogram" => {
            let series = build_series(&inputs, true, common.show_values, false)?;
            let mut plot = HistogramChart::new(series);
            if let Some(bins) = chart.bins {
                if !(1..=100).contains(&bins) {
                    return Err("expected 1–100 histogram bins".into());
                }
                plot.bin_count = bins;
            }
            common.apply_y_axis(&mut plot.y_axis_configs);
            return draw_chart!(plot, common);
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
        common.apply_y_axis(&mut plot.y_axis_configs);
        return draw_chart!(plot, common);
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
        let mut plot = HeatmapChart::new(cells, categories.clone(), rows.clone());
        if common.width.is_none() {
            let max_cat_px = categories
                .iter()
                .map(|c| cjk_svg::cjk_text_width_px(c, 14.0))
                .fold(0.0_f32, f32::max);
            let max_row_px = rows
                .iter()
                .map(|r| cjk_svg::cjk_text_width_px(r, 14.0))
                .fold(0.0_f32, f32::max);
            let col_w = (max_cat_px + 28.0).max(96.0);
            let needed_w = max_row_px + 40.0 + col_w * categories.len() as f32;
            if needed_w > plot.width {
                plot.width = needed_w.min(1200.0);
            }
        }
        let high = common
            .theme_primary
            .or_else(|| common.palette.first().copied());
        if let Some(max_color) = high {
            let min_color = common.theme_surface_subtle.unwrap_or_else(|| {
                if common.is_dark {
                    Color::from((30, 41, 59))
                } else {
                    Color::from((235, 237, 240))
                }
            });
            let dark_ink = common
                .theme_text
                .filter(|c| !c.is_light())
                .unwrap_or_else(|| Color::from((26, 26, 26)));
            let light_ink = common
                .theme_text
                .filter(|c| c.is_light())
                .unwrap_or_else(|| Color::from((255, 255, 255)));
            plot.heatmap_series.min_color = min_color;
            plot.heatmap_series.max_color = max_color;
            plot.heatmap_series.colors = vec![min_color, max_color];
            plot.heatmap_series.min_font_color = dark_ink;
            plot.heatmap_series.max_font_color = light_ink;
        }
        plot.heatmap_series.min = min;
        plot.heatmap_series.max = if min == max {
            max + max.abs().max(1.0) / 2.0
        } else {
            max
        };
        return draw_chart!(plot, common);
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
    let mut series = build_series(
        &inputs,
        require_complete,
        common.show_values,
        common.kind.contains("stacked"),
    )?;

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

    match common.kind.as_str() {
        "column"
        | "clustered-column"
        | "stacked-column"
        | "percent-stacked-column"
        | "100%-stacked-column" => {
            let mut plot = BarChart::new(series, categories);
            common.apply_y_axis(&mut plot.y_axis_configs);
            draw_chart!(plot, common)
        }
        "bar" | "clustered-bar" | "stacked-bar" | "percent-stacked-bar" | "100%-stacked-bar" => {
            let mut plot = HorizontalBarChart::new(series, categories);
            common.apply_y_axis(&mut plot.y_axis_configs);
            draw_chart!(plot, common)
        }
        "line" | "stacked-line" | "area" | "stacked-area" => {
            let mut plot = LineChart::new(series, categories);
            plot.series.fill = common.kind.ends_with("area");
            plot.series.smooth = smooth;
            common.apply_y_axis(&mut plot.y_axis_configs);
            draw_chart!(plot, common)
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
            draw_chart!(plot, common)
        }
        "radar" => {
            if categories.len() < 3
                || series
                    .iter()
                    .any(|series| series.data.iter().flatten().any(|value| *value < 0.0))
            {
                return Err("radar charts require at least three nonnegative categories".into());
            }
            let has_non_ascii_radar = series.iter().any(|s| cjk_svg::has_non_ascii(&s.name))
                || categories.iter().any(|c| cjk_svg::has_non_ascii(c))
                || cjk_svg::has_non_ascii(&common.title);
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
            let mut plot = RadarChart::new(series, indicators);
            if common.width.is_none() && has_non_ascii_radar && plot.width < 680.0 {
                plot.width = 680.0;
            }
            draw_chart!(plot, common)
        }
        _ => Err(format!("unsupported chart type {}", common.kind)),
    }
}
