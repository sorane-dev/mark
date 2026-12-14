// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write;

use gpx::Waypoint;

use super::{Feature, Map, Point, Shape};
use crate::fence::{DiagramImage, attribute, render_image};

pub(crate) fn render(source: &str, attrs: &str) -> Result<String, String> {
    let view = attribute(attrs, "view");
    if !matches!(view.as_deref(), None | Some("both" | "map" | "profile")) {
        return Err("expected view=map, profile or both".into());
    }
    crate::fence::parse_xml(source, 65_536).map_err(|error| match error {
        roxmltree::Error::DtdDetected => "GPX document types are unsupported".into(),
        other => other.to_string(),
    })?;
    let gpx = gpx::read(source.as_bytes()).map_err(|error| error.to_string())?;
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
            background: false,
        };
        profile.segment(&positions, points)?;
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
            background: false,
        };
        map.shapes.push(Shape::Point(point, feature));
    }

    let mut html = String::new();
    if view.as_deref() != Some("profile") {
        let labels = attribute(attrs, "labels").as_deref() != Some("false");
        let legend = attribute(attrs, "legend").as_deref() == Some("true");
        html.push_str(&render_image(
            source,
            "gpx",
            attrs,
            DiagramImage::Svg(map.svg(labels, legend)?),
        )?);
    }
    if view.as_deref() != Some("map") {
        if let Some(svg) = profile.svg() {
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
        } else if view.as_deref() == Some("profile") {
            return Err("no track or route elevations".into());
        }
    }
    Ok(html)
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
    sections: Vec<Vec<Point>>,
}

impl Profile {
    fn segment(&mut self, positions: &[Point], points: &[Waypoint]) -> Result<(), String> {
        let mut section = Vec::new();
        for (index, (position, point)) in positions.iter().zip(points).enumerate() {
            if index > 0 {
                self.distance += distance(positions[index - 1], *position);
            }
            if let Some(height) = point.elevation {
                if !height.is_finite() || height.abs() > 1.0e7 {
                    return Err("GPX elevation must be a finite height in metres".into());
                }
                section.push((self.distance, height));
            } else if !section.is_empty() {
                self.sections.push(std::mem::take(&mut section));
            }
        }
        if !section.is_empty() {
            self.sections.push(section);
        }
        Ok(())
    }

    fn svg(&self) -> Option<String> {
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
        let mut svg = String::from(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="720" height="194" viewBox="0 0 720 194" role="img"><title>Elevation profile</title><path d="M82 25V148H690 M82 25H690" fill="none" stroke="#94a3b8"/><g font-family="sans-serif" font-size="13" fill="#26374b">"##,
        );
        write!(svg, r#"<text x="76" y="30" text-anchor="end">{high:.0} m</text><text x="76" y="151" text-anchor="end">{low:.0} m</text><text x="82" y="174">0 km</text><text x="690" y="174" text-anchor="end">{:.2} km</text></g>"#, self.distance / 1000.0).unwrap();
        for section in &self.sections {
            if let [point] = section.as_slice() {
                let (x, y) = project(*point);
                write!(
                    svg,
                    r##"<circle cx="{x:.2}" cy="{y:.2}" r="3" fill="#12687c"/>"##
                )
                .unwrap();
            } else {
                svg.push_str(
                    r##"<polyline fill="none" stroke="#12687c" stroke-width="2.5" points=""##,
                );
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
