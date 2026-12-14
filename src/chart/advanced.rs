// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::HashSet;

use charts_rs::{
    BarChart, CalendarChart, ChordChart, ChordLink, ChordNode, Color, GraphChart, GraphLink,
    GraphNode, NIL_VALUE, ParallelChart, PolarAxis, PolarBarChart, Series, SparklineType,
    StatChart, StatItem, ThemeRiverChart, TreeChart, WordCloudChart, WordCloudItem,
};
use serde::Deserialize;

use super::extended::{
    HierarchyItem, LinkInput, NodeInput, convert_hierarchy, days_from_civil, parse_finite,
    parse_iso_date, parse_optional_color,
};
use super::{ChartCommon, Sample, apply_y_axis, nullable_scalars, scalars};

pub(super) struct AdvancedInput {
    pub(super) start_date: Option<String>,
    pub(super) end_date: Option<String>,
    pub(super) min: Option<f32>,
    pub(super) max: Option<f32>,
    pub(super) thresholds: Vec<f32>,
    pub(super) days: Vec<CalendarDayInput>,
    pub(super) cards: Vec<StatItemInput>,
    pub(super) items: Vec<HierarchyItem>,
    pub(super) columns: Option<usize>,
    pub(super) sparkline_type: Option<String>,
    pub(super) nodes: Vec<NodeInput>,
    pub(super) links: Vec<LinkInput>,
    pub(super) link_gradient: Option<bool>,
    pub(super) link_opacity: Option<f32>,
    pub(super) start_angle: Option<f32>,
    pub(super) orient: Option<String>,
    pub(super) layout: Option<String>,
    pub(super) edge_shape: Option<String>,
    pub(super) category_axis: Option<String>,
    pub(super) round_cap: Option<bool>,
    pub(super) words: Vec<WordCloudInput>,
    pub(super) seed: Option<u64>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum CalendarDayInput {
    Entry {
        #[serde(alias = "day")]
        date: String,
        value: f32,
    },
    Pair(String, f32),
}

#[derive(Deserialize)]
pub(super) struct StatItemInput {
    #[serde(default, alias = "name", alias = "title")]
    label: String,
    #[serde(default)]
    value: Option<f32>,
    #[serde(default)]
    value_text: Option<String>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    delta: Option<f32>,
    #[serde(default)]
    delta_label: Option<String>,
    #[serde(default)]
    sparkline: Vec<Option<f32>>,
    #[serde(default)]
    color: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum WordCloudInput {
    Item {
        #[serde(alias = "word", alias = "label", alias = "text")]
        name: String,
        #[serde(alias = "weight", alias = "count", alias = "freq")]
        value: f32,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        category: String,
    },
    Pair(String, f32),
}

pub(super) fn is_advanced_kind(kind: &str) -> bool {
    matches!(
        kind,
        "calendar"
            | "stat"
            | "kpi"
            | "chord"
            | "tree"
            | "graph"
            | "polar"
            | "polar-bar"
            | "polar-column"
            | "stacked-polar-bar"
            | "stacked-polar-column"
            | "radial-bar"
            | "stacked-radial-bar"
            | "parallel"
            | "parallel-coordinates"
            | "theme-river"
            | "streamgraph"
            | "wordcloud"
            | "word-cloud"
    )
}

pub(super) fn render(
    mut chart: AdvancedInput,
    categories: Vec<String>,
    inputs: &[(String, Vec<Option<Sample>>)],
    common: ChartCommon,
) -> Result<String, String> {
    let ChartCommon {
        kind,
        title,
        subtitle,
        x_title,
        y_title,
        y_min,
        y_max,
        y_formatter,
        width,
        height,
        legend_show,
        legend_position,
        show_values,
        palette,
        theme_primary,
        theme_text,
        theme_surface_subtle,
    } = common;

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
            if let Some(ink) = theme_text {
                plot.title.font.color = ink;
                plot.sub_title.font.color = ink;
                plot.legend.font.color = ink;
                plot.x_axis.font.color = ink;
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
        "calendar" => {
            let mut entries = Vec::new();
            let input_days = std::mem::take(&mut chart.days);
            if !input_days.is_empty() {
                if input_days.len() > 2_000 {
                    return Err("calendar charts support at most 2,000 entries".into());
                }
                for entry in input_days {
                    let (date_raw, value_raw) = match entry {
                        CalendarDayInput::Entry { date, value } => (date, value),
                        CalendarDayInput::Pair(date, value) => (date, value),
                    };
                    let date = date_raw.trim().to_owned();
                    let _ = parse_iso_date(&date)
                        .map_err(|_| format!("invalid calendar date {date}"))?;
                    let value = parse_finite(value_raw, "calendar value")?;
                    entries.push((date, value));
                }
            } else if !categories.is_empty()
                && inputs.len() == 1
                && inputs[0].1.len() == categories.len()
            {
                for (date_raw, sample) in categories.iter().zip(&inputs[0].1) {
                    let Some(Sample::Scalar(val)) = sample else {
                        return Err("calendar series values must be scalar numbers".into());
                    };
                    let date = date_raw.trim().to_owned();
                    let _ = parse_iso_date(&date)
                        .map_err(|_| format!("invalid calendar date {date}"))?;
                    let value = parse_finite(*val, "calendar value")?;
                    entries.push((date, value));
                }
            } else {
                return Err(
                    "calendar charts require days entries or date categories with one series"
                        .into(),
                );
            }

            let min_date = entries
                .iter()
                .map(|(d, _)| d)
                .min()
                .expect("non-empty calendar")
                .clone();
            let max_date = entries
                .iter()
                .map(|(d, _)| d)
                .max()
                .expect("non-empty calendar")
                .clone();
            let start_date = chart
                .start_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or(min_date);
            let end_date = chart
                .end_date
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or(max_date);
            let (sy, sm, sd) = parse_iso_date(&start_date)
                .map_err(|_| format!("invalid calendar start_date {start_date}"))?;
            let (ey, em, ed) = parse_iso_date(&end_date)
                .map_err(|_| format!("invalid calendar end_date {end_date}"))?;
            let total_days = days_from_civil(ey, em, ed) - days_from_civil(sy, sm, sd) + 1;
            if total_days <= 0 {
                return Err("expected calendar start_date <= end_date".into());
            }
            if total_days > 1_830 {
                return Err("calendar date range cannot exceed 5 years".into());
            }

            if chart.thresholds.len() > 16 {
                return Err("calendar charts support at most 16 thresholds".into());
            }
            for &t in &chart.thresholds {
                parse_finite(t, "calendar threshold")?;
            }
            let (mut lo, mut hi) = entries.iter().fold((f32::MAX, f32::MIN), |(a, b), (_, v)| {
                (a.min(*v), b.max(*v))
            });
            lo = lo.min(0.0);
            hi = hi.max(0.0);
            let min = match chart.min.or(y_min) {
                Some(v) => parse_finite(v, "calendar min")?,
                None => lo,
            };
            let max = match chart.max.or(y_max) {
                Some(v) => parse_finite(v, "calendar max")?,
                None => hi.max(min),
            };
            if min > max {
                return Err("expected calendar min <= max".into());
            }

            let start_dow = (days_from_civil(sy, sm, sd) + 4).rem_euclid(7);
            let num_weeks = ((start_dow + total_days + 6) / 7).max(1) as f32;
            let base = BarChart::new(vec![], vec![]).base;
            let auto_w = (base.margin.left + base.margin.right + 30.0 + num_weeks * 16.0)
                .clamp(240.0, 1600.0);
            let title_h = if title.is_empty() {
                0.0
            } else if subtitle.is_empty() {
                32.0
            } else {
                56.0
            };
            let auto_h = (base.margin.top + base.margin.bottom + title_h + 20.0 + 7.0 * 16.0)
                .clamp(160.0, 1200.0);

            // Construct without CalendarChart::new/from_json, which call SystemTime::now().
            let mut plot = CalendarChart::default();
            plot.base = base;
            plot.data = entries;
            plot.start_date = start_date;
            plot.end_date = end_date;
            plot.min = min;
            plot.max = max;
            plot.min_color = theme_surface_subtle.unwrap_or_else(|| (235, 237, 240).into());
            plot.max_color = theme_primary
                .or_else(|| palette.first().copied())
                .unwrap_or_else(|| (33, 110, 57).into());
            plot.thresholds = chart.thresholds;
            plot.empty_color = theme_surface_subtle
                .map(|c| c.with_alpha(180))
                .unwrap_or_else(|| Color::from((235, 237, 240)).with_alpha(180));
            plot.cell_size = 13.0;
            plot.cell_gap = 3.0;
            plot.month_label_height = 20.0;
            plot.week_label_width = 30.0;
            plot.show_dow_labels = vec![1, 3, 5];
            plot.width = width.map_or(auto_w, |w| w.clamp(160, 1600) as f32);
            plot.height = height.map_or(auto_h, |h| h.clamp(120, 1200) as f32);
            plot.title.text = title;
            if !subtitle.is_empty() {
                plot.sub_title.text = subtitle;
            }
            if let Some(ink) = theme_text {
                plot.title.font.color = ink;
                plot.sub_title.font.color = ink;
                plot.x_axis.font.color = ink;
            }
            plot.background_color.a = 0;
            plot.svg().map_err(|error| error.to_string())
        }
        "stat" | "kpi" => {
            if let Some(cols) = chart.columns
                && !(1..=8).contains(&cols)
            {
                return Err("stat columns must be between 1 and 8".into());
            }
            let sparkline_type = match chart
                .sparkline_type
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                None => SparklineType::Line,
                Some(raw) if raw.eq_ignore_ascii_case("line") => SparklineType::Line,
                Some(raw) if raw.eq_ignore_ascii_case("bar") => SparklineType::Bar,
                Some(raw) => return Err(format!("unsupported sparkline_type {raw}")),
            };

            let mut stat_items = Vec::new();
            let input_cards = std::mem::take(&mut chart.cards);
            if !input_cards.is_empty() {
                for card in input_cards {
                    stat_items.push(build_stat_item(
                        card.label,
                        card.value,
                        card.value_text,
                        card.unit,
                        card.delta,
                        card.delta_label,
                        &card.sparkline,
                        card.color.as_deref(),
                    )?);
                }
            } else if !chart.items.is_empty() {
                for item in std::mem::take(&mut chart.items) {
                    if !item.children.is_empty() {
                        return Err("stat items cannot contain nested children".into());
                    }
                    stat_items.push(build_stat_item(
                        item.name,
                        item.value,
                        item.value_text,
                        item.unit,
                        item.delta,
                        item.delta_label,
                        &item.sparkline,
                        item.color.as_deref(),
                    )?);
                }
            } else if !categories.is_empty()
                && inputs.len() == 1
                && inputs[0].1.len() == categories.len()
            {
                let values = scalars(&inputs[0].1)?;
                for (label, value) in categories.into_iter().zip(values) {
                    stat_items.push(build_stat_item(
                        label,
                        Some(value),
                        None,
                        None,
                        None,
                        None,
                        &[],
                        None,
                    )?);
                }
            } else {
                return Err(
                    "stat charts require items, cards, or categories with one series".into(),
                );
            }

            if stat_items.is_empty() || stat_items.len() > 24 {
                return Err("stat charts require 1–24 cards".into());
            }

            let mut plot = StatChart::new(stat_items);
            if let Some(cols) = chart.columns {
                plot.columns = cols;
            }
            plot.sparkline_type = sparkline_type;
            plot.title.text = title;
            if !subtitle.is_empty() {
                plot.sub_title.text = subtitle;
            }
            if let Some(ink) = theme_text {
                plot.title.font.color = ink;
                plot.sub_title.font.color = ink;
                plot.x_axis.font.color = ink;
            }
            plot.card_border_color = theme_primary.or_else(|| palette.first().copied());
            if let Some(subtle) = theme_surface_subtle {
                plot.card_background_color = Some(subtle);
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
                Some(h) => h.clamp(120, 1200) as f32,
                None => plot.natural_height().clamp(120.0, 1200.0),
            };
            plot.svg().map_err(|error| error.to_string())
        }
        "chord" => {
            let input_links = std::mem::take(&mut chart.links);
            if input_links.is_empty() || input_links.len() > 256 {
                return Err("chord charts require 1–256 links".into());
            }
            if let Some(opacity) = chart.link_opacity {
                parse_finite(opacity, "chord link_opacity")?;
                if !(0.0..=1.0).contains(&opacity) {
                    return Err("chord link_opacity must be between 0 and 1".into());
                }
            }
            if let Some(angle) = chart.start_angle {
                parse_finite(angle, "chord start_angle")?;
            }
            let mut seen_nodes = HashSet::new();
            let mut nodes = Vec::new();
            for node in std::mem::take(&mut chart.nodes) {
                let (name, color) = match node {
                    NodeInput::Name(name) => (name, None),
                    NodeInput::Detailed { name, color, .. } => (name, color),
                };
                let name = name.trim().to_owned();
                if name.is_empty() {
                    return Err("chord nodes require non-empty names".into());
                }
                if !seen_nodes.insert(name.clone()) {
                    return Err(format!("duplicate chord node {name}"));
                }
                nodes.push(ChordNode {
                    name,
                    color: parse_optional_color(color.as_deref())?,
                });
            }
            let mut links = Vec::with_capacity(input_links.len());
            for link in input_links {
                let source = link.source.trim().to_owned();
                let target = link.target.trim().to_owned();
                if source.is_empty() || target.is_empty() {
                    return Err("chord links require non-empty source and target".into());
                }
                if source == target {
                    return Err(format!("chord links cannot self-loop on {source}"));
                }
                let raw_value = link
                    .value
                    .ok_or_else(|| "chord links require a positive value".to_owned())?;
                let value = parse_finite(raw_value, "chord link value")?;
                if value <= 0.0 {
                    return Err("chord link values must be positive".into());
                }
                for endpoint in [&source, &target] {
                    if seen_nodes.insert(endpoint.clone()) {
                        nodes.push(ChordNode {
                            name: endpoint.clone(),
                            color: None,
                        });
                    }
                }
                links.push(ChordLink {
                    source,
                    target,
                    value,
                });
            }
            if nodes.len() > 64 {
                return Err("chord charts support at most 64 nodes".into());
            }
            let mut plot = ChordChart::new(nodes, links);
            if let Some(gradient) = chart.link_gradient {
                plot.link_gradient = gradient;
            }
            if let Some(opacity) = chart.link_opacity {
                plot.link_opacity = opacity;
            }
            if let Some(angle) = chart.start_angle {
                plot.start_angle = angle;
            }
            draw!(plot)
        }
        "tree" => {
            if chart.items.is_empty() {
                return Err("tree charts require an items hierarchy".into());
            }
            let orient = match chart
                .orient
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                None => None,
                Some(raw)
                    if ["LR", "RL", "TB", "BT"]
                        .iter()
                        .any(|valid| raw.eq_ignore_ascii_case(valid)) =>
                {
                    Some(raw.to_ascii_uppercase())
                }
                Some(raw) => return Err(format!("unsupported tree orient {raw}")),
            };
            let layout = match chart
                .layout
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                None => None,
                Some(raw) if raw.eq_ignore_ascii_case("orthogonal") => Some("orthogonal".into()),
                Some(raw) if raw.eq_ignore_ascii_case("radial") => Some("radial".into()),
                Some(raw) => return Err(format!("unsupported tree layout {raw}")),
            };
            let edge_shape = match chart
                .edge_shape
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                None => None,
                Some(raw) if raw.eq_ignore_ascii_case("curve") => Some("curve".into()),
                Some(raw) if raw.eq_ignore_ascii_case("polyline") => Some("polyline".into()),
                Some(raw) => return Err(format!("unsupported tree edge_shape {raw}")),
            };
            let mut count = 0usize;
            let mut has_children = false;
            let tree_nodes =
                convert_hierarchy(&chart.items, 1, &mut count, &mut has_children, false)?;
            if tree_nodes.is_empty() {
                return Err("tree charts require at least one item".into());
            }
            let mut plot = TreeChart::new(tree_nodes);
            plot.orient = orient;
            plot.layout = layout;
            plot.edge_shape = edge_shape;
            draw!(plot)
        }
        "graph" => {
            let input_nodes = std::mem::take(&mut chart.nodes);
            let input_links = std::mem::take(&mut chart.links);
            if input_nodes.is_empty() && input_links.is_empty() {
                return Err("graph charts require nodes or links".into());
            }
            if input_links.len() > 256 {
                return Err("graph charts support at most 256 links".into());
            }
            let layout = match chart
                .layout
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                None => None,
                Some(raw) if raw.eq_ignore_ascii_case("force") => Some("force".into()),
                Some(raw) if raw.eq_ignore_ascii_case("circular") => Some("circular".into()),
                Some(raw) => return Err(format!("unsupported graph layout {raw}")),
            };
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
                    return Err("graph nodes require non-empty names".into());
                }
                if !seen_nodes.insert(name.clone()) {
                    return Err(format!("duplicate graph node {name}"));
                }
                let value = match value {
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
                    && !categories.is_empty()
                    && idx >= categories.len()
                {
                    return Err(format!("graph node {name} category {idx} is out of range"));
                }
                nodes.push(GraphNode {
                    name,
                    value,
                    color: parse_optional_color(color.as_deref())?,
                    category,
                });
            }
            let mut links = Vec::with_capacity(input_links.len());
            for link in input_links {
                let source = link.source.trim().to_owned();
                let target = link.target.trim().to_owned();
                if source.is_empty() || target.is_empty() {
                    return Err("graph links require non-empty source and target".into());
                }
                let value = match link.value {
                    Some(v) => {
                        let finite = parse_finite(v, "graph link value")?;
                        if finite < 0.0 {
                            return Err("graph link values must be nonnegative".into());
                        }
                        finite
                    }
                    None => 0.0,
                };
                for endpoint in [&source, &target] {
                    if seen_nodes.insert(endpoint.clone()) {
                        nodes.push(GraphNode {
                            name: endpoint.clone(),
                            ..Default::default()
                        });
                    }
                }
                links.push(GraphLink {
                    source,
                    target,
                    value,
                });
            }
            if nodes.len() > 64 {
                return Err("graph charts support at most 64 nodes".into());
            }
            let mut plot = GraphChart::new(nodes, links);
            plot.layout = layout;
            plot.categories = categories;
            draw!(plot)
        }
        "polar"
        | "polar-bar"
        | "polar-column"
        | "stacked-polar-bar"
        | "stacked-polar-column"
        | "radial-bar"
        | "stacked-radial-bar" => {
            if categories.is_empty() || inputs.is_empty() {
                return Err("polar charts require categories and at least one series".into());
            }
            let axis = match chart
                .category_axis
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                None => {
                    if kind.contains("radial") {
                        PolarAxis::Radius
                    } else {
                        PolarAxis::Angle
                    }
                }
                Some(raw) if raw.eq_ignore_ascii_case("radius") => PolarAxis::Radius,
                Some(raw) if raw.eq_ignore_ascii_case("angle") => PolarAxis::Angle,
                Some(raw) => return Err(format!("unsupported polar category_axis {raw}")),
            };
            if let Some(angle) = chart.start_angle {
                parse_finite(angle, "polar start_angle")?;
            }
            let stacked = kind.contains("stacked");
            let series = inputs
                .iter()
                .map(|(name, samples)| {
                    let mut s = Series::from((name.as_str(), nullable_scalars(samples)?));
                    s.label_show = show_values;
                    if stacked {
                        s.stack = Some("total".into());
                    }
                    Ok::<_, String>(s)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut plot = PolarBarChart::new(series, categories);
            plot.category_axis = axis;
            if let Some(cap) = chart.round_cap {
                plot.round_cap = cap;
            }
            if let Some(angle) = chart.start_angle {
                plot.start_angle = angle;
            }
            apply_y_axis(
                &mut plot.y_axis_configs,
                &y_title,
                y_min,
                y_max,
                y_formatter.as_deref(),
            );
            draw!(plot)
        }
        "parallel" | "parallel-coordinates" => {
            if inputs.is_empty() {
                return Err("parallel charts require at least one series".into());
            }
            let dimensions = if !categories.is_empty() {
                categories.len()
            } else {
                inputs.iter().map(|(_, v)| v.len()).max().unwrap_or(0)
            };
            if dimensions < 2 {
                return Err("parallel charts require at least 2 dimensions".into());
            }
            let series = inputs
                .iter()
                .map(|(name, samples)| {
                    let mut s = Series::from((name.as_str(), nullable_scalars(samples)?));
                    s.label_show = show_values;
                    Ok::<_, String>(s)
                })
                .collect::<Result<Vec<_>, _>>()?;
            draw!(ParallelChart::new(series, categories))
        }
        "theme-river" | "streamgraph" => {
            if inputs.is_empty() {
                return Err(format!("{kind} charts require at least one series"));
            }
            let steps = if !categories.is_empty() {
                categories.len()
            } else {
                inputs.iter().map(|(_, v)| v.len()).max().unwrap_or(0)
            };
            if steps < 2 {
                return Err(format!("{kind} charts require at least 2 time steps"));
            }
            let mut has_positive = false;
            let series = inputs
                .iter()
                .map(|(name, samples)| {
                    let values = nullable_scalars(samples)?;
                    if values.iter().flatten().any(|&v| v < 0.0) {
                        return Err(format!("{kind} values must be nonnegative"));
                    }
                    if values.iter().flatten().any(|&v| v > 0.0) {
                        has_positive = true;
                    }
                    let mut s = Series::from((name.as_str(), values));
                    s.label_show = show_values;
                    Ok(s)
                })
                .collect::<Result<Vec<_>, String>>()?;
            if !has_positive {
                return Err(format!("{kind} charts require at least one positive value"));
            }
            draw!(ThemeRiverChart::new(series, categories))
        }
        "wordcloud" | "word-cloud" => {
            let mut words = Vec::new();
            let input_words = std::mem::take(&mut chart.words);
            if !input_words.is_empty() {
                if input_words.len() > 300 {
                    return Err("wordcloud charts support at most 300 words".into());
                }
                for entry in input_words {
                    let (raw_name, raw_value, color, category) = match entry {
                        WordCloudInput::Item {
                            name,
                            value,
                            color,
                            category,
                        } => (name, value, color, category),
                        WordCloudInput::Pair(name, value) => (name, value, None, String::new()),
                    };
                    let name = raw_name.trim().to_owned();
                    if name.is_empty() {
                        return Err("wordcloud entries require non-empty names".into());
                    }
                    let value = parse_finite(raw_value, "wordcloud value")?;
                    if value <= 0.0 {
                        return Err("wordcloud weights must be positive".into());
                    }
                    words.push(WordCloudItem {
                        name,
                        value,
                        color: parse_optional_color(color.as_deref())?,
                        category: category.trim().to_owned(),
                    });
                }
            } else if !categories.is_empty()
                && inputs.len() == 1
                && inputs[0].1.len() == categories.len()
            {
                let values = scalars(&inputs[0].1)?;
                if values.len() > 300 {
                    return Err("wordcloud charts support at most 300 words".into());
                }
                for (name_raw, value) in categories.into_iter().zip(values) {
                    let name = name_raw.trim().to_owned();
                    if name.is_empty() {
                        return Err("wordcloud entries require non-empty names".into());
                    }
                    if value <= 0.0 {
                        return Err("wordcloud weights must be positive".into());
                    }
                    words.push(WordCloudItem::new(name, value));
                }
            } else {
                return Err(
                    "wordcloud charts require words entries or categories with one series".into(),
                );
            }
            let mut plot = WordCloudChart::new(words);
            if let Some(seed) = chart.seed {
                plot.seed = seed;
            }
            draw!(plot)
        }
        _ => unreachable!("handled by is_advanced_kind"),
    }
}

