// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::{BTreeMap, HashSet};

use charts_rs::{
    AxisType, Bullet, BulletChart, CandlestickChart, CandlestickStyle, FunnelChart, GanttChart,
    GanttTask, GaugeChart, SankeyChart, SankeyLink, SankeyNode, Series, SunburstChart,
    SunburstData, TimelineChart, TimelinePeriod, TreemapChart, WaterfallChart, WaterfallData,
};
use serde::Deserialize;

use super::config::{
    ChartCommon, LinkInput, NetworkSpec, NodeInput, Sample, draw_chart, parse_finite,
    parse_network, parse_optional_color, scalars, single_category_series,
};

pub(super) struct ExtendedInput {
    pub(super) sort: Option<String>,
    pub(super) totals: Vec<String>,
    pub(super) steps: Vec<StepItem>,
    pub(super) nodes: Vec<NodeInput>,
    pub(super) links: Vec<LinkInput>,
    pub(super) items: Vec<HierarchyItem>,
    pub(super) value: Option<f32>,
    pub(super) min: Option<f32>,
    pub(super) max: Option<f32>,
    pub(super) thresholds: Vec<f32>,
    pub(super) bullets: Vec<BulletInput>,
    pub(super) candles: Vec<CandleInput>,
    pub(super) tasks: Vec<GanttTaskInput>,
    pub(super) now: Option<Moment>,
    pub(super) periods: Vec<TimelinePeriodInput>,
}

#[derive(Deserialize)]
pub(super) struct StepItem {
    #[serde(alias = "name")]
    label: String,
    #[serde(default)]
    value: f32,
    #[serde(default, alias = "is_total")]
    total: bool,
}

