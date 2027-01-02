// SPDX-License-Identifier: MIT OR Apache-2.0

use std::fmt::Write as _;

use pulldown_cmark::{Alignment, Event, Tag, TagEnd};

use crate::inline::html;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Marker {
    Columns(usize),
    Start,
    Continue,
}

pub(crate) fn marker(comment: &str) -> Option<Marker> {
    let body = comment
        .trim()
        .strip_prefix("<!--")?
        .strip_suffix("-->")?
        .trim();
    match body {
        "vmerge:start" => Some(Marker::Start),
        "vmerge:continue" => Some(Marker::Continue),
        _ => {
            let width = body.strip_prefix("colspan:")?.trim();
            if width.is_empty()
                || width.len() > 3
                || !width.bytes().all(|byte| byte.is_ascii_digit())
            {
                return None;
            }
            let width: usize = width.parse().ok()?;
            (width >= 1).then_some(Marker::Columns(width))
        }
    }
}

pub(crate) fn nested_source(comment: &str) -> Option<String> {
    let body = comment
        .trim()
        .strip_prefix("<!--")?
        .strip_suffix("-->")?
        .trim();
    let markdown = body.strip_prefix("nested-table:")?.trim();
    if markdown.len() > 64 * 1024 {
        return None;
    }
    Some(
        markdown
            .replace("<br>", "\n")
            .replace("<br/>", "\n")
            .replace("<br />", "\n")
            .replace("\\|", "|")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&"),
    )
}

struct Cell {
    start: usize,
    end: usize,
    markers: Vec<(usize, Marker)>,
    empty: bool,
    omitted: bool,
    width: usize,
    height: usize,
    vertical: Option<Marker>,
}

