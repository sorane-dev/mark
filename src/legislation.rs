// SPDX-License-Identifier: MIT OR Apache-2.0

//! Five legislative papers from one ordered, structured amendment manuscript.
//! Text fields are literal. Only explicit replacement spans are underlined.

use crate::{WritingMode, inline::escape};
use serde::Deserialize;
use std::{collections::BTreeSet, fmt::Write};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manuscript {
    typesetting: Option<crate::typesetting::Settings>,
    law: String,
    citation: String,
    reason: String,
    commencement: String,
    clauses: Vec<Clause>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Clause {
    article: String,
    #[serde(default)]
    paragraph: Option<u16>,
    #[serde(default)]
    item: Option<String>,
    #[serde(default)]
    heading: Option<String>,
    text: Vec<Segment>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    instruction: Option<String>,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Segment {
    Common(String),
    Change { before: String, after: String },
}

fn kanji_number(n: u16) -> String {
    let mut out = String::new();
    for (base, unit) in [(1000, "千"), (100, "百"), (10, "十"), (1, "")] {
        let digit = n / base % 10;
        if digit > 0 {
            if digit != 1 || base == 1 {
                out.push(
                    ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'][digit as usize],
                );
            }
            out.push_str(unit);
        }
    }
    out
}

impl Clause {
    fn location(&self) -> String {
        let mut label = self.article.clone();
        if let Some(n) = &self.paragraph {
            write!(label, "第{}項", kanji_number(*n)).unwrap();
        }
        if let Some(n) = &self.item {
            write!(label, "第{n}号").unwrap();
        }
        label
    }

    fn plain(&self, amended: bool) -> String {
        self.text
            .iter()
            .map(|s| match s {
                Segment::Common(text) => text.as_str(),
                Segment::Change { before, after } => {
                    if amended {
                        after
                    } else {
                        before
                    }
                }
            })
            .collect()
    }

    fn validate(&self) -> Result<(), String> {
        let loc = self.location();
        if self.article.trim().is_empty()
            || self.paragraph.is_some_and(|n| !(1..=9999).contains(&n))
            || [&self.item, &self.heading, &self.summary, &self.instruction]
                .iter()
                .any(|field| field.as_ref().is_some_and(|s| s.trim().is_empty()))
        {
            return Err(format!("{loc}: empty field"));
        }
        let old = self.plain(false);
        let new = self.plain(true);
        let edits: Vec<_> = self
            .text
            .iter()
            .filter_map(|s| match s {
                Segment::Change { before, after } => Some((before, after)),
                _ => None,
            })
            .collect();
        if edits.is_empty() {
            if old.trim().is_empty() || self.summary.is_some() || self.instruction.is_some() {
                return Err(format!("{loc}: invalid reference clause"));
            }
        } else {
            if old == new || edits.iter().any(|(a, b)| a == b) || self.summary.is_none() {
                return Err(format!("{loc}: changed text and summary required"));
            }
            if self.instruction.is_none()
                && (edits.len() != 1
                    || edits.iter().any(|(a, b)| {
                        a.trim().is_empty()
                            || b.trim().is_empty()
                            || old.matches(a.as_str()).count() != 1
                    }))
            {
                return Err(format!(
                    "{loc}: supply instruction for insertion, deletion or ambiguous replacement"
                ));
            }
        }
        Ok(())
    }

    fn paragraph_html(&self, amended: bool, mark: bool) -> String {
        if self.plain(amended).is_empty() {
            return if amended {
                "〔削除〕"
            } else {
                "〔新設〕"
            }
            .into();
        }
        let mut out = String::new();
        if let Some(h) = &self.heading {
            write!(out, "<p>　（{}）</p>", escape(h)).unwrap();
        }
        let number = self.paragraph.filter(|&n| n > 1).map(|n| {
            n.to_string()
                .chars()
                .map(|c| char::from_u32(c as u32 + 0xfee0).unwrap_or(c))
                .collect::<String>()
        });
        let label = self
            .item
            .as_ref()
            .or(number.as_ref())
            .unwrap_or(&self.article);
        let indent = label.chars().count() + 1;
        let start = indent + usize::from(self.item.is_some());
        write!(
            out,
            "<p style=\"margin-inline-start:{start}em;text-indent:-{indent}em\">{}　",
            escape(label)
        )
        .unwrap();
        for piece in &self.text {
            match piece {
                Segment::Common(s) => out.push_str(&escape(s)),
                Segment::Change { before, after } => {
                    let text = escape(if amended { after } else { before });
                    if mark && !text.is_empty() {
                        write!(out, "<u>{text}</u>").unwrap();
                    } else {
                        out.push_str(&text);
                    }
                }
            }
        }
        out.push_str("</p>");
        out
    }
}

const PARTS: [(&str, &str); 5] = [
    ("outline", "要綱"),
    ("bill", "法律案"),
    ("reason", "理由"),
    ("comparison", "新旧対照表"),
    ("references", "参照条文"),
];

/// Render a UTF-8 JSON manuscript to standalone HTML for the typesetter.
/// Select all five papers with `None`, or one of `outline`, `bill`, `reason`,
/// `comparison`, and `references`. Validates the entire manuscript first.
pub fn render(source: &str, part: Option<&str>, mode: WritingMode) -> Result<String, String> {
    render_with_profile(source, part, None, Some(mode))
}

/// Render with CLI overrides, otherwise use the manuscript profile and direction.
pub fn render_with_profile(
    source: &str,
    part: Option<&str>,
    profile: Option<crate::typesetting::Profile>,
    mode: Option<WritingMode>,
) -> Result<String, String> {
    let doc: Manuscript = serde_json::from_str(source).map_err(|e| e.to_string())?;
    let mut settings = profile
        .map(crate::typesetting::Settings::new)
        .or(doc.typesetting);
    if let Some(s) = &mut settings
        && mode.is_some()
    {
        s.writing_mode = mode;
    }
    let mode = settings.map(|s| s.mode()).or(mode).unwrap_or_default();
    if [&doc.law, &doc.citation, &doc.reason, &doc.commencement]
        .iter()
        .any(|s| s.trim().is_empty())
    {
        return Err("law, citation, reason and commencement are required".into());
    }
    if let Some(name) = part
        && !PARTS.iter().any(|(k, _)| *k == name)
    {
        return Err(format!("unknown legislative part: {name}"));
    }
    let mut seen = BTreeSet::new();
    for clause in &doc.clauses {
        clause.validate()?;
        if !seen.insert(clause.location()) {
            return Err(format!("duplicate clause: {}", clause.location()));
        }
    }
    let edits: Vec<_> = doc.clauses.iter().filter(|c| c.summary.is_some()).collect();
    if edits.is_empty() {
        return Err("at least one amendment required".into());
    }
    let law = escape(&doc.law);
    let reference = format!("{law}（{}）", escape(&doc.citation));
    let title = format!("{law}の一部を改正する法律案");
    let direction = match mode {
        WritingMode::Vertical => "vertical-rl",
        WritingMode::Horizontal => "horizontal-tb",
    };
    let mut out = format!(
        "<!doctype html><html lang=\"ja\"><meta charset=\"utf-8\"><title>{title}</title><style>html{{writing-mode:{direction}}}"
    );
    out.push_str(include_str!("../assets/legislation.css"));
    if let Some(s) = settings {
        out.push_str(&s.css());
    }
    out.push_str("</style><body>");
    let mut first = true;
    for (key, name) in PARTS {
        if part.is_some_and(|v| v != key) {
            continue;
        }
        let class = if first { "" } else { " class=\"new-paper\"" };
        first = false;
        let heading = if key == "bill" {
            title.clone()
        } else {
            format!("{title}　{name}")
        };
        write!(out, "<h1 id=\"{key}\"{class}>{heading}</h1>").unwrap();
        match key {
            "outline" => {
                for c in &edits {
                    write!(
                        out,
                        "<p>○　{}（{}関係）</p>",
                        escape(c.summary.as_ref().unwrap()),
                        escape(&c.location())
                    )
                    .unwrap();
                }
                write!(out, "<p>○　{}（附則関係）</p>", escape(&doc.commencement)).unwrap();
            }
            "bill" => {
                write!(out, "<p>　{reference}の一部を次のように改正する。</p>").unwrap();
                for c in &edits {
                    if let Some(instruction) = &c.instruction {
                        write!(out, "<p>　{}</p>", escape(instruction)).unwrap();
                    } else {
                        for seg in &c.text {
                            if let Segment::Change { before, after } = seg {
                                write!(
                                    out,
                                    "<p>　{}中「{}」を「{}」に改める。</p>",
                                    escape(&c.location()),
                                    escape(before),
                                    escape(after)
                                )
                                .unwrap();
                            }
                        }
                    }
                }
                write!(
                    out,
                    "<p>　　　附　則</p><p>　{}</p>",
                    escape(&doc.commencement)
                )
                .unwrap();
            }
            "reason" => write!(out, "<p>　{}</p>", escape(&doc.reason)).unwrap(),
            "comparison" => {
                write!(out,"<p>○{reference}（傍線の部分は改正部分）</p><table class=\"sorane-vertical-comparison\"><thead><tr><th>改正案</th><th>現行</th></tr></thead><tbody>").unwrap();
                let affected: BTreeSet<_> = edits.iter().map(|c| &c.article).collect();
                for c in doc.clauses.iter().filter(|c| affected.contains(&c.article)) {
                    write!(
                        out,
                        "<tr><td>{}</td><td>{}</td></tr>",
                        c.paragraph_html(true, true),
                        c.paragraph_html(false, true)
                    )
                    .unwrap();
                }
                out.push_str("</tbody></table>");
            }
            "references" => {
                write!(out, "<p>○{reference}（抄）</p>").unwrap();
                for c in &doc.clauses {
                    if !c.plain(false).is_empty() {
                        out.push_str(&c.paragraph_html(false, false));
                    }
                }
            }
            _ => unreachable!(),
        }
    }
    out.push_str("</body></html>");
    Ok(out)
}
