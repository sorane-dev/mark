// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{fmt::Write, num::NonZeroU16, time::Duration};

use serde::Deserialize;
use vt100::{Cell, Color, Parser, Screen};

use crate::{fence::attribute, inline::escape};

#[derive(Deserialize)]
struct Header {
    version: u8,
    title: Option<String>,
    width: Option<u16>,
    height: Option<u16>,
    term: Option<Term>,
}

#[derive(Deserialize)]
struct Term {
    cols: u16,
    rows: u16,
}

pub(crate) fn render(source: &str, language: &str, attrs: &str) -> Result<String, String> {
    let (parser, title) = if language == "asciicast" {
        cast(source, attrs)?
    } else {
        let rows = number(attrs, "rows", 24)?;
        let cols = number(attrs, "cols", 80)?;
        let (rows, cols) = size(rows, cols)?;
        let mut parser = Parser::new(rows, cols, 0);
        let data = source
            .replace("\\x1b", "\x1b")
            .replace("\\u001b", "\x1b")
            .replace("\r\n", "\n")
            .replace('\n', "\r\n");
        parser.process(data.as_bytes());
        (parser, None)
    };
    let mut html = String::from("<figure class=\"terminal-preview\">");
    if let Some(title) = attribute(attrs, "title").or(title) {
        write!(html, "<figcaption>{}</figcaption>", escape(&title)).unwrap();
    }
    html.push_str("<pre><code>");
    screen_html(parser.screen(), &mut html);
    html.push_str("</code></pre></figure>\n");
    Ok(html)
}

fn number(attrs: &str, key: &str, default: u16) -> Result<u16, String> {
    attribute(attrs, key).map_or(Ok(default), |value| {
        value.parse().map_err(|_| format!("invalid terminal {key}"))
    })
}

fn size(rows: u16, cols: u16) -> Result<(NonZeroU16, NonZeroU16), &'static str> {
    match (NonZeroU16::new(rows), NonZeroU16::new(cols)) {
        (Some(rows), Some(cols)) if rows.get() <= 80 && cols.get() <= 160 => Ok((rows, cols)),
        _ => Err("expected 1–80 terminal rows and 1–160 columns"),
    }
}

