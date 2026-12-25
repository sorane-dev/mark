// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write;

use gpx::Waypoint;

use super::{Feature, Map, MapOptions, Point, Shape};
use crate::{
    fence::{DiagramImage, attribute, render_image},
    inline::escape,
};

struct GpxImages {
    view: Option<String>,
    map: Option<String>,
    profile: Option<String>,
}

pub(crate) fn render(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    let view = attribute(attrs, "view");
    let need_profile = view.as_deref() != Some("map");
    let GpxImages { view, map, profile } = build_svgs(source, attrs, theme, view, need_profile)?;
    let mut html = String::new();
    if let Some(svg) = map {
        html.push_str(&render_image(source, "gpx", attrs, DiagramImage::Svg(svg))?);
    }
    if let Some(svg) = profile {
        let profile_attrs = if view.as_deref() == Some("profile") {
            attrs
        } else {
            ""
        };
        html.push_str(&render_image(
            source,
            "gpx-profile",
            profile_attrs,
            DiagramImage::Svg(svg),
        )?);
    }
    crate::disclosure::maybe_append_source(&mut html, source, "gpx", attrs)?;
    Ok(html)
}

pub(crate) fn render_svg_only(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    let view = attribute(attrs, "view");
    let need_profile = view.as_deref() == Some("profile");
    let images = build_svgs(source, attrs, theme, view, need_profile)?;
    images
        .map
        .or(images.profile)
        .ok_or_else(|| "no GPX geometry".into())
}

fn build_svgs(
    source: &str,
    attrs: &str,
    theme: Option<&crate::Theme>,
    view: Option<String>,
    need_profile: bool,
) -> Result<GpxImages, String> {
    if !matches!(view.as_deref(), None | Some("both" | "map" | "profile")) {
        return Err("expected view=map, profile or both".into());
    }
    let doc = crate::fence::parse_xml(source, 65_536).map_err(|error| match error {
        roxmltree::Error::DtdDetected => "GPX document types are unsupported".into(),
        other => other.to_string(),
    })?;
    let canonical = canonicalize_gpx_xml(&doc);
    let gpx = gpx::read(canonical.as_bytes()).map_err(|error| error.to_string())?;
    let mut map = Map {
        shapes: Vec::new(),
        count: 0,
        arcs: Vec::new(),
        transform: None,
    };
    let mut profile = Profile::default();
    let tracks = gpx.tracks.iter().flat_map(|track| {
        track
            .segments
            .iter()
            .map(|segment| (track.name.as_deref(), &segment.points))
    });
    let routes = gpx
        .routes
        .iter()
        .map(|route| (route.name.as_deref(), &route.points));
    for (name, points) in tracks.chain(routes) {
        let positions = points
            .iter()
            .map(|point| position(&mut map, point))
            .collect::<Result<Vec<_>, _>>()?;
        let feature = Feature {
            name: name.unwrap_or_default(),
            ..Feature::default()
        };
        if need_profile {
            profile.segment(&positions, points)?;
        } else {
            Profile::validate_elevations(points)?;
        }
        match positions.as_slice() {
            [] => {}
            [point] => map.shapes.push(Shape::Point(*point, feature)),
            _ => map.shapes.push(Shape::Line(positions, feature)),
        }
    }
    for waypoint in &gpx.waypoints {
        let point = position(&mut map, waypoint)?;
        let feature = Feature {
            name: waypoint.name.as_deref().unwrap_or_default(),
            ..Feature::default()
        };
        map.shapes.push(Shape::Point(point, feature));
    }

    let map_svg = if view.as_deref() != Some("profile") {
        let labels = attribute(attrs, "labels").as_deref() != Some("false");
        let legend = attribute(attrs, "legend").as_deref() == Some("true");
        let scale = attribute(attrs, "scale").as_deref() == Some("true");
        let north = attribute(attrs, "north").as_deref() == Some("true");
        let options = MapOptions {
            labels,
            legend,
            scale,
            north,
            theme,
        };
        Some(map.svg(&options)?)
    } else {
        None
    };
    let profile_svg = if need_profile {
        let stroke_color = theme
            .and_then(|t| t.chart_colors().first())
            .map(String::as_str)
            .unwrap_or("#12687c");
        let text_color = theme.and_then(|t| t.color("text")).unwrap_or("#26374b");
        if let Some(svg) = profile.svg(stroke_color, text_color) {
            Some(svg)
        } else if view.as_deref() == Some("profile") {
            return Err("no track or route elevations".into());
        } else {
            None
        }
    } else {
        None
    };
    Ok(GpxImages {
        view,
        map: map_svg,
        profile: profile_svg,
    })
}

