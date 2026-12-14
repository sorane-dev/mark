// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;
use std::{collections::BTreeSet, fmt::Write};

use crate::inline::escape;

pub(crate) mod gpx_preview;

type Point = (f64, f64);

#[derive(Clone, Copy, Default)]
struct Feature<'a> {
    name: &'a str,
    background: bool,
}

enum Shape<'a> {
    Point(Point, Feature<'a>),
    Line(Vec<Point>, Feature<'a>),
    Polygon(Vec<Vec<Point>>, Feature<'a>),
}

impl<'a> Shape<'a> {
    fn feature(&self) -> Feature<'a> {
        match self {
            Self::Point(_, feature) | Self::Line(_, feature) | Self::Polygon(_, feature) => {
                *feature
            }
        }
    }

    fn kind(&self) -> usize {
        match self {
            Self::Point(..) => 0,
            Self::Line(..) => 1,
            Self::Polygon(..) => 2,
        }
    }
}

struct Map<'a> {
    shapes: Vec<Shape<'a>>,
    count: usize,
    arcs: Vec<Vec<Point>>,
    transform: Option<(Point, Point)>,
}

pub(crate) fn render(
    source: &str,
    topology: bool,
    labels: bool,
    legend: bool,
) -> Result<String, String> {
    let root: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
    let mut map = Map {
        shapes: Vec::new(),
        count: 0,
        arcs: Vec::new(),
        transform: None,
    };
    if topology {
        if root["type"] != "Topology" {
            return Err("expected a Topology".into());
        }
        if !root["transform"].is_null() {
            let scale = pair(&root["transform"]["scale"])?;
            let translate = pair(&root["transform"]["translate"])?;
            map.transform = Some((scale, translate));
        }
        let arcs = root["arcs"].as_array().ok_or("missing topology arcs")?;
        for arc in arcs {
            let mut current = (0.0, 0.0);
            let mut points = Vec::new();
            for coord in arc.as_array().ok_or("invalid arc")? {
                let (x, y) = pair(coord)?;
                if map.transform.is_some() {
                    current.0 += x;
                    current.1 += y;
                } else {
                    current = (x, y);
                }
                points.push(map.transform_point(current)?);
                map.count += 1;
                if map.count > 20_000 {
                    return Err("map exceeds 20,000 coordinates".into());
                }
            }
            map.arcs.push(points);
        }
        let objects = root["objects"]
            .as_object()
            .ok_or("missing topology objects")?;
        for object in objects.values() {
            map.geometry(object, Feature::default(), true, 0)?;
        }
    } else {
        map.geometry(&root, Feature::default(), false, 0)?;
    }
    map.svg(labels, legend)
}

fn pair(value: &Value) -> Result<Point, String> {
    let a = value.as_array().ok_or("expected coordinate pair")?;
    if a.len() < 2 {
        return Err("expected coordinate pair".into());
    }
    let x = a[0]
        .as_f64()
        .filter(|n| n.is_finite())
        .ok_or("invalid longitude")?;
    let y = a[1]
        .as_f64()
        .filter(|n| n.is_finite())
        .ok_or("invalid latitude")?;
    Ok((x, y))
}

fn feature<'a>(object: &'a Value, inherited: Feature<'a>) -> Feature<'a> {
    let properties = &object["properties"];
    Feature {
        name: properties["name"]
            .as_str()
            .or_else(|| properties["title"].as_str())
            .unwrap_or(inherited.name),
        background: inherited.background || properties["role"] == "basemap",
    }
}

impl<'a> Map<'a> {
    fn transform_point(&self, (x, y): Point) -> Result<Point, String> {
        let (x, y) = match self.transform {
            Some(((sx, sy), (tx, ty))) => (x * sx + tx, y * sy + ty),
            None => (x, y),
        };
        if !(-180.0..=180.0).contains(&x) || !(-90.0..=90.0).contains(&y) {
            return Err("coordinates must be longitude and latitude in degrees".into());
        }
        Ok((x, y))
    }

    fn point(&mut self, value: &Value, topology: bool) -> Result<Point, String> {
        self.count += 1;
        if self.count > 20_000 {
            return Err("map exceeds 20,000 coordinates".into());
        }
        let p = pair(value)?;
        if topology {
            self.transform_point(p)
        } else {
            if !(-180.0..=180.0).contains(&p.0) || !(-90.0..=90.0).contains(&p.1) {
                return Err("coordinates must be longitude and latitude in degrees".into());
            }
            Ok(p)
        }
    }

