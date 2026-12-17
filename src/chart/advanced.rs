// SPDX-License-Identifier: MIT OR Apache-2.0

use charts_rs::{
    BarChart, CalendarChart, ChordChart, ChordLink, ChordNode, Color, GraphChart, GraphLink,
    GraphNode, NIL_VALUE, ParallelChart, PolarAxis, PolarBarChart, Series, SparklineType,
    StatChart, StatItem, ThemeRiverChart, TreeChart, WordCloudChart, WordCloudItem,
};
use serde::Deserialize;

use crate::util::{days_from_civil, parse_iso_date};

use super::config::{
    ChartCommon, LinkInput, NetworkSpec, NodeInput, Sample, apply_common_base, build_series,
    draw_chart, nullable_scalars, parse_enum_opt, parse_finite, parse_network,
    parse_optional_color, scalars, single_category_series, trimmed_nonempty,
};
use super::extended::{HierarchyItem, convert_hierarchy};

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

#[derive(Default, Deserialize)]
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

impl From<HierarchyItem> for StatItemInput {
    fn from(item: HierarchyItem) -> Self {
        Self {
            label: item.name,
            value: item.value,
            value_text: item.value_text,
            unit: item.unit,
            delta: item.delta,
            delta_label: item.delta_label,
            sparkline: item.sparkline,
            color: item.color,
        }
    }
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
    match common.kind.as_str() {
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
            } else if let Some((_, samples)) = single_category_series(&categories, inputs) {
                for (date_raw, sample) in categories.iter().zip(samples) {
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
            let start_date = trimmed_nonempty(chart.start_date.as_deref())
                .map(str::to_owned)
                .unwrap_or(min_date);
            let end_date = trimmed_nonempty(chart.end_date.as_deref())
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
            let min = match chart.min.or(common.y_min) {
                Some(v) => parse_finite(v, "calendar min")?,
                None => lo,
            };
            let max = match chart.max.or(common.y_max) {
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
            let title_h = if common.title.is_empty() {
                0.0
            } else if common.subtitle.is_empty() {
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
            plot.min_color = common
                .theme_surface_subtle
                .unwrap_or_else(|| (235, 237, 240).into());
            plot.max_color = common
                .theme_primary
                .or_else(|| common.palette.first().copied())
                .unwrap_or_else(|| (33, 110, 57).into());
            plot.thresholds = chart.thresholds;
            plot.empty_color = common
                .theme_surface_subtle
                .map(|c| c.with_alpha(180))
                .unwrap_or_else(|| Color::from((235, 237, 240)).with_alpha(180));
            plot.cell_size = 13.0;
            plot.cell_gap = 3.0;
            plot.month_label_height = 20.0;
            plot.week_label_width = 30.0;
            plot.show_dow_labels = vec![1, 3, 5];
            let has_width = common.width.is_some();
            let has_height = common.height.is_some();
            apply_common_base(&mut plot, common);
            if !has_width {
                plot.width = auto_w;
            }
            if !has_height {
                plot.height = auto_h;
            }
            plot.svg().map_err(|error| error.to_string())
        }
        "stat" | "kpi" => {
            if let Some(cols) = chart.columns
                && !(1..=8).contains(&cols)
            {
                return Err("stat columns must be between 1 and 8".into());
            }
            let sparkline_type = parse_enum_opt(
                chart.sparkline_type.as_deref(),
                "sparkline_type",
                &[("line", SparklineType::Line), ("bar", SparklineType::Bar)],
            )?
            .unwrap_or(SparklineType::Line);

            let mut stat_items = Vec::new();
            let input_cards = std::mem::take(&mut chart.cards);
            if !input_cards.is_empty() {
                for card in input_cards {
                    stat_items.push(build_stat_item(card)?);
                }
            } else if !chart.items.is_empty() {
                for item in std::mem::take(&mut chart.items) {
                    if !item.children.is_empty() {
                        return Err("stat items cannot contain nested children".into());
                    }
                    stat_items.push(build_stat_item(StatItemInput::from(item))?);
                }
            } else if let Some((_, samples)) = single_category_series(&categories, inputs) {
                let values = scalars(samples)?;
                for (label, value) in categories.into_iter().zip(values) {
                    stat_items.push(build_stat_item(StatItemInput {
                        label,
                        value: Some(value),
                        ..Default::default()
                    })?);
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
            plot.card_border_color = common
                .theme_primary
                .or_else(|| common.palette.first().copied());
            if let Some(subtle) = common.theme_surface_subtle {
                plot.card_background_color = Some(subtle);
            }
            let has_height = common.height.is_some();
            apply_common_base(&mut plot, common);
            if !has_height {
                plot.height = plot.natural_height().clamp(120.0, 1200.0);
            }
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
            let (parsed_nodes, parsed_links) = parse_network(
                std::mem::take(&mut chart.nodes),
                input_links,
                NetworkSpec {
                    kind: "chord",
                    allow_self_loop: false,
                    missing_link_value_err: Some("chord links require a positive value"),
                    require_positive_link_value: true,
                    node_categories: None,
                },
            )?;
            let nodes = parsed_nodes
                .into_iter()
                .map(|node| ChordNode {
                    name: node.name,
                    color: node.color,
                })
                .collect();
            let links = parsed_links
                .into_iter()
                .map(|link| ChordLink {
                    source: link.source,
                    target: link.target,
                    value: link.value,
                })
                .collect();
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
            draw_chart!(plot, common)
        }
        "tree" => {
            if chart.items.is_empty() {
                return Err("tree charts require an items hierarchy".into());
            }
            let orient = parse_enum_opt(
                chart.orient.as_deref(),
                "tree orient",
                &[("LR", "LR"), ("RL", "RL"), ("TB", "TB"), ("BT", "BT")],
            )?
            .map(str::to_owned);
            let layout = parse_enum_opt(
                chart.layout.as_deref(),
                "tree layout",
                &[("orthogonal", "orthogonal"), ("radial", "radial")],
            )?
            .map(str::to_owned);
            let edge_shape = parse_enum_opt(
                chart.edge_shape.as_deref(),
                "tree edge_shape",
                &[("curve", "curve"), ("polyline", "polyline")],
            )?
            .map(str::to_owned);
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
            draw_chart!(plot, common)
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
            let layout = parse_enum_opt(
                chart.layout.as_deref(),
                "graph layout",
                &[("force", "force"), ("circular", "circular")],
            )?
            .map(str::to_owned);
            let (parsed_nodes, parsed_links) = parse_network(
                input_nodes,
                input_links,
                NetworkSpec {
                    kind: "graph",
                    allow_self_loop: true,
                    missing_link_value_err: None,
                    require_positive_link_value: false,
                    node_categories: Some(&categories),
                },
            )?;
            let nodes = parsed_nodes
                .into_iter()
                .map(|node| GraphNode {
                    name: node.name,
                    value: node.value,
                    color: node.color,
                    category: node.category,
                })
                .collect();
            let links = parsed_links
                .into_iter()
                .map(|link| GraphLink {
                    source: link.source,
                    target: link.target,
                    value: link.value,
                })
                .collect();
            let mut plot = GraphChart::new(nodes, links);
            plot.layout = layout;
            plot.categories = categories;
            draw_chart!(plot, common)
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
            if inputs
                .iter()
                .any(|(_, values)| values.len() != categories.len())
            {
                return Err("series values must match the chart categories".into());
            }
            let axis = parse_enum_opt(
                chart.category_axis.as_deref(),
                "polar category_axis",
                &[("radius", PolarAxis::Radius), ("angle", PolarAxis::Angle)],
            )?
            .unwrap_or_else(|| {
                if common.kind.contains("radial") {
                    PolarAxis::Radius
                } else {
                    PolarAxis::Angle
                }
            });
            if let Some(angle) = chart.start_angle {
                parse_finite(angle, "polar start_angle")?;
            }
            let series = build_series(
                inputs,
                false,
                common.show_values,
                common.kind.contains("stacked"),
            )?;
            let mut plot = PolarBarChart::new(series, categories);
            plot.category_axis = axis;
            if let Some(cap) = chart.round_cap {
                plot.round_cap = cap;
            }
            if let Some(angle) = chart.start_angle {
                plot.start_angle = angle;
            }
            common.apply_y_axis(&mut plot.y_axis_configs);
            draw_chart!(plot, common)
        }
        "parallel" | "parallel-coordinates" => {
            if inputs.is_empty() {
                return Err("parallel charts require at least one series".into());
            }
            let max_len = inputs.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
            if max_len < 2 {
                return Err("parallel charts require at least 2 dimensions".into());
            }
            if !categories.is_empty()
                && (categories.len() < 2 || inputs.iter().any(|(_, v)| v.len() != categories.len()))
            {
                return Err(
                    "parallel chart series values must match categories (at least 2)".into(),
                );
            }
            let series = build_series(inputs, false, common.show_values, false)?;
            draw_chart!(ParallelChart::new(series, categories), common)
        }
        "theme-river" | "streamgraph" => {
            if inputs.is_empty() {
                return Err(format!(
                    "{} charts require at least one series",
                    common.kind
                ));
            }
            let max_len = inputs.iter().map(|(_, v)| v.len()).max().unwrap_or(0);
            if max_len < 2 {
                return Err(format!(
                    "{} charts require at least 2 time steps",
                    common.kind
                ));
            }
            if !categories.is_empty() && inputs.iter().any(|(_, v)| v.len() != categories.len()) {
                return Err(format!(
                    "{} series values must match the chart categories",
                    common.kind
                ));
            }
            let mut has_positive = false;
            let series = inputs
                .iter()
                .map(|(name, samples)| {
                    let values = nullable_scalars(samples)?;
                    if values.iter().flatten().any(|&v| v < 0.0) {
                        return Err(format!("{} values must be nonnegative", common.kind));
                    }
                    if values.iter().flatten().any(|&v| v > 0.0) {
                        has_positive = true;
                    }
                    let mut s = Series::from((name.as_str(), values));
                    s.label_show = common.show_values;
                    Ok(s)
                })
                .collect::<Result<Vec<_>, String>>()?;
            if !has_positive {
                return Err(format!(
                    "{} charts require at least one positive value",
                    common.kind
                ));
            }
            draw_chart!(ThemeRiverChart::new(series, categories), common)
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
            } else if let Some((_, samples)) = single_category_series(&categories, inputs) {
                let values = scalars(samples)?;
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
            draw_chart!(plot, common)
        }
        _ => unreachable!("handled by is_advanced_kind"),
    }
}

fn build_stat_item(card: StatItemInput) -> Result<StatItem, String> {
    let label = card.label.trim().to_owned();
    if label.is_empty() {
        return Err("stat items require non-empty labels".into());
    }
    let value_text = card.value_text.filter(|text| !text.trim().is_empty());
    let value = match card.value {
        Some(v) => parse_finite(v, "stat value")?,
        None if value_text.is_some() => NIL_VALUE,
        None => return Err(format!("stat item {label} requires value or value_text")),
    };
    let delta = card
        .delta
        .map(|d| parse_finite(d, "stat delta"))
        .transpose()?;
    if card.sparkline.len() > 64 {
        return Err("stat sparklines support at most 64 points".into());
    }
    let mut sparkline = Vec::with_capacity(card.sparkline.len());
    for point in card.sparkline {
        match point {
            Some(v) => sparkline.push(parse_finite(v, "stat sparkline")?),
            None => sparkline.push(NIL_VALUE),
        }
    }
    Ok(StatItem {
        label,
        value,
        value_text,
        unit: card.unit.filter(|text| !text.is_empty()),
        delta,
        delta_label: card.delta_label.filter(|text| !text.trim().is_empty()),
        sparkline,
        color: parse_optional_color(card.color.as_deref())?,
    })
}