impl Cell {
    fn read(events: &[Event<'_>], start: usize, end: usize) -> Self {
        let mut markers = Vec::new();
        let mut empty = true;
        for (offset, event) in events[start + 1..end].iter().enumerate() {
            match event {
                Event::InlineHtml(raw) if let Some(kind) = marker(raw) => {
                    markers.push((start + 1 + offset, kind));
                }
                Event::Text(value) if value.trim().is_empty() => {}
                _ => empty = false,
            }
        }
        let mut verticals = markers.iter().filter_map(|&(_, kind)| match kind {
            Marker::Start | Marker::Continue => Some(kind),
            Marker::Columns(_) => None,
        });
        let vertical = verticals.next().filter(|_| verticals.next().is_none());
        Self {
            start,
            end,
            markers,
            empty,
            omitted: false,
            width: 1,
            height: 1,
            vertical,
        }
    }

    fn placeholder(&self) -> bool {
        self.empty && self.markers.is_empty()
    }

    fn requested_width(&self) -> usize {
        let mut widths = self.markers.iter().filter_map(|&(_, kind)| match kind {
            Marker::Columns(width) => Some(width),
            _ => None,
        });
        widths
            .next()
            .filter(|_| widths.next().is_none())
            .unwrap_or(1)
    }
}

struct Row {
    head: bool,
    cells: Vec<Cell>,
}

fn rows(events: &[Event<'_>]) -> Vec<Row> {
    let mut rows = Vec::<Row>::new();
    let mut start = 0;
    for (index, event) in events.iter().enumerate() {
        match event {
            Event::Start(Tag::TableHead | Tag::TableRow) => rows.push(Row {
                head: matches!(event, Event::Start(Tag::TableHead)),
                cells: Vec::new(),
            }),
            Event::Start(Tag::TableCell) => start = index,
            Event::End(TagEnd::TableCell) => {
                rows.last_mut()
                    .expect("table cell belongs to a row")
                    .cells
                    .push(Cell::read(events, start, index));
            }
            _ => {}
        }
    }
    rows
}

fn apply_layout(rows: &mut [Row]) {
    for row in rows.iter_mut() {
        let cells = &mut row.cells;
        let mut column = 0;
        while column < cells.len() {
            let width = cells[column].requested_width();
            let end = column + width;
            if width > 1
                && end <= cells.len()
                && cells[column + 1..end].iter().all(Cell::placeholder)
            {
                cells[column].width = width;
                for cell in &mut cells[column + 1..end] {
                    cell.omitted = true;
                }
                column = end;
            } else {
                column += 1;
            }
        }
    }

    for row in 0..rows.len() {
        for column in 0..rows[row].cells.len() {
            let origin = &rows[row].cells[column];
            if origin.omitted
                || origin.vertical != Some(Marker::Start)
                || origin.width != origin.requested_width()
            {
                continue;
            }
            let width = origin.width;
            let mut height = 1;
            for continuation in &mut rows[row + 1..] {
                let Some(cell) = continuation.cells.get_mut(column) else {
                    break;
                };
                if cell.omitted
                    || !cell.empty
                    || cell.vertical != Some(Marker::Continue)
                    || cell.width != width
                    || cell.requested_width() != width
                {
                    break;
                }
                cell.omitted = true;
                height += 1;
            }
            rows[row].cells[column].height = height;
        }
    }
}

pub(crate) struct TableLayoutCell {
    pub(crate) start: usize,
    pub(crate) end: usize,
    pub(crate) omitted: bool,
    pub(crate) width: usize,
    pub(crate) height: usize,
    pub(crate) marker_indices: Vec<usize>,
}

pub(crate) struct TableLayoutRow {
    pub(crate) head: bool,
    pub(crate) cells: Vec<TableLayoutCell>,
}

pub(crate) fn compute_table_layout(events: &[Event<'_>]) -> Vec<TableLayoutRow> {
    let mut parsed = rows(events);
    apply_layout(&mut parsed);
    parsed
        .into_iter()
        .map(|row| TableLayoutRow {
            head: row.head,
            cells: row
                .cells
                .into_iter()
                .map(|cell| TableLayoutCell {
                    start: cell.start,
                    end: cell.end,
                    omitted: cell.omitted,
                    width: cell.width,
                    height: cell.height,
                    marker_indices: cell.markers.into_iter().map(|(idx, _)| idx).collect(),
                })
                .collect(),
        })
        .collect()
}

pub(crate) fn apply(events: &mut [Event<'_>]) {
    let mut index = 0;
    while index < events.len() {
        let Event::Start(Tag::Table(alignment)) = &events[index] else {
            index += 1;
            continue;
        };
        let alignment = alignment.clone();
        let Some(length) = events[index..]
            .iter()
            .position(|event| *event == Event::End(TagEnd::Table))
        else {
            break;
        };
        let events = &mut events[index..=index + length];
        index += length + 1;
        if !events
            .iter()
            .any(|event| matches!(event, Event::InlineHtml(raw) if marker(raw).is_some()))
        {
            continue;
        }
        let mut rows = rows(events);
        apply_layout(&mut rows);
        // HTML row spans cannot cross a row group. Share the body group in
        // this case, while retaining header cells in its first row.
        let shared_group = rows
            .first()
            .is_some_and(|row| row.head && row.cells.iter().any(|cell| cell.height > 1));
        if shared_group {
            let has_caption = matches!(
                events.get(1),
                Some(Event::InlineHtml(raw)) if raw.starts_with("<caption")
            );
            if has_caption {
                events[0] = html("<table>".into());
                if let Event::InlineHtml(raw) = &events[1] {
                    events[1] = html(format!("{raw}<tbody>"));
                }
            } else {
                events[0] = html("<table><tbody>".into());
            }
            events[length] = html("</tbody></table>\n".into());
            for event in events.iter_mut() {
                match event {
                    Event::Start(Tag::TableHead | Tag::TableRow) => *event = html("<tr>".into()),
                    Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                        *event = html("</tr>\n".into())
                    }
                    _ => {}
                }
            }
        }
        for row in rows {
            let tag = if row.head { "th" } else { "td" };
            for (column, cell) in row.cells.into_iter().enumerate() {
                if cell.omitted {
                    events[cell.start..=cell.end].fill_with(|| html(String::new()));
                    continue;
                }
                for (index, _) in cell.markers {
                    events[index] = html(String::new());
                }
                let mut open = format!("<{tag}");
                if shared_group && row.head {
                    open.push_str(" scope=\"col\"");
                }
                match alignment.get(column) {
                    Some(Alignment::Left) => open.push_str(" align=\"left\""),
                    Some(Alignment::Center) => open.push_str(" align=\"center\""),
                    Some(Alignment::Right) => open.push_str(" align=\"right\""),
                    _ => {}
                }
                if cell.width > 1 {
                    write!(open, " colspan=\"{}\"", cell.width).unwrap();
                }
                if cell.height > 1 {
                    write!(open, " rowspan=\"{}\"", cell.height).unwrap();
                }
                open.push('>');
                events[cell.start] = html(open);
                events[cell.end] = html(format!("</{tag}>"));
            }
        }
    }
}
