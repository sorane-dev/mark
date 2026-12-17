// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;
use std::{collections::HashSet, fmt::Write};

use crate::fence::attribute;
use crate::inline::escape;
use crate::theme::color_literal;

pub(crate) mod gpx_preview;

type Point = (f64, f64);

pub(crate) struct MapOptions<'a> {
    pub(crate) labels: bool,
    pub(crate) legend: bool,
    pub(crate) scale: bool,
    pub(crate) north: bool,
    pub(crate) theme: Option<&'a crate::Theme>,
}

#[derive(Clone, Default)]
struct Feature<'a> {
    name: &'a str,
    background: bool,
    fill: Option<String>,
    fill_opacity: Option<f64>,
    stroke: Option<String>,
    stroke_width: Option<f64>,
    stroke_opacity: Option<f64>,
    marker_color: Option<String>,
    marker_size: Option<&'a str>,
}

enum Shape<'a> {
    Point(Point, Feature<'a>),
    Line(Vec<Point>, Feature<'a>),
    Polygon(Vec<Vec<Point>>, Feature<'a>),
}

impl<'a> Shape<'a> {
    fn feature(&self) -> &Feature<'a> {
        match self {
            Self::Point(_, feature) | Self::Line(_, feature) | Self::Polygon(_, feature) => feature,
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
    attrs: &str,
    theme: Option<&crate::Theme>,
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
            map.geometry(object, &Feature::default(), true, 0)?;
        }
    } else {
        map.geometry(&root, &Feature::default(), false, 0)?;
    }
    let options = MapOptions {
        labels: attribute(attrs, "labels").as_deref() != Some("false"),
        legend: attribute(attrs, "legend").as_deref() == Some("true"),
        scale: attribute(attrs, "scale").as_deref() == Some("true"),
        north: attribute(attrs, "north").as_deref() == Some("true"),
        theme,
    };
    map.svg(&options)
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

fn bounded_f64(value: &Value, min: f64, max: f64) -> Option<f64> {
    value
        .as_f64()
        .filter(|n| n.is_finite())
        .map(|n| n.clamp(min, max))
}

fn feature<'a>(object: &'a Value, inherited: &Feature<'a>) -> Feature<'a> {
    let properties = &object["properties"];
    Feature {
        name: properties["name"]
            .as_str()
            .or_else(|| properties["title"].as_str())
            .unwrap_or(inherited.name),
        background: inherited.background || properties["role"] == "basemap",
        fill: properties["fill"]
            .as_str()
            .and_then(color_literal)
            .or_else(|| inherited.fill.clone()),
        fill_opacity: bounded_f64(&properties["fill-opacity"], 0.0, 1.0).or(inherited.fill_opacity),
        stroke: properties["stroke"]
            .as_str()
            .and_then(color_literal)
            .or_else(|| inherited.stroke.clone()),
        stroke_width: bounded_f64(&properties["stroke-width"], 0.5, 12.0)
            .or(inherited.stroke_width),
        stroke_opacity: bounded_f64(&properties["stroke-opacity"], 0.0, 1.0)
            .or(inherited.stroke_opacity),
        marker_color: properties["marker-color"]
            .as_str()
            .and_then(color_literal)
            .or_else(|| inherited.marker_color.clone()),
        marker_size: properties["marker-size"]
            .as_str()
            .filter(|size| matches!(*size, "small" | "medium" | "large"))
            .or(inherited.marker_size),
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
        inherited: &Feature<'a>,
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
                    self.geometry(f, &feature, false, depth + 1)?;
                }
            }
            "Feature" => self.geometry(&object["geometry"], &feature, false, depth + 1)?,
            "GeometryCollection" => {
                for g in object["geometries"]
                    .as_array()
                    .ok_or("missing geometries")?
                {
                    self.geometry(g, &feature, topology, depth + 1)?;
                }
            }
            "Point" => {
                let p = self.point(&object["coordinates"], topology)?;
                self.shapes.push(Shape::Point(p, feature));
            }
            "MultiPoint" => {
                for p in object["coordinates"].as_array().ok_or("missing points")? {
                    let p = self.point(p, topology)?;
                    self.shapes.push(Shape::Point(p, feature.clone()));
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
                    self.shapes.push(Shape::Line(line, feature.clone()));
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
                    self.shapes.push(Shape::Polygon(rings, feature.clone()));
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

    pub(crate) fn svg(&self, options: &MapOptions<'_>) -> Result<String, String> {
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
        let (mut minx, mut maxx, mut min_lat, mut max_lat) = (
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
        );
        let mut lat_sum = 0.0;
        let mut lat_count = 0usize;
        for (x, y) in self.all_points() {
            let lat = y.clamp(-85.051_128_78, 85.051_128_78);
            lat_sum += lat;
            lat_count += 1;
            let x = longitude(x);
            minx = minx.min(x);
            maxx = maxx.max(x);
            min_lat = min_lat.min(lat);
            max_lat = max_lat.max(lat);
        }
        let miny = if min_lat.is_finite() {
            mercator(min_lat)
        } else {
            f64::INFINITY
        };
        let maxy = if max_lat.is_finite() {
            mercator(max_lat)
        } else {
            f64::NEG_INFINITY
        };
        let mid_lat = lat_sum / lat_count as f64;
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
        let palette = resolve_palette(options.theme);
        let height = if options.legend { 474 } else { 440 };
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"640\" height=\"{height}\" viewBox=\"0 0 640 {height}\">",
        );
        let mut names = Vec::new();
        let mut kinds = [false; 4];
        let mut projected_rings: Vec<Vec<Point>> = Vec::new();
        for shape in shapes {
            let feat = shape.feature();
            let name = feat.name;
            let background = feat.background;
            let kind = if background { 3 } else { shape.kind() };
            kinds[kind] = true;
            let (default_fill, default_stroke) = (&palette[kind].0, &palette[kind].1);
            let layer = if background { "basemap" } else { "data" };
            write!(svg, "<g class=\"map-{layer}\">").unwrap();
            if !name.is_empty() {
                write!(svg, "<title>{}</title>", escape(name)).unwrap();
            }
            let anchor = match shape {
                Shape::Point(point, _) => {
                    let (x, y) = project(*point);
                    let r = match feat.marker_size {
                        Some("small") => "3.5",
                        Some("large") => "7.5",
                        _ => "5",
                    };
                    let fill = feat
                        .marker_color
                        .as_deref()
                        .or(feat.fill.as_deref())
                        .unwrap_or(default_fill);
                    write!(
                        svg,
                        "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"{r}\" fill=\"{fill}\""
                    )
                    .unwrap();
                    if let Some(opacity) = feat.fill_opacity {
                        write!(svg, " fill-opacity=\"{opacity:.2}\"").unwrap();
                    }
                    if let Some(stroke) = feat.stroke.as_deref() {
                        let width = feat.stroke_width.unwrap_or(1.5);
                        write!(svg, " stroke=\"{stroke}\" stroke-width=\"{width:.2}\"").unwrap();
                        if let Some(opacity) = feat.stroke_opacity {
                            write!(svg, " stroke-opacity=\"{opacity:.2}\"").unwrap();
                        }
                    }
                    svg.push_str("/>");
                    Some((x, y))
                }
                Shape::Line(points, _) => {
                    svg.push_str("<polyline points=\"");
                    let middle = points.len() / 2;
                    let mut mid_prev = (0.0, 0.0);
                    let mut mid_curr = (0.0, 0.0);
                    for (idx, p) in points.iter().enumerate() {
                        if idx > 0 {
                            svg.push(' ');
                        }
                        let pt = project(*p);
                        if idx + 1 == middle {
                            mid_prev = pt;
                        } else if idx == middle {
                            mid_curr = pt;
                        }
                        write!(svg, "{:.2},{:.2}", pt.0, pt.1).unwrap();
                    }
                    let stroke = feat.stroke.as_deref().unwrap_or(default_stroke);
                    write!(svg, "\" fill=\"none\" stroke=\"{stroke}\"").unwrap();
                    if let Some(width) = feat.stroke_width {
                        write!(svg, " stroke-width=\"{width:.2}\"").unwrap();
                    } else {
                        svg.push_str(" stroke-width=\"2\"");
                    }
                    if let Some(opacity) = feat.stroke_opacity {
                        write!(svg, " stroke-opacity=\"{opacity:.2}\"").unwrap();
                    }
                    svg.push_str("/>");
                    Some((
                        (mid_prev.0 + mid_curr.0) / 2.0,
                        (mid_prev.1 + mid_curr.1) / 2.0,
                    ))
                }
                Shape::Polygon(rings, _) => {
                    let compute_anchor = options.labels && !name.is_empty() && !background;
                    if compute_anchor {
                        projected_rings.clear();
                    }
                    svg.push_str("<path d=\"");
                    for (ring_idx, ring) in rings.iter().enumerate() {
                        if ring_idx > 0 {
                            svg.push(' ');
                        }
                        if compute_anchor {
                            projected_rings.push(Vec::with_capacity(ring.len()));
                            let out_ring = projected_rings.last_mut().unwrap();
                            for (i, p) in ring.iter().enumerate() {
                                if i > 0 {
                                    svg.push(' ');
                                }
                                let pt = project(*p);
                                out_ring.push(pt);
                                write!(
                                    svg,
                                    "{} {:.2} {:.2}",
                                    if i == 0 { 'M' } else { 'L' },
                                    pt.0,
                                    pt.1
                                )
                                .unwrap();
                            }
                        } else {
                            for (i, p) in ring.iter().enumerate() {
                                if i > 0 {
                                    svg.push(' ');
                                }
                                let pt = project(*p);
                                write!(
                                    svg,
                                    "{} {:.2} {:.2}",
                                    if i == 0 { 'M' } else { 'L' },
                                    pt.0,
                                    pt.1
                                )
                                .unwrap();
                            }
                        }
                        svg.push_str(" Z");
                    }
                    let fill = feat.fill.as_deref().unwrap_or(default_fill);
                    let stroke = feat.stroke.as_deref().unwrap_or(default_stroke);
                    write!(
                        svg,
                        "\" fill=\"{fill}\" fill-rule=\"evenodd\" stroke=\"{stroke}\""
                    )
                    .unwrap();
                    if let Some(opacity) = feat.fill_opacity {
                        write!(svg, " fill-opacity=\"{opacity:.2}\"").unwrap();
                    }
                    if let Some(width) = feat.stroke_width {
                        write!(svg, " stroke-width=\"{width:.2}\"").unwrap();
                    }
                    if let Some(opacity) = feat.stroke_opacity {
                        write!(svg, " stroke-opacity=\"{opacity:.2}\"").unwrap();
                    }
                    svg.push_str("/>");
                    if compute_anchor {
                        polygon_anchor_projected(&projected_rings)
                    } else {
                        None
                    }
                }
            };
            if options.labels
                && !name.is_empty()
                && !background
                && let Some(anchor) = anchor
            {
                names.push((kind, name, anchor));
            }
            svg.push_str("</g>");
        }
        let scale_bar = options.scale.then(|| compute_scale_bar(mid_lat, scale));
        let mut reserved = Vec::new();
        if let Some((bar_px, _)) = &scale_bar {
            reserved.push((14.0, 396.0, 20.0 + bar_px + 10.0, 430.0));
        }
        if options.north {
            reserved.push((590.0, 6.0, 628.0, 56.0));
        }
        let ink = options
            .theme
            .and_then(|t| t.color("text"))
            .unwrap_or("#0f172a");
        let halo = options
            .theme
            .and_then(|t| t.color("surface").or_else(|| t.color("surface_subtle")));
        let badge_fill = options
            .theme
            .and_then(|t| t.color("surface_subtle").or_else(|| t.color("surface")))
            .unwrap_or("#f8fafc");
        if options.labels {
            map_labels(&mut svg, names, &reserved, ink, halo);
        }
        if let Some((bar_px, label)) = scale_bar {
            write_scale_bar(&mut svg, bar_px, &label, ink, halo);
        }
        if options.north {
            write_north_arrow(&mut svg, ink, badge_fill);
        }
        if options.legend {
            map_legend(&mut svg, kinds, &palette, ink);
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

fn resolve_palette(theme: Option<&crate::Theme>) -> [(String, String); 4] {
    let Some(colors) = theme.map(|t| t.chart_colors()).filter(|c| !c.is_empty()) else {
        return PALETTE.map(|(fill, stroke)| (fill.to_owned(), stroke.to_owned()));
    };
    let c0 = &colors[0];
    let c1 = colors.get(1).unwrap_or(c0);
    let c2 = colors.get(2).unwrap_or(c1);
    [
        (c0.clone(), c0.clone()),
        (c1.clone(), c1.clone()),
        (tint_hex(c2, 0.78), c2.clone()),
        (PALETTE[3].0.to_owned(), PALETTE[3].1.to_owned()),
    ]
}

fn tint_hex(hex: &str, white_weight: f64) -> String {
    let Some(digits) = hex
        .strip_prefix('#')
        .filter(|s| s.len() == 6 && s.is_ascii())
    else {
        return hex.to_owned();
    };
    let Ok(r) = u8::from_str_radix(&digits[0..2], 16) else {
        return hex.to_owned();
    };
    let Ok(g) = u8::from_str_radix(&digits[2..4], 16) else {
        return hex.to_owned();
    };
    let Ok(b) = u8::from_str_radix(&digits[4..6], 16) else {
        return hex.to_owned();
    };
    let mix = |channel: u8| -> u8 {
        ((f64::from(channel) * (1.0 - white_weight) + 255.0 * white_weight)
            .round()
            .clamp(0.0, 255.0)) as u8
    };
    format!("#{:02x}{:02x}{:02x}", mix(r), mix(g), mix(b))
}

fn compute_scale_bar(mid_lat: f64, px_per_deg: f64) -> (f64, String) {
    let meters_per_deg = 111_319.490_8 * mid_lat.to_radians().cos().max(0.05);
    let meters_per_px = meters_per_deg / px_per_deg.max(0.0001);
    let mut best = None;
    let mut fallback = (80.0, 1000.0);
    'search: for exp in 0..=7 {
        let base = 10_f64.powi(exp);
        for mult in [1.0, 2.0, 5.0] {
            let dist = mult * base;
            let px = dist / meters_per_px;
            fallback = (px.clamp(40.0, 180.0), dist);
            if (55.0..=160.0).contains(&px) {
                best = Some((px, dist));
                break 'search;
            }
            if px > 160.0 {
                break 'search;
            }
        }
    }
    let (px, dist) = best.unwrap_or(fallback);
    let label = if dist >= 1000.0 {
        format!("{} km", (dist / 1000.0).round() as u64)
    } else {
        format!("{} m", dist.round() as u64)
    };
    (px, label)
}

fn write_scale_bar(svg: &mut String, bar_px: f64, label: &str, ink: &str, halo: Option<&str>) {
    let cx = 20.0 + bar_px / 2.0;
    let halo_path = halo
        .map(|h| {
            format!(
                "<path d=\"M20 416v6h{bar_px:.1}v-6\" fill=\"none\" stroke=\"{h}\" stroke-width=\"4\" stroke-linecap=\"square\"/>"
            )
        })
        .unwrap_or_default();
    let halo_text = halo
        .map(|h| format!(" stroke=\"{h}\" stroke-width=\"3\" paint-order=\"stroke\""))
        .unwrap_or_default();
    write!(
        svg,
        "<g class=\"map-scale\" font-family=\"sans-serif\" font-size=\"11\" fill=\"{ink}\">\
         {halo_path}\
         <path d=\"M20 416v6h{bar_px:.1}v-6\" fill=\"none\" stroke=\"{ink}\" stroke-width=\"2\" stroke-linecap=\"square\"/>\
         <text x=\"{cx:.1}\" y=\"411\" text-anchor=\"middle\"{halo_text}>{}</text>\
         </g>",
        escape(label)
    )
    .unwrap();
}

fn write_north_arrow(svg: &mut String, ink: &str, badge_fill: &str) {
    write!(
        svg,
        "<g class=\"map-north\">\
         <circle cx=\"608\" cy=\"36\" r=\"16\" fill=\"{badge_fill}\" fill-opacity=\"0.85\" stroke=\"#94a3b8\" stroke-width=\"1\"/>\
         <polygon points=\"608,23 613,40 608,36 603,40\" fill=\"{ink}\"/>\
         <text x=\"608\" y=\"49\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"9\" font-weight=\"bold\" fill=\"{ink}\">N</text>\
         </g>",
    )
    .unwrap();
}

fn polygon_anchor_projected(rings: &[Vec<Point>]) -> Option<Point> {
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

fn map_labels(
    svg: &mut String,
    mut names: Vec<(usize, &str, Point)>,
    reserved: &[(f64, f64, f64, f64)],
    ink: &str,
    halo: Option<&str>,
) {
    names.sort_by_key(|&(kind, _, _)| kind);
    let mut shown = HashSet::new();
    let mut occupied: Vec<(f64, f64, f64, f64)> = reserved.to_vec();
    let halo_attr = halo
        .map(|h| format!(" stroke=\"{h}\" stroke-width=\"3\" paint-order=\"stroke\""))
        .unwrap_or_default();
    write!(
        svg,
        "<g class=\"map-labels\" font-family=\"sans-serif\" font-size=\"13\" fill=\"{ink}\"{halo_attr}>"
    )
    .unwrap();
    for (kind, name, (x, y)) in names {
        let name = name.trim();
        if name.is_empty() || shown.contains(name) {
            continue;
        }
        let mut char_count = 0usize;
        let mut width = 0.0f64;
        for ch in name.chars() {
            char_count += 1;
            if char_count > 40 {
                break;
            }
            width += if ch.is_ascii() { 8.0 } else { 14.0 };
        }
        if char_count > 40 {
            continue;
        }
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
        if occupied.len() == 80 + reserved.len() {
            break;
        }
    }
    svg.push_str("</g>");
}

fn map_legend(svg: &mut String, kinds: [bool; 4], palette: &[(String, String); 4], ink: &str) {
    write!(
        svg,
        "<g class=\"map-legend\" font-family=\"sans-serif\" font-size=\"13\" fill=\"{ink}\">"
    )
    .unwrap();
    let mut x = 20;
    for (kind, label) in ["Points", "Lines", "Areas", "Basemap"]
        .into_iter()
        .enumerate()
    {
        if !kinds[kind] {
            continue;
        }
        let (fill, stroke) = (&palette[kind].0, &palette[kind].1);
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
