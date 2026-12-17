// SPDX-License-Identifier: MIT OR Apache-2.0

use puml::ast::{
    DiagramKind, PName, SName, SelectorChain, SelectorSegment, Statement, StatementKind,
};
use puml::model::{FamilyStyle, NormalizedDocument};
use puml::source::Span;
use puml::theme::{MindMapDepthStyle, MindMapStyle};

use super::{DiagramImage, render_image};

pub(super) fn render(
    source: &str,
    language: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    let svg = plantuml(source, theme)?;
    let mut html = render_image(source, language, attrs, DiagramImage::Svg(svg))?;
    crate::disclosure::maybe_append_source(&mut html, source, language, attrs)?;
    Ok(html)
}

pub(super) fn render_svg(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    plantuml(source, theme)
}

struct PlantumlPalette<'a> {
    ink: &'a str,
    border: &'a str,
    fill: &'a str,
    note_fill: &'a str,
    accent: &'a str,
    muted_border: &'a str,
}

impl<'a> PlantumlPalette<'a> {
    fn from_theme(theme: &'a crate::Theme) -> Self {
        let dark = theme.is_dark();
        Self {
            ink: theme
                .color("text")
                .unwrap_or(if dark { "#f1f5f9" } else { "#0f172a" }),
            border: theme
                .color("primary")
                .unwrap_or(if dark { "#60a5fa" } else { "#1e293b" }),
            fill: theme
                .color("surface_subtle")
                .unwrap_or(if dark { "#1e293b" } else { "#f0f4f8" }),
            note_fill: theme.color("surface_subtle").unwrap_or(if dark {
                "#273449"
            } else {
                "#fef9c3"
            }),
            accent: theme
                .chart_colors()
                .first()
                .map(String::as_str)
                .or_else(|| theme.color("primary"))
                .unwrap_or(if dark { "#60a5fa" } else { "#1d4ed8" }),
            muted_border: theme
                .color("text_muted")
                .or_else(|| theme.color("primary"))
                .unwrap_or(if dark { "#64748b" } else { "#94a3b8" }),
        }
    }

    fn default_skinparams(&self, kind: DiagramKind) -> Vec<(&'static str, &str)> {
        match kind {
            DiagramKind::Sequence => vec![
                ("arrowColor", self.ink),
                ("messageLineColor", self.ink),
                ("lifelineBorderColor", self.border),
                ("participantBackgroundColor", self.fill),
                ("participantBorderColor", self.border),
                ("participantFontColor", self.ink),
                ("noteBackgroundColor", self.note_fill),
                ("noteBorderColor", self.border),
                ("groupBackgroundColor", self.fill),
                ("groupBorderColor", self.border),
                ("sequenceGroupHeaderFontColor", self.ink),
                ("referenceBackgroundColor", self.fill),
                ("referenceBorderColor", self.border),
            ],
            DiagramKind::Class | DiagramKind::Object | DiagramKind::UseCase => vec![
                ("backgroundColor", self.fill),
                ("classHeaderBackgroundColor", self.fill),
                ("borderColor", self.border),
                ("fontColor", self.ink),
                ("classMemberFontColor", self.ink),
                ("arrowColor", self.ink),
            ],
            DiagramKind::Component | DiagramKind::Deployment => vec![
                ("componentBackgroundColor", self.fill),
                ("componentBorderColor", self.border),
                ("interfaceBackgroundColor", self.note_fill),
                ("componentFontColor", self.ink),
                ("componentArrowColor", self.ink),
            ],
            DiagramKind::Activity => vec![
                ("activityBackgroundColor", self.fill),
                ("borderColor", self.border),
                ("activityDiamondBackgroundColor", self.note_fill),
                ("activityBarColor", self.border),
                ("activityFontColor", self.ink),
                ("activityArrowColor", self.ink),
            ],
            DiagramKind::State => vec![
                ("stateBackgroundColor", self.fill),
                ("stateBorderColor", self.border),
                ("stateArrowColor", self.ink),
                ("stateStartColor", self.border),
                ("stateFontColor", self.ink),
            ],
            DiagramKind::Timing => vec![
                ("timingAxisColor", self.ink),
                ("timingGridColor", self.muted_border),
                ("timingSignalBackgroundColor", self.fill),
                ("timingSignalBorderColor", self.border),
                ("timingArrowColor", self.accent),
                ("timingFontColor", self.ink),
            ],
            DiagramKind::Chart => vec![
                ("chartAxisColor", self.ink),
                ("chartGridColor", self.muted_border),
                ("chartSeriesColor", self.accent),
                ("chartBarColor", self.accent),
                ("chartLineColor", self.accent),
                ("chartPieBorderColor", self.border),
                ("chartFontColor", self.ink),
            ],
            DiagramKind::MindMap | DiagramKind::Wbs => vec![
                ("arrowColor", self.ink),
                ("participantBackgroundColor", self.fill),
                ("participantBorderColor", self.border),
                ("participantFontColor", self.ink),
                ("groupBackgroundColor", self.fill),
                ("groupBorderColor", self.border),
                ("noteBackgroundColor", self.note_fill),
                ("noteBorderColor", self.border),
            ],
            DiagramKind::Gantt | DiagramKind::Chronology | DiagramKind::Nwdiag => {
                vec![("borderColor", self.border), ("fontColor", self.ink)]
            }
            _ => Vec::new(),
        }
    }
}