#[derive(Deserialize)]
pub(super) struct HierarchyItem {
    #[serde(default, alias = "label")]
    pub(super) name: String,
    #[serde(default)]
    pub(super) value: Option<f32>,
    #[serde(default)]
    pub(super) value_text: Option<String>,
    #[serde(default)]
    pub(super) unit: Option<String>,
    #[serde(default)]
    pub(super) delta: Option<f32>,
    #[serde(default)]
    pub(super) delta_label: Option<String>,
    #[serde(default)]
    pub(super) sparkline: Vec<Option<f32>>,
    #[serde(default)]
    pub(super) children: Vec<HierarchyItem>,
    #[serde(default)]
    pub(super) color: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct BulletInput {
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
pub(super) struct CandleInput {
    #[serde(default, alias = "date", alias = "name")]
    label: String,
    open: f32,
    high: f32,
    low: f32,
    close: f32,
}

#[derive(Deserialize)]
pub(super) struct GanttTaskInput {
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
pub(super) enum Moment {
    Number(f64),
    Text(String),
}

#[derive(Deserialize)]
pub(super) struct TimelinePeriodInput {
    #[serde(alias = "name", alias = "period")]
    label: String,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    section: Option<String>,
    #[serde(default)]
    color: Option<String>,
}

pub(super) fn is_extended_kind(kind: &str) -> bool {
    matches!(
        kind,
        "waterfall"
            | "funnel"
            | "sankey"
            | "treemap"
            | "sunburst"
            | "gauge"
            | "bullet"
            | "candlestick"
            | "ohlc"
            | "gantt"
            | "timeline"
    )
}

pub(super) fn render(
    mut chart: ExtendedInput,
    categories: Vec<String>,
    inputs: &[(String, Vec<Option<Sample>>)],
    common: ChartCommon,
) -> Result<String, String> {
    match common.kind.as_str() {
        "waterfall" => {
            let steps = std::mem::take(&mut chart.steps);
            let (data, labels) = if !steps.is_empty() {
                if steps.len() > 100 {
                    return Err("waterfall charts support at most 100 steps".into());
                }
                let mut data = Vec::with_capacity(steps.len());
                let mut labels = Vec::with_capacity(steps.len());
                for step in steps {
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
            } else if let Some((_, samples)) = single_category_series(&categories, inputs) {
                let total_names: HashSet<&str> = chart.totals.iter().map(String::as_str).collect();
                let values = scalars(samples)?;
                let data = categories
                    .iter()
                    .zip(values)
                    .map(|(label, value)| WaterfallData {
                        value,
                        is_total: total_names.contains(label.as_str()),
                    })
                    .collect();
                (data, categories)
            } else {
                return Err(
                    "waterfall charts require steps or categories with one scalar series".into(),
                );
            };
            let y_axis_text = common.y_axis_text();
            let mut plot = if !common.y_title.is_empty()
                || common.y_min.is_some()
                || common.y_max.is_some()
                || common.y_formatter.is_some()
                || y_axis_text.is_some()
            {
                let mut axis = serde_json::Map::new();
                if !common.y_title.is_empty() {
                    axis.insert(
                        "axis_title".into(),
                        serde_json::Value::String(common.y_title.clone()),
                    );
                }
                if let Some(min) = common.y_min {
                    axis.insert("axis_min".into(), serde_json::json!(min));
                }
                if let Some(max) = common.y_max {
                    axis.insert("axis_max".into(), serde_json::json!(max));
                }
                if let Some(ref fmt) = common.y_formatter {
                    axis.insert(
                        "axis_formatter".into(),
                        serde_json::Value::String(fmt.clone()),
                    );
                }
                if let Some(ink) = y_axis_text {
                    let hex = if ink.a == 255 {
                        format!("#{:02x}{:02x}{:02x}", ink.r, ink.g, ink.b)
                    } else {
                        format!("#{:02x}{:02x}{:02x}{:02x}", ink.r, ink.g, ink.b, ink.a)
                    };
                    axis.insert("axis_font_color".into(), serde_json::Value::String(hex));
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
            if !common.palette.is_empty() {
                plot.increase_color = common.palette[0];
                plot.decrease_color = common.palette.get(1).copied().unwrap_or(common.palette[0]);
                plot.total_color = common.palette.get(2).copied().unwrap_or(common.palette[0]);
            }
            plot.label_show = common.show_values || plot.label_show;
            draw_chart!(plot, common)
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
            let steps = std::mem::take(&mut chart.steps);
            let stage_pairs: Vec<(String, f32)> = if !steps.is_empty() {
                if steps.len() > 50 {
                    return Err("funnel charts support at most 50 stages".into());
                }
                steps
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
            } else if let Some((_, values)) = single_category_series(&categories, inputs) {
                let values = scalars(values)?;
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
                    s.label_show = common.show_values;
                    s
                })
                .collect();
            let mut plot = FunnelChart::new(series);
            plot.sort_ascending = sort_ascending;
            draw_chart!(plot, common)
        }
        "sankey" => {
            let input_links = std::mem::take(&mut chart.links);
            if input_links.is_empty() || input_links.len() > 200 {
                return Err("sankey charts require 1–200 links".into());
            }
            let (parsed_nodes, parsed_links) = parse_network(
                std::mem::take(&mut chart.nodes),
                input_links,
                NetworkSpec {
                    kind: "sankey",
                    allow_self_loop: false,
                    missing_link_value_err: Some("sankey links require a value"),
                    require_positive_link_value: true,
                    node_categories: None,
                },
            )?;
            let nodes = parsed_nodes
                .into_iter()
                .map(|node| SankeyNode {
                    name: node.name,
                    color: node.color,
                })
                .collect::<Vec<_>>();
            let links = parsed_links
                .into_iter()
                .map(|link| SankeyLink {
                    source: link.source,
                    target: link.target,
                    value: link.value,
                })
                .collect::<Vec<_>>();
            check_sankey_acyclic(&nodes, &links)?;
            draw_chart!(SankeyChart::new(nodes, links), common)
        }
        "treemap" | "sunburst" => {
            let mut has_children = false;
            let tree_nodes = if !chart.items.is_empty() {
                let mut count = 0usize;
                let nodes =
                    convert_hierarchy(&chart.items, 1, &mut count, &mut has_children, true)?;
                if nodes.is_empty() {
                    return Err(format!("{} charts require at least one item", common.kind));
                }
                nodes
            } else if let Some((_, samples)) = single_category_series(&categories, inputs) {
                let values = scalars(samples)?;
                if values.iter().any(|value| *value <= 0.0) {
                    return Err(format!("{} values must be positive", common.kind));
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
                    "{} charts require items or categories with one series",
                    common.kind
                ));
            };
            if common.kind == "treemap" {
                let mut plot = TreemapChart::new(vec![]);
                plot.series_data = tree_nodes;
                plot.show_group_header = has_children;
                return draw_chart!(plot, common);
            }
            draw_chart!(SunburstChart::new(tree_nodes), common)
        }
        "gauge" => {
            let min = chart.min.or(common.y_min).unwrap_or(0.0);
            let max = chart.max.or(common.y_max).unwrap_or(100.0);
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
                plot.thresholds = std::mem::take(&mut chart.thresholds);
            }
            if let Some(ref fmt) = common.y_formatter {
                plot.value_formatter = fmt.clone();
            }
            if !common.palette.is_empty() {
                plot.colors.clone_from(&common.palette);
            }
            if multi_ring {
                plot.multi_ring = true;
            }
            draw_chart!(plot, common)
        }
        "bullet" => {
            let input_bullets = std::mem::take(&mut chart.bullets);
            if input_bullets.is_empty() || input_bullets.len() > 24 {
                return Err("bullet charts require 1–24 bullets".into());
            }
            let mut bullets = Vec::with_capacity(input_bullets.len());
            for item in input_bullets {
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
            plot.label_show = common.show_values || plot.label_show;
            common.apply_y_axis(&mut plot.y_axis_configs);
            draw_chart!(plot, common)
        }
        "candlestick" | "ohlc" => {
            let input_candles = std::mem::take(&mut chart.candles);
            let (series_name, labels, flat) = if !input_candles.is_empty() {
                if input_candles.len() > 100 {
                    return Err("candlestick charts support at most 100 candles".into());
                }
                let mut labels = Vec::with_capacity(input_candles.len());
                let mut flat = Vec::with_capacity(input_candles.len() * 4);
                for (index, candle) in input_candles.into_iter().enumerate() {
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
                (common.kind.as_str(), labels, flat)
            } else if let Some((series_name, samples)) = single_category_series(&categories, inputs)
            {
                let mut flat = Vec::with_capacity(categories.len() * 4);
                for sample in samples {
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
                (series_name, categories, flat)
            } else {
                return Err(
                    "candlestick charts require candles/ohlc or categories with [open, close, low, high] tuples"
                        .into(),
                );
            };
            let mut plot = CandlestickChart::new(vec![Series::from((series_name, flat))], labels);
            if common.kind == "ohlc" {
                plot.candlestick_style = CandlestickStyle::Ohlc;
            }
            if common.palette.len() >= 2 {
                plot.candlestick_up_color = common.palette[0];
                plot.candlestick_up_border_color = common.palette[0];
                plot.candlestick_down_color = common.palette[1];
                plot.candlestick_down_border_color = common.palette[1];
            }
            common.apply_y_axis(&mut plot.y_axis_configs);
            draw_chart!(plot, common)
        }
        "gantt" => {
            let input_tasks = std::mem::take(&mut chart.tasks);
            if input_tasks.is_empty() || input_tasks.len() > 100 {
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
            let mut tasks = Vec::with_capacity(input_tasks.len());
            for item in input_tasks {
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
            let max_task_px = tasks
                .iter()
                .map(|t| super::cjk_svg::cjk_text_width_px(&t.name, 14.0))
                .fold(0.0_f32, f32::max);
            let has_cjk_task = tasks.iter().any(|t| super::cjk_svg::has_non_ascii(&t.name));
            let mut plot = GanttChart::new(tasks);
            if common.width.is_none() && has_cjk_task {
                let needed_w = (max_task_px + 440.0).clamp(720.0, 1200.0);
                if needed_w > plot.width {
                    plot.width = needed_w;
                }
            }
            if !mode.unwrap_or(false) {
                plot.x_axis.kind = AxisType::Value;
            }
            plot.now = now;
            draw_chart!(plot, common)
        }
        "timeline" => {
            let input_periods = std::mem::take(&mut chart.periods);
            if input_periods.is_empty() || input_periods.len() > 40 {
                return Err("timeline charts require 1–40 periods".into());
            }
            let mut periods = Vec::with_capacity(input_periods.len());
            for item in input_periods {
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
            let auto_height = plot.natural_height().clamp(120.0, 1200.0);
            let has_height = common.height.is_some();
            let font_family = common.theme_font_family.clone();
            super::config::apply_common_base(&mut plot, common);
            if !has_height {
                plot.height = auto_height;
            }
            plot.svg()
                .map(|svg| super::cjk_svg::fix_cjk_chart_svg(svg, font_family.as_deref()))
                .map_err(|error| error.to_string())
        }
        _ => unreachable!("handled by is_extended_kind"),
    }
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
            let mut seconds = crate::util::days_from_civil(year, month, day) as f64 * 86_400.0;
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

fn parse_iso_date(raw: &str) -> Result<(i64, u32, u32), String> {
    crate::util::parse_iso_date(raw).map_err(|err| match err {
        crate::util::IsoDateError::Format => format!("invalid gantt date {raw}"),
        crate::util::IsoDateError::Month => format!("invalid month in {raw}"),
        crate::util::IsoDateError::Day => format!("invalid day in {raw}"),
    })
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

pub(super) fn convert_hierarchy(
    items: &[HierarchyItem],
    depth: usize,
    count: &mut usize,
    has_children: &mut bool,
    require_leaf_value: bool,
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
        let children = convert_hierarchy(
            &item.children,
            depth + 1,
            count,
            has_children,
            require_leaf_value,
        )?;
        let value = if children.is_empty() {
            match item.value {
                Some(value) => {
                    parse_finite(value, "hierarchy item value")?;
                    if value < 0.0 || (require_leaf_value && value == 0.0) {
                        return Err(format!("leaf item {name} value must be positive"));
                    }
                    value
                }
                None if require_leaf_value => {
                    return Err(format!("leaf item {name} requires a value"));
                }
                None => 0.0,
            }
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
