// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;
use std::fmt::Write;

use crate::inline::escape;

type Point = (f64, f64);

enum Shape {
    Point(Point, String),
    Line(Vec<Point>, String),
    Polygon(Vec<Vec<Point>>, String),
}

struct Map {
    shapes: Vec<Shape>,
    count: usize,
    arcs: Vec<Vec<Point>>,
    transform: Option<(Point, Point)>,
}

pub(crate) fn render(source: &str, topology: bool) -> Result<String, String> {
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
            map.geometry(object, "", true, 0)?;
        }
    } else {
        map.geometry(&root, "", false, 0)?;
    }
    map.svg()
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

fn label(object: &Value, inherited: &str) -> String {
    let properties = &object["properties"];
    properties["name"]
        .as_str()
        .or_else(|| properties["title"].as_str())
        .unwrap_or(inherited)
        .to_owned()
}

impl Map {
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
                let mut part = arc.clone();
                if index < 0 {
                    part.reverse();
                }
                if let (Some(last), Some(first)) = (points.last(), part.first()) {
                    if last != first {
                        return Err("topology arcs do not connect".into());
                    }
                    part.remove(0);
                }
                self.count += part.len();
                if self.count > 20_000 {
                    return Err("map exceeds 20,000 coordinates".into());
                }
                points.extend(part);
                if points.len() > 20_000 {
                    return Err("map exceeds 20,000 coordinates".into());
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
        object: &Value,
        inherited: &str,
        topology: bool,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 32 || self.shapes.len() > 1_000 {
            return Err("map exceeds geometry limits".into());
        }
        if object.is_null() {
            return Ok(());
        }
        let name = label(object, inherited);
        match object["type"].as_str().ok_or("missing geometry type")? {
            "FeatureCollection" => {
                for f in object["features"].as_array().ok_or("missing features")? {
                    self.geometry(f, &name, false, depth + 1)?;
                }
            }
            "Feature" => self.geometry(&object["geometry"], &name, false, depth + 1)?,
            "GeometryCollection" => {
                for g in object["geometries"]
                    .as_array()
                    .ok_or("missing geometries")?
                {
                    self.geometry(g, &name, topology, depth + 1)?;
                }
            }
            "Point" => {
                let p = self.point(&object["coordinates"], topology)?;
                self.shapes.push(Shape::Point(p, name));
            }
            "MultiPoint" => {
                for p in object["coordinates"].as_array().ok_or("missing points")? {
                    let p = self.point(p, topology)?;
                    self.shapes.push(Shape::Point(p, name.clone()));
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
                self.shapes.push(Shape::Line(line, name));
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
                    self.shapes.push(Shape::Line(line, name.clone()));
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
                self.shapes.push(Shape::Polygon(rings, name));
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
                    self.shapes.push(Shape::Polygon(rings, name.clone()));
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

    fn svg(&self) -> Result<String, String> {
        let points = self
            .shapes
            .iter()
            .flat_map(|shape| match shape {
                Shape::Point(p, _) => vec![*p],
                Shape::Line(points, _) => points.clone(),
                Shape::Polygon(rings, _) => rings.iter().flatten().copied().collect(),
            })
            .collect::<Vec<_>>();
        if points.is_empty() {
            return Err("map has no geometry".into());
        }
        // Pick the widest longitude gap as the map seam, keeping nearby
        // features together when they straddle the antimeridian.
        let mut longitudes: Vec<f64> = points
            .iter()
            .map(|point| point.0.rem_euclid(360.0))
            .collect();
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
        for &(x, y) in &points {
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
        let mut svg = String::from(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"640\" height=\"440\" viewBox=\"0 0 640 440\"><rect width=\"640\" height=\"440\" fill=\"#f8fafc\"/>",
        );
        for shape in &self.shapes {
            let name = match shape {
                Shape::Point(_, n) | Shape::Line(_, n) | Shape::Polygon(_, n) => n,
            };
            write!(svg, "<g><title>{}</title>", escape(name)).unwrap();
            match shape {
                Shape::Point(point, _) => {
                    let (x, y) = project(*point);
                    write!(
                        svg,
                        "<circle cx=\"{x:.2}\" cy=\"{y:.2}\" r=\"5\" fill=\"#dc2626\"/>"
                    )
                    .unwrap();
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
                    write!(svg,"<polyline points=\"{coords}\" fill=\"none\" stroke=\"#2563eb\" stroke-width=\"2\"/>").unwrap();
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
                    write!(svg,"<path d=\"{path}\" fill=\"#bfdbfe\" fill-rule=\"evenodd\" stroke=\"#1d4ed8\"/>").unwrap();
                }
            }
            svg.push_str("</g>");
        }
        svg.push_str("</svg>");
        Ok(svg)
    }
}