fn plantuml(source: &str, theme: Option<&crate::Theme>) -> Result<String, String> {
    if source
        .lines()
        .any(|line| line.trim_start().starts_with('!'))
    {
        return Err("PlantUML preprocessor directives are disabled in Markdown fences".into());
    }
    let active_theme = theme.filter(|t| {
        t.color("primary").is_some()
            || t.color("surface_subtle").is_some()
            || t.color("text").is_some()
            || t.is_dark()
    });
    let (mut svg, explicit_background) = if is_specialized_source(source) {
        let svg = puml::render_source_to_svg(source).map_err(|error| error.message)?;
        let header = source.trim_start().lines().next().unwrap_or_default();
        let lower_header = header.to_ascii_lowercase();
        let ditaa_bg = starts_with_ignore_ascii_case(header, "@startditaa")
            && lower_header.find("background=").is_some_and(|pos| {
                header[pos + "background=".len()..]
                    .chars()
                    .next()
                    .is_some_and(|c| !c.is_whitespace())
            });
        (svg, ditaa_bg)
    } else {
        let mut document = puml::parse(source).map_err(|error| error.message)?;
        let explicit = has_explicit_background(&document);
        let has_user_theme = document
            .statements
            .iter()
            .any(|statement| matches!(statement.kind, StatementKind::Theme(_)));
        let palette = active_theme
            .filter(|_| !has_user_theme)
            .map(PlantumlPalette::from_theme);
        if let Some(ref palette) = palette {
            let injected = palette
                .default_skinparams(document.kind)
                .into_iter()
                .map(|(key, value)| Statement {
                    span: Span::default(),
                    kind: StatementKind::SkinParam {
                        key: key.to_owned(),
                        value: value.to_owned(),
                    },
                })
                .collect::<Vec<_>>();
            document.statements.splice(0..0, injected);
        }
        let mut model = puml::normalize_family(document).map_err(|error| error.message)?;
        if let Some(ref palette) = palette
            && let NormalizedDocument::Family(ref mut fam) = model
            && matches!(fam.kind, DiagramKind::MindMap | DiagramKind::Wbs)
        {
            if fam.family_style.is_none() {
                fam.family_style = Some(FamilyStyle::MindMap(MindMapStyle::default()));
            }
            if let Some(FamilyStyle::MindMap(ref mut ms)) = fam.family_style {
                for depth in 0..=5 {
                    ms.depth_styles
                        .entry(depth)
                        .or_insert_with(|| MindMapDepthStyle {
                            background_color: Some(palette.fill.to_owned()),
                            font_color: Some(palette.ink.to_owned()),
                            border_color: Some(palette.border.to_owned()),
                        });
                }
            }
        }
        let pages = puml::render_svg_pages_from_model(&model);
        if pages.len() > 1 {
            return Err("multiple pages detected; use render_source_to_svgs or --multi".into());
        }
        (pages.into_iter().next().unwrap_or_default(), explicit)
    };
    if !explicit_background {
        strip_canvas_backgrounds(&mut svg);
    }
    Ok(svg)
}