    fn line(&mut self, value: &Value, topology: bool) -> Result<Vec<Point>, String> {
        let mut points = Vec::new();
        for item in value.as_array().ok_or("expected coordinate array")? {
            if topology {
                let index = item.as_i64().ok_or("invalid arc index")?;
                let decoded = if index < 0 { !index } else { index };
                let arc = self
                    .arcs
                    .get(usize::try_from(decoded).map_err(|_| "invalid arc index")?)
                    .ok_or("unknown arc index")?;
                let first = if index < 0 { arc.last() } else { arc.first() };
                let skip = if let (Some(last), Some(first)) = (points.last(), first) {
                    if last != first {
                        return Err("topology arcs do not connect".into());
                    }
                    1
                } else {
                    0
                };
                self.count += arc.len().saturating_sub(skip);
                if self.count > 20_000 {
                    return Err("map exceeds 20,000 coordinates".into());
                }
                if index < 0 {
                    points.extend(arc.iter().rev().skip(skip).copied());
                } else {
                    points.extend(arc.iter().skip(skip).copied());
                }
            } else {
                points.push(self.point(item, false)?);
            }
        }
        if points.len() < 2 {
            return Err("line needs at least two positions".into());
        }
        Ok(points)
    }

    fn geometry(
        &mut self,
        object: &'a Value,
        inherited: Feature<'a>,
        topology: bool,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 32 {
            return Err("map exceeds geometry limits".into());
        }
        if object.is_null() {
            return Ok(());
        }
        let feature = feature(object, inherited);
        match object["type"].as_str().ok_or("missing geometry type")? {
            "FeatureCollection" => {
                for f in object["features"].as_array().ok_or("missing features")? {
                    self.geometry(f, feature, false, depth + 1)?;
                }
            }
            "Feature" => self.geometry(&object["geometry"], feature, false, depth + 1)?,
            "GeometryCollection" => {
                for g in object["geometries"]
                    .as_array()
                    .ok_or("missing geometries")?
                {
                    self.geometry(g, feature, topology, depth + 1)?;
                }
            }
            "Point" => {
                let p = self.point(&object["coordinates"], topology)?;
                self.shapes.push(Shape::Point(p, feature));
            }
            "MultiPoint" => {
                for p in object["coordinates"].as_array().ok_or("missing points")? {
                    let p = self.point(p, topology)?;
                    self.shapes.push(Shape::Point(p, feature));
                }
            }
            "LineString" => {
                let line = self.line(
                    if topology {
                        &object["arcs"]
                    } else {
                        &object["coordinates"]
                    },
                    topology,
                )?;
                self.shapes.push(Shape::Line(line, feature));
            }
            "MultiLineString" => {
                for line in (if topology {
                    &object["arcs"]
                } else {
                    &object["coordinates"]
                })
                .as_array()
                .ok_or("missing lines")?
                {
                    let line = self.line(line, topology)?;
                    self.shapes.push(Shape::Line(line, feature));
                }
            }
            "Polygon" => {
                let rings = self.rings(
                    if topology {
                        &object["arcs"]
                    } else {
                        &object["coordinates"]
                    },
                    topology,
                )?;
                self.shapes.push(Shape::Polygon(rings, feature));
            }
            "MultiPolygon" => {
                for polygon in (if topology {
                    &object["arcs"]
                } else {
                    &object["coordinates"]
                })
                .as_array()
                .ok_or("missing polygons")?
                {
                    let rings = self.rings(polygon, topology)?;
                    self.shapes.push(Shape::Polygon(rings, feature));
                }
            }
            other => return Err(format!("unsupported geometry {other}")),
        }
        Ok(())
    }

    fn rings(&mut self, data: &Value, topology: bool) -> Result<Vec<Vec<Point>>, String> {
        let mut rings = Vec::new();
        for ring in data.as_array().ok_or("missing polygon rings")? {
            let points = self.line(ring, topology)?;
            if points.len() < 4 || points.first() != points.last() {
                return Err("polygon rings must be closed and have four positions".into());
            }
            rings.push(points);
        }
        if rings.is_empty() {
            return Err("polygon needs a ring".into());
        }
        Ok(rings)
    }

