// SPDX-License-Identifier: MIT OR Apache-2.0

use super::{attribute, uint_attr};

#[derive(Clone, Copy, PartialEq, Eq)]
enum QrTransparent {
    None,
    Light,
    Dark,
}

#[derive(Clone, Copy)]
struct QrSvgPixel(QrTransparent);

struct QrSvgCanvas {
    svg: String,
    pending_run: Option<(u32, u32, u32, u32)>,
}

impl QrSvgCanvas {
    fn flush_run(&mut self) {
        use std::fmt::Write as _;

        if let Some((left, top, width, height)) = self.pending_run.take() {
            write!(self.svg, "M{left} {top}h{width}v{height}h-{width}z").unwrap();
        }
    }
}

impl qrcode::render::Pixel for QrSvgPixel {
    type Canvas = QrSvgCanvas;
    type Image = String;

    fn default_color(_color: qrcode::types::Color) -> Self {
        Self(QrTransparent::None)
    }
}

impl qrcode::render::Canvas for QrSvgCanvas {
    type Pixel = QrSvgPixel;
    type Image = String;

    fn new(width: u32, height: u32, dark_pixel: Self::Pixel, _light_pixel: Self::Pixel) -> Self {
        use std::fmt::Write as _;

        let mut svg = String::new();
        write!(
            svg,
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><svg xmlns="http://www.w3.org/2000/svg" version="1.1" width="{width}" height="{height}" viewBox="0 0 {width} {height}" shape-rendering="crispEdges">"#,
        )
        .unwrap();
        match dark_pixel.0 {
            QrTransparent::None => write!(
                svg,
                r##"<path d="M0 0h{width}v{height}H0z" fill="#fff"/><path fill="#000" d=""##,
            )
            .unwrap(),
            QrTransparent::Light => svg.push_str(r##"<path fill="#000" d=""##),
            QrTransparent::Dark => write!(
                svg,
                r##"<path fill="#fff" fill-rule="evenodd" d="M0 0h{width}v{height}H0z"##,
            )
            .unwrap(),
        }
        Self {
            svg,
            pending_run: None,
        }
    }

    fn draw_dark_pixel(&mut self, x: u32, y: u32) {
        self.draw_dark_rect(x, y, 1, 1);
    }

    fn draw_dark_rect(&mut self, left: u32, top: u32, width: u32, height: u32) {
        if let Some((run_left, run_top, run_w, run_h)) = &mut self.pending_run
            && top == *run_top
            && height == *run_h
            && left.checked_sub(*run_w) == Some(*run_left)
        {
            *run_w += width;
            return;
        }
        self.flush_run();
        self.pending_run = Some((left, top, width, height));
    }

    fn into_image(mut self) -> String {
        self.flush_run();
        self.svg.push_str(r#""/></svg>"#);
        self.svg
    }
}

pub(super) fn qr(source: &str, attrs: &str) -> Result<String, String> {
    let data = source.trim();
    if data.is_empty() {
        return Err("QR data is empty".into());
    }
    let size = uint_attr(attrs, "size", 180, 64, 1_024, || {
        "expected QR size between 64 and 1024".into()
    })?;
    let ec = match attribute(attrs, "ec").as_deref() {
        None => qrcode::EcLevel::M,
        Some(raw) => match raw.trim().to_ascii_uppercase().as_str() {
            "L" => qrcode::EcLevel::L,
            "M" => qrcode::EcLevel::M,
            "Q" => qrcode::EcLevel::Q,
            "H" => qrcode::EcLevel::H,
            _ => return Err("expected ec=L, M, Q, or H".into()),
        },
    };
    let transparent = match attribute(attrs, "transparent").as_deref() {
        None => QrTransparent::None,
        Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
            "none" => QrTransparent::None,
            "light" | "white" => QrTransparent::Light,
            "dark" | "black" => QrTransparent::Dark,
            _ => return Err("expected transparent=none, light, white, dark, or black".into()),
        },
    };
    qrcode::QrCode::with_error_correction_level(data, ec)
        .map(|code| match transparent {
            QrTransparent::None => code
                .render::<qrcode::render::svg::Color<'_>>()
                .min_dimensions(size, size)
                .build(),
            mode => code
                .render::<QrSvgPixel>()
                .dark_color(QrSvgPixel(mode))
                .min_dimensions(size, size)
                .build(),
        })
        .map_err(|error| error.to_string())
}