fn position(map: &mut Map<'_>, waypoint: &Waypoint) -> Result<Point, String> {
    map.count += 1;
    if map.count > 20_000 {
        return Err("map exceeds 20,000 coordinates".into());
    }
    let point = waypoint.point();
    map.transform_point((point.x(), point.y()))
}

#[derive(Default)]
struct Profile {
    distance: f64,
    gain: f64,
    loss: f64,
    sections: Vec<Vec<Point>>,
}

impl Profile {
    fn validate_elevations(points: &[Waypoint]) -> Result<(), String> {
        for point in points {
            if let Some(height) = point.elevation
                && (!height.is_finite() || height.abs() > 1.0e7)
            {
                return Err("GPX elevation must be a finite height in metres".into());
            }
        }
        Ok(())
    }

    fn segment(&mut self, positions: &[Point], points: &[Waypoint]) -> Result<(), String> {
        let mut section = Vec::new();
        let mut prev_height: Option<f64> = None;
        for (index, (position, point)) in positions.iter().zip(points).enumerate() {
            if index > 0 {
                self.distance += distance(positions[index - 1], *position);
            }
            if let Some(height) = point.elevation {
                if !height.is_finite() || height.abs() > 1.0e7 {
                    return Err("GPX elevation must be a finite height in metres".into());
                }
                if !section.is_empty()
                    && let Some(prev) = prev_height
                {
                    let delta = height - prev;
                    if delta > 0.0 {
                        self.gain += delta;
                    } else {
                        self.loss -= delta;
                    }
                }
                prev_height = Some(height);
                section.push((self.distance, height));
            } else if !section.is_empty() {
                self.sections.push(std::mem::take(&mut section));
                prev_height = None;
            } else {
                prev_height = None;
            }
        }
        if !section.is_empty() {
            self.sections.push(section);
        }
        Ok(())
    }

    fn svg(&self, stroke_color: &str, text_color: &str) -> Option<String> {
        let (low, high) = self
            .sections
            .iter()
            .flatten()
            .map(|(_, height)| *height)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), height| {
                (low.min(height), high.max(height))
            });
        if !low.is_finite() {
            return None;
        }
        let low = low.floor();
        let high = high.ceil().max(low + 1.0);
        let project = |(distance, height): Point| {
            (
                82.0 + 608.0 * distance / self.distance.max(1.0),
                148.0 - 123.0 * (height - low) / (high - low),
            )
        };
        let color = escape(stroke_color);
        let ink = escape(text_color);
        let mut svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="720" height="194" viewBox="0 0 720 194" role="img"><title>Elevation profile</title><path d="M82 25V148H690 M82 25H690" fill="none" stroke="#94a3b8"/><path d="M82 86.5H690" fill="none" stroke="#cbd5e1" stroke-dasharray="4 4"/><g font-family="sans-serif" font-size="13" fill="{ink}">"##,
        );
        write!(
            svg,
            r#"<text x="76" y="30" text-anchor="end">{high:.0} m</text>"#
        )
        .unwrap();
        if high - low >= 2.0 {
            let mid = (high + low) / 2.0;
            write!(
                svg,
                r#"<text x="76" y="90" text-anchor="end">{mid:.0} m</text>"#
            )
            .unwrap();
        }
        write!(
            svg,
            r#"<text x="76" y="151" text-anchor="end">{low:.0} m</text><text x="82" y="174">0 km</text>"#
        )
        .unwrap();
        if self.gain > 0.0 || self.loss > 0.0 {
            write!(
                svg,
                r#"<text x="386" y="174" text-anchor="middle">↑ +{:.0} m / ↓ -{:.0} m</text>"#,
                self.gain, self.loss
            )
            .unwrap();
        }
        write!(
            svg,
            r#"<text x="690" y="174" text-anchor="end">{:.2} km</text></g>"#,
            self.distance / 1000.0
        )
        .unwrap();
        for section in &self.sections {
            if let [point] = section.as_slice() {
                let (x, y) = project(*point);
                write!(
                    svg,
                    r#"<circle cx="{x:.2}" cy="{y:.2}" r="3" fill="{color}"/>"#
                )
                .unwrap();
            } else {
                let first = project(section[0]);
                let last = project(section[section.len() - 1]);
                write!(svg, r#"<path d="M{:.2} 148 "#, first.0).unwrap();
                for point in section {
                    let (x, y) = project(*point);
                    write!(svg, "L{x:.2} {y:.2} ").unwrap();
                }
                write!(
                    svg,
                    r#"L{:.2} 148 Z" fill="{color}" fill-opacity="0.12"/>"#,
                    last.0
                )
                .unwrap();
                write!(
                    svg,
                    r#"<polyline fill="none" stroke="{color}" stroke-width="2.5" points=""#
                )
                .unwrap();
                for point in section {
                    let (x, y) = project(*point);
                    write!(svg, "{x:.2},{y:.2} ").unwrap();
                }
                svg.push_str("\"/>");
            }
        }
        svg.push_str("</svg>");
        Some(svg)
    }
}