#[allow(clippy::too_many_arguments)]
fn build_stat_item(
    raw_label: String,
    raw_value: Option<f32>,
    raw_value_text: Option<String>,
    raw_unit: Option<String>,
    raw_delta: Option<f32>,
    raw_delta_label: Option<String>,
    raw_sparkline: &[Option<f32>],
    raw_color: Option<&str>,
) -> Result<StatItem, String> {
    let label = raw_label.trim().to_owned();
    if label.is_empty() {
        return Err("stat items require non-empty labels".into());
    }
    let value_text = raw_value_text.filter(|text| !text.trim().is_empty());
    let value = match raw_value {
        Some(v) => parse_finite(v, "stat value")?,
        None if value_text.is_some() => NIL_VALUE,
        None => return Err(format!("stat item {label} requires value or value_text")),
    };
    let delta = match raw_delta {
        Some(d) => Some(parse_finite(d, "stat delta")?),
        None => None,
    };
    if raw_sparkline.len() > 64 {
        return Err("stat sparklines support at most 64 points".into());
    }
    let mut sparkline = Vec::with_capacity(raw_sparkline.len());
    for point in raw_sparkline {
        match point {
            Some(v) => sparkline.push(parse_finite(*v, "stat sparkline")?),
            None => sparkline.push(NIL_VALUE),
        }
    }
    Ok(StatItem {
        label,
        value,
        value_text,
        unit: raw_unit.filter(|text| !text.is_empty()),
        delta,
        delta_label: raw_delta_label.filter(|text| !text.trim().is_empty()),
        sparkline,
        color: parse_optional_color(raw_color)?,
    })
}