fn starts_with_ignore_ascii_case(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn is_specialized_source(source: &str) -> bool {
    let trimmed = source.trim_start();
    [
        "@startregex",
        "@startebnf",
        "@startmath",
        "@startlatex",
        "@startditaa",
    ]
    .iter()
    .any(|prefix| starts_with_ignore_ascii_case(trimmed, prefix))
}

fn strip_canvas_backgrounds(svg: &mut String) {
    let Ok(doc) = super::parse_xml(svg, 32_768) else {
        return;
    };
    let root = doc.root_element();
    let vb: Vec<&str> = root
        .attribute("viewBox")
        .map(|v| {
            v.split(|c: char| c.is_ascii_whitespace() || c == ',')
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let (vb_x, vb_y, vb_w, vb_h) = match vb.as_slice() {
        [x, y, w, h] => (Some(*x), Some(*y), Some(*w), Some(*h)),
        _ => (None, None, None, None),
    };
    let root_w = root.attribute("width");
    let root_h = root.attribute("height");

    let mut drawn = root.children().filter(|node| {
        node.is_element()
            && !matches!(
                node.tag_name().name(),
                "defs" | "style" | "title" | "desc" | "metadata"
            )
    });

    let mut strip_ranges: Vec<std::ops::Range<usize>> = Vec::new();
    let first = drawn.next();
    let first_is_full_canvas =
        first.is_some_and(|node| is_full_canvas_rect(node, root_w, root_h, vb_x, vb_y, vb_w, vb_h));
    if first_is_full_canvas && let Some(rect) = first {
        strip_ranges.push(rect.range());
    }

    // Chronology diagrams emit a full-canvas background rect followed by a
    // full-height right-pane rect.
    if root.attribute("data-chronology-renderer").is_some()
        && let Some(pane) = if first_is_full_canvas {
            drawn.next()
        } else {
            first
        }
        && is_chronology_pane_rect(pane, root_h, vb_y, vb_h)
    {
        strip_ranges.push(pane.range());
    }

    // Timing diagrams emit alternating full-width white/#f8fafc row backdrop rects.
    let is_timing = root
        .children()
        .any(|node| node.has_tag_name("metadata") && node.attribute("data-timing-style").is_some());
    if is_timing {
        for node in root.children().filter(roxmltree::Node::is_element) {
            if is_timing_row_backdrop(node, root_w, vb_x, vb_w) {
                strip_ranges.push(node.range());
            }
        }
    }

    strip_ranges.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));
    let mut prev_start = usize::MAX;
    for range in strip_ranges {
        if range.end <= prev_start {
            prev_start = range.start;
            svg.replace_range(range, "");
        }
    }
}

fn same_number(a: &str, b: &str) -> bool {
    a == b
        || a.parse::<f64>()
            .ok()
            .zip(b.parse::<f64>().ok())
            .is_some_and(|(x, y)| (x - y).abs() < 1e-6)
}

fn matches_extent(attr: Option<&str>, root_edge: Option<&str>, vb_edge: Option<&str>) -> bool {
    let Some(size) = attr else {
        return false;
    };
    size == "100%"
        || root_edge.is_some_and(|edge| same_number(size, edge))
        || vb_edge.is_some_and(|edge| same_number(size, edge))
}

fn matches_origin(attr: Option<&str>, vb_origin: Option<&str>) -> bool {
    match attr {
        None => true,
        Some(pos) => {
            same_number(pos, "0") || vb_origin.is_some_and(|origin| same_number(pos, origin))
        }
    }
}

fn is_unstroked_filled_rect(node: roxmltree::Node<'_, '_>) -> bool {
    node.has_tag_name("rect")
        && node.attribute("fill").is_some()
        && matches!(node.attribute("stroke"), None | Some("none"))
}

fn is_full_canvas_rect(
    node: roxmltree::Node<'_, '_>,
    root_w: Option<&str>,
    root_h: Option<&str>,
    vb_x: Option<&str>,
    vb_y: Option<&str>,
    vb_w: Option<&str>,
    vb_h: Option<&str>,
) -> bool {
    is_unstroked_filled_rect(node)
        && matches_extent(node.attribute("width"), root_w, vb_w)
        && matches_extent(node.attribute("height"), root_h, vb_h)
        && matches_origin(node.attribute("x"), vb_x)
        && matches_origin(node.attribute("y"), vb_y)
}

fn is_chronology_pane_rect(
    node: roxmltree::Node<'_, '_>,
    root_h: Option<&str>,
    vb_y: Option<&str>,
    vb_h: Option<&str>,
) -> bool {
    is_unstroked_filled_rect(node)
        && node.attribute("class").is_none()
        && matches_origin(node.attribute("y"), vb_y)
        && matches_extent(node.attribute("height"), root_h, vb_h)
}

fn is_timing_row_backdrop(
    node: roxmltree::Node<'_, '_>,
    root_w: Option<&str>,
    vb_x: Option<&str>,
    vb_w: Option<&str>,
) -> bool {
    is_unstroked_filled_rect(node)
        && node.attribute("class").is_none()
        && matches_origin(node.attribute("x"), vb_x)
        && matches_extent(node.attribute("width"), root_w, vb_w)
        && matches!(node.attribute("fill"), Some("#ffffff" | "#f8fafc"))
}

fn is_canvas_background_key(key: &str) -> bool {
    key.eq_ignore_ascii_case("backgroundcolor")
        || key.eq_ignore_ascii_case("saltbackgroundcolor")
        || key.eq_ignore_ascii_case("canvascolor")
        || key.eq_ignore_ascii_case("chartbackgroundcolor")
        || key.eq_ignore_ascii_case("ganttbackgroundcolor")
        || key.eq_ignore_ascii_case("ganttdiagrambackgroundcolor")
}

fn is_canvas_style_selector(path: &[SelectorChain]) -> bool {
    path.is_empty()
        || path.iter().all(|chain| {
            chain.segments.iter().all(|seg| {
                matches!(
                    seg,
                    SelectorSegment::Tag(
                        SName::Root
                            | SName::Document
                            | SName::ActivityDiagram
                            | SName::ClassDiagram
                            | SName::ComponentDiagram
                            | SName::ChenEerDiagram
                            | SName::FilesDiagram
                            | SName::GanttDiagram
                            | SName::GitDiagram
                            | SName::JsonDiagram
                            | SName::MindmapDiagram
                            | SName::NwdiagDiagram
                            | SName::ObjectDiagram
                            | SName::PacketdiagDiagram
                            | SName::SaltDiagram
                            | SName::SequenceDiagram
                            | SName::StateDiagram
                            | SName::TimingDiagram
                            | SName::WbsDiagram
                            | SName::YamlDiagram
                            | SName::ChartDiagram
                    )
                )
            })
        })
}

fn has_explicit_background(doc: &puml::ast::Document) -> bool {
    doc.statements
        .iter()
        .any(|statement| match &statement.kind {
            StatementKind::SkinParam { key, .. } => is_canvas_background_key(key),
            StatementKind::StyleParam {
                selector,
                key,
                property,
                ..
            } => {
                if let Some(k) = key {
                    is_canvas_background_key(k)
                } else {
                    property.eq_ignore_ascii_case("backgroundcolor")
                        && selector.as_deref().is_none_or(|s| {
                            matches!(
                                s.to_ascii_lowercase().as_str(),
                                "root" | "document" | "canvas"
                            )
                        })
                }
            }
            StatementKind::StyleBlock(block) => block.rules.iter().any(|rule| {
                rule.properties.contains_key(&PName::BackgroundColor)
                    && is_canvas_style_selector(&rule.selector_path)
            }),
            _ => false,
        })
}