fn cast(source: &str, attrs: &str) -> Result<(Parser, Option<String>), String> {
    let mut lines = source.trim_start_matches('\u{feff}').lines();
    let header: Header = serde_json::from_str(lines.next().ok_or("missing asciicast header")?)
        .map_err(|error| format!("invalid asciicast header: {error}"))?;
    let (rows, cols) = match header.version {
        2 => size(
            header.height.unwrap_or_default(),
            header.width.unwrap_or_default(),
        )?,
        3 => {
            let term = header.term.ok_or("asciicast v3 needs a term object")?;
            size(term.rows, term.cols)?
        }
        _ => return Err("expected asciicast version 2 or 3".into()),
    };
    let at = attribute(attrs, "at")
        .map(|value| {
            value
                .parse::<f64>()
                .ok()
                .and_then(|value| Duration::try_from_secs_f64(value).ok())
                .ok_or("expected nonnegative asciicast snapshot time in seconds")
        })
        .transpose()?;
    let mut parser = Parser::new(rows, cols, 0);
    let mut elapsed = Duration::ZERO;
    for (index, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let (time, kind, data): (f64, &str, String) = serde_json::from_str(line)
            .map_err(|error| format!("asciicast line {}: {error}", index + 2))?;
        let time = Duration::try_from_secs_f64(time)
            .map_err(|_| format!("invalid timestamp on asciicast line {}", index + 2))?;
        elapsed = if header.version == 3 {
            elapsed.checked_add(time)
        } else {
            (time >= elapsed).then_some(time)
        }
        .ok_or_else(|| format!("invalid timestamp on asciicast line {}", index + 2))?;
        if at.is_some_and(|limit| elapsed > limit) {
            continue;
        }
        match kind {
            "o" => parser.process(data.as_bytes()),
            "r" => {
                let (cols, rows) = data
                    .split_once('x')
                    .ok_or("invalid asciicast resize event")?;
                let (rows, cols) = size(
                    rows.parse().map_err(|_| "invalid resize rows")?,
                    cols.parse().map_err(|_| "invalid resize columns")?,
                )?;
                parser.set_size(rows, cols);
            }
            // Recorded input and metadata are deliberately excluded from the screen.
            _ => {}
        }
    }
    Ok((parser, header.title))
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Style {
    fg: u8,
    bg: u8,
    bold: bool,
    italic: bool,
    underline: bool,
}

const DEFAULT: Style = Style {
    fg: 16,
    bg: 17,
    bold: false,
    italic: false,
    underline: false,
};

impl From<&Cell> for Style {
    fn from(cell: &Cell) -> Self {
        let fg = color(cell.fgcolor(), 16);
        let bg = color(cell.bgcolor(), 17);
        let (fg, bg) = if cell.inverse() { (bg, fg) } else { (fg, bg) };
        Self {
            fg,
            bg,
            bold: cell.bold(),
            italic: cell.italic(),
            underline: cell.underline(),
        }
    }
}

fn screen_html(screen: &Screen, html: &mut String) {
    let (rows, cols) = screen.size();
    let row_end = |row| {
        (0..cols.get())
            .rev()
            .find(|col| {
                screen.cell(row, *col).is_some_and(|cell| {
                    !cell.contents().is_empty() || Style::from(cell).bg != DEFAULT.bg
                })
            })
            .map_or(0, |col| col + 1)
    };
    let bottom = (0..rows.get())
        .rev()
        .find(|row| row_end(*row) > 0)
        .map_or(0, |row| row + 1);
    for row in 0..bottom {
        if row > 0 {
            html.push('\n');
        }
        let mut previous = DEFAULT;
        for col in 0..row_end(row) {
            let Some(cell) = screen.cell(row, col) else {
                continue;
            };
            if cell.is_wide_continuation() {
                continue;
            }
            let next = Style::from(cell);
            if next != previous {
                if previous != DEFAULT {
                    html.push_str("</span>");
                }
                if next != DEFAULT {
                    write!(
                        html,
                        "<span class=\"term-fg-{} term-bg-{}{}{}{}\">",
                        next.fg,
                        next.bg,
                        if next.bold { " term-bold" } else { "" },
                        if next.italic { " term-italic" } else { "" },
                        if next.underline {
                            " term-underline"
                        } else {
                            ""
                        }
                    )
                    .unwrap();
                }
                previous = next;
            }
            if cell.contents().is_empty() {
                html.push(' ');
            } else {
                html.push_str(&escape(cell.contents()));
            }
        }
        if previous != DEFAULT {
            html.push_str("</span>");
        }
    }
}

const PALETTE: [(u8, u8, u8); 16] = [
    (64, 71, 86),
    (255, 123, 114),
    (126, 216, 145),
    (235, 203, 111),
    (121, 166, 250),
    (214, 149, 247),
    (99, 202, 205),
    (211, 218, 228),
    (129, 142, 161),
    (255, 157, 158),
    (159, 235, 170),
    (251, 222, 150),
    (163, 196, 255),
    (231, 178, 255),
    (144, 232, 232),
    (255, 255, 255),
];

fn color(color: Color, default: u8) -> u8 {
    let (r, g, b) = match color {
        Color::Default => return default,
        Color::Idx(index @ 0..=15) => return index,
        Color::Idx(index @ 16..=231) => {
            let i = index - 16;
            let level = [0, 95, 135, 175, 215, 255];
            (
                level[usize::from(i / 36)],
                level[usize::from(i / 6 % 6)],
                level[usize::from(i % 6)],
            )
        }
        Color::Idx(index) => {
            let v = 8 + (index - 232) * 10;
            (v, v, v)
        }
        Color::Rgb(r, g, b) => (r, g, b),
    };
    PALETTE
        .iter()
        .enumerate()
        .min_by_key(|(_, (red, green, blue))| {
            (i32::from(*red) - i32::from(r)).pow(2)
                + (i32::from(*green) - i32::from(g)).pow(2)
                + (i32::from(*blue) - i32::from(b)).pow(2)
        })
        .map_or(default, |(index, _)| index as u8)
}