fn distance((lon1, lat1): Point, (lon2, lat2): Point) -> f64 {
    let half_lon = ((lon2 - lon1).to_radians() / 2.0).sin();
    let half_lat = ((lat2 - lat1).to_radians() / 2.0).sin();
    let angle =
        half_lat.powi(2) + lat1.to_radians().cos() * lat2.to_radians().cos() * half_lon.powi(2);
    2.0 * 6_371_008.8 * angle.clamp(0.0, 1.0).sqrt().asin()
}

fn canonicalize_gpx_xml(doc: &roxmltree::Document<'_>) -> String {
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
    write_canonical_xml_node(doc.root_element(), &mut out);
    out
}

fn write_canonical_xml_node(node: roxmltree::Node<'_, '_>, out: &mut String) {
    match node.node_type() {
        roxmltree::NodeType::Element => {
            let local = node.tag_name().name();
            let qname = if let Some(ns) = node.tag_name().namespace()
                && let Some(prefix) = node.lookup_prefix(ns)
            {
                format!("{prefix}:{local}")
            } else {
                local.to_owned()
            };
            out.push('<');
            out.push_str(&qname);

            let parent_ns: Vec<(Option<&str>, &str)> = node
                .parent_element()
                .map(|p| p.namespaces().map(|ns| (ns.name(), ns.uri())).collect())
                .unwrap_or_default();
            for ns in node.namespaces() {
                if parent_ns.contains(&(ns.name(), ns.uri())) {
                    continue;
                }
                match ns.name() {
                    Some(prefix) => {
                        let _ = write!(out, r#" xmlns:{prefix}="{}""#, escape(ns.uri()));
                    }
                    None => {
                        let _ = write!(out, r#" xmlns="{}""#, escape(ns.uri()));
                    }
                }
            }

            for attr in node.attributes() {
                let attr_local = attr.name();
                let aqname = if let Some(ns) = attr.namespace() {
                    if ns == "http://www.w3.org/XML/1998/namespace" {
                        format!("xml:{attr_local}")
                    } else if let Some(prefix) = node.lookup_prefix(ns) {
                        format!("{prefix}:{attr_local}")
                    } else {
                        attr_local.to_owned()
                    }
                } else {
                    attr_local.to_owned()
                };
                let _ = write!(out, r#" {aqname}="{}""#, escape(attr.value()));
            }

            if !node.has_children() {
                out.push_str("/>");
                return;
            }
            out.push('>');
            for child in node.children() {
                write_canonical_xml_node(child, out);
            }
            let _ = write!(out, "</{qname}>");
        }
        roxmltree::NodeType::Text => {
            if let Some(text) = node.text() {
                out.push_str(&escape(text));
            }
        }
        roxmltree::NodeType::Root | roxmltree::NodeType::Comment | roxmltree::NodeType::PI => {}
    }
}