    fn all_points(&self) -> impl Iterator<Item = Point> + '_ {
        enum Points<'a> {
            Point(Option<Point>),
            Line(std::slice::Iter<'a, Point>),
            Polygon(std::iter::Flatten<std::slice::Iter<'a, Vec<Point>>>),
        }
        impl Iterator for Points<'_> {
            type Item = Point;
            fn next(&mut self) -> Option<Self::Item> {
                match self {
                    Self::Point(p) => p.take(),
                    Self::Line(iter) => iter.next().copied(),
                    Self::Polygon(iter) => iter.next().copied(),
                }
            }
        }
        self.shapes.iter().flat_map(|shape| match shape {
            Shape::Point(p, _) => Points::Point(Some(*p)),
            Shape::Line(points, _) => Points::Line(points.iter()),
            Shape::Polygon(rings, _) => Points::Polygon(rings.iter().flatten()),
        })
    }

    fn svg(&self, labels: bool, legend: bool) -> Result<String, String> {
        let mut longitudes: Vec<f64> = self
            .all_points()
            .map(|point| point.0.rem_euclid(360.0))
            .collect();
        if longitudes.is_empty() {
            return Err("map has no geometry".into());
        }
        // Pick the widest longitude gap as the map seam, keeping nearby
        // features together when they straddle the antimeridian.
        longitudes.sort_by(f64::total_cmp);
        let mut seam = 0.0;
        let mut largest_gap = -1.0;
        for index in 0..longitudes.len() {
            let next = if index + 1 == longitudes.len() {
                longitudes[0] + 360.0
            } else {
                longitudes[index + 1]
            };
            let gap = next - longitudes[index];
            if gap > largest_gap {
                largest_gap = gap;
                seam = next.rem_euclid(360.0);
            }
        }
        let longitude = |x: f64| (x.rem_euclid(360.0) - seam).rem_euclid(360.0);
        let mercator = |y: f64| {
            let latitude = y.clamp(-85.051_128_78, 85.051_128_78).to_radians();
            (std::f64::consts::FRAC_PI_4 + latitude / 2.0)
                .tan()
                .ln()
                .to_degrees()
        };
        let (mut minx, mut maxx, mut miny, mut maxy) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        for (x, y) in self.all_points() {
            let (x, y) = (longitude(x), mercator(y));
            minx = minx.min(x);
            maxx = maxx.max(x);
            miny = miny.min(y);
            maxy = maxy.max(y);
        }
        let scale = (560.0 / (maxx - minx).max(0.01)).min(360.0 / (maxy - miny).max(0.01));
        let project = |(x, y): Point| {
            (
                320.0 + (longitude(x) - (minx + maxx) / 2.0) * scale,
                220.0 - (mercator(y) - (miny + maxy) / 2.0) * scale,
            )
        };
        let mut shapes = self.shapes.iter().collect::<Vec<_>>();
        // Draw geographic context first, then fills, lines, and point markers.
        shapes.sort_by_key(|shape| (!shape.feature().background, 2 - shape.kind()));
        let height = if legend { 474 } else { 440 };
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"640\" height=\"{height}\" viewBox=\"0 0 640 {height}\">",
        );
        let mut names = Vec::new();
        let mut kinds = [false; 4];
        for shape in shapes {
            let Feature { name, background } = shape.feature();
            let kind = if background { 3 } else { shape.kind() };
            kinds[kind] = true;
            let (fill, stroke) = PALETTE[kind];
            let layer = if background { "basemap" } else { "data" };
            write!(svg, "<g class=\"map-{layer}\">").unwrap();
            if !name.is_empty() {
                write!(svg, "<title>{}</title>", escape(name)).unwrap();
            }
            let anchor = match shape {
                Shape::Point(point, _) => {
                    let (x, y) = project(*point);
                    write!(
                        svg,
                        "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"5\" fill=\"{fill}\"/>"
                    )
                    .unwrap();
                    Some((x, y))
                }
                Shape::Line(points, _) => {
                    let coords = points
                        .iter()
                        .map(|p| {
                            let (x, y) = project(*p);
                            format!("{x:.2},{y:.2}")
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    write!(svg,"<polyline points=\"{coords}\" fill=\"none\" stroke=\"{stroke}\" stroke-width=\"2\"/>").unwrap();
                    let middle = points.len() / 2;
                    let (x, y) = project(points[middle - 1]);
                    let (right, bottom) = project(points[middle]);
                    Some(((x + right) / 2.0, (y + bottom) / 2.0))
                }
                Shape::Polygon(rings, _) => {
                    let path = rings
                        .iter()
                        .map(|ring| {
                            ring.iter()
                                .enumerate()
                                .map(|(i, p)| {
                                    let (x, y) = project(*p);
                                    format!("{} {x:.2} {y:.2}", if i == 0 { "M" } else { "L" })
                                })
                                .collect::<Vec<_>>()
                                .join(" ")
                                + " Z"
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    write!(svg,"<path d=\"{path}\" fill=\"{fill}\" fill-rule=\"evenodd\" stroke=\"{stroke}\"/>").unwrap();
                    if labels && !name.is_empty() && !background {
                        polygon_anchor(rings, project)
                    } else {
                        None
                    }
                }
            };
            if labels
                && !name.is_empty()
                && !background
                && let Some(anchor) = anchor
            {
                names.push((kind, name, anchor));
            }
            svg.push_str("</g>");
        }
        if labels {
            map_labels(&mut svg, names);
        }
        if legend {
            map_legend(&mut svg, kinds);
        }
        svg.push_str("</svg>");
        Ok(svg)
    }
}

const PALETTE: [(&str, &str); 4] = [
    ("#dc2626", "#dc2626"),
    ("#2563eb", "#2563eb"),
    ("#bfdbfe", "#1d4ed8"),
    ("#e2e8f0", "#94a3b8"),
];

fn polygon_anchor(rings: &[Vec<Point>], project: impl Fn(Point) -> Point) -> Option<Point> {
    let rings: Vec<Vec<Point>> = rings
        .iter()
        .map(|ring| ring.iter().copied().map(&project).collect())
        .collect();
    let (top, bottom) = rings[0].iter().fold(
        (f64::INFINITY, f64::NEG_INFINITY),
        |(top, bottom), &(_, y)| (top.min(y), bottom.max(y)),
    );
    let mut best = None;
    let mut width = 0.0;
    // Midpoints of the widest interior spans, respecting holes via even-odd fill.
    for fraction in [0.5, 0.25, 0.75] {
        let y = top + (bottom - top) * fraction;
        let mut crossings = Vec::new();
        for edge in rings.iter().flat_map(|ring| ring.windows(2)) {
            let [(x1, y1), (x2, y2)] = [edge[0], edge[1]];
            if (y1 > y) != (y2 > y) {
                crossings.push(x1 + (x2 - x1) * (y - y1) / (y2 - y1));
            }
        }
        crossings.sort_by(f64::total_cmp);
        for interval in crossings.as_chunks::<2>().0 {
            if interval[1] - interval[0] > width {
                width = interval[1] - interval[0];
                best = Some(((interval[0] + interval[1]) / 2.0, y));
            }
        }
    }
    best
}

fn map_labels(svg: &mut String, mut names: Vec<(usize, &str, Point)>) {
    names.sort_by_key(|&(kind, _, _)| kind);
    let mut shown = BTreeSet::new();
    let mut occupied: Vec<(f64, f64, f64, f64)> = Vec::new();
    svg.push_str("<g class=\"map-labels\" font-family=\"sans-serif\" font-size=\"13\" fill=\"#0f172a\" stroke=\"#f8fafc\" stroke-width=\"3\" paint-order=\"stroke\">");
    for (kind, name, (x, y)) in names {
        let name = name.trim();
        if name.is_empty() || shown.contains(name) || name.chars().take(41).count() > 40 {
            continue;
        }
        let width = name
            .chars()
            .map(|ch| if ch.is_ascii() { 8.0 } else { 14.0 })
            .sum::<f64>();
        let candidates = if kind == 0 {
            [
                (x + 8.0, y + 4.0),
                (x - width - 8.0, y + 4.0),
                (x - width / 2.0, y - 9.0),
            ]
        } else {
            [
                (x - width / 2.0, y - 6.0),
                (x - width / 2.0, y + 17.0),
                (x + 8.0, y + 4.0),
            ]
        };
        for (left, baseline) in candidates {
            let (right, top, bottom) = (left + width, baseline - 13.0, baseline + 4.0);
            if left < 4.0
                || right > 636.0
                || top < 4.0
                || bottom > 436.0
                || occupied
                    .iter()
                    .any(|&(l, t, r, b)| left < r && right > l && top < b && bottom > t)
            {
                continue;
            }
            occupied.push((left, top, right, bottom));
            shown.insert(name);
            write!(
                svg,
                "<text x=\"{left:.2}\" y=\"{baseline:.2}\">{}</text>",
                escape(name)
            )
            .unwrap();
            break;
        }
        if occupied.len() == 80 {
            break;
        }
    }
    svg.push_str("</g>");
}

fn map_legend(svg: &mut String, kinds: [bool; 4]) {
    svg.push_str(
        "<g class=\"map-legend\" font-family=\"sans-serif\" font-size=\"13\" fill=\"#0f172a\">",
    );
    let mut x = 20;
    for (kind, label) in ["Points", "Lines", "Areas", "Basemap"]
        .into_iter()
        .enumerate()
    {
        if !kinds[kind] {
            continue;
        }
        let (fill, stroke) = PALETTE[kind];
        match kind {
            0 => write!(svg, "<circle cx=\"{}\" cy=\"454\" r=\"5\" fill=\"{fill}\"/>", x + 7),
            1 => write!(svg, "<path d=\"M{x} 454h14\" stroke=\"{stroke}\" stroke-width=\"2\"/>"),
            _ => write!(svg, "<rect x=\"{x}\" y=\"449\" width=\"14\" height=\"10\" fill=\"{fill}\" stroke=\"{stroke}\"/>"),
        }.unwrap();
        write!(svg, "<text x=\"{}\" y=\"459\">{label}</text>", x + 20).unwrap();
        x += 105;
    }
    svg.push_str("</g>");
}
