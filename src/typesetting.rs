// SPDX-License-Identifier: MIT OR Apache-2.0
//! Japanese page settings shared by standalone HTML and legislative manuscripts.

use crate::{Metadata, WritingMode};
use serde::Deserialize;
use std::fmt::Write;

/// Named layouts. These are editable starting points, not submission standards.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Profile {
    /// General Japanese prose.
    JpGeneral,
    /// Horizontal administrative document.
    JpGovernment,
    /// Vertical Diet bill, 48 characters by 13 lines.
    JpDietBill,
    /// Vertical amendment table with continuous rules.
    JpAmendment,
    /// Two vertical bands.
    JpGazette,
    /// Vertical book.
    JpBook,
    /// Horizontal report.
    JpReport,
}

impl std::str::FromStr for Profile {
    type Err = String;
    fn from_str(name: &str) -> Result<Self, String> {
        Self::deserialize(serde_json::Value::String(name.into())).map_err(|e| e.to_string())
    }
}

impl Profile {
    /// Stable public identifier used by CLI flags and HTML metadata.
    pub fn name(self) -> &'static str {
        match self {
            Self::JpGeneral => "jp-general",
            Self::JpGovernment => "jp-government",
            Self::JpDietBill => "jp-diet-bill",
            Self::JpAmendment => "jp-amendment",
            Self::JpGazette => "jp-gazette",
            Self::JpBook => "jp-book",
            Self::JpReport => "jp-report",
        }
    }
    /// Default page geometry and typography.
    pub fn css(self) -> &'static str {
        match self {
            Self::JpGeneral => {
                "@page {size:A4;margin:20mm} body {font-size:11pt;line-height:1.7;line-break:strict}"
            }
            Self::JpGovernment => {
                "@page {size:A4;margin:25mm 20mm} body {font-size:10.5pt;line-height:1.6;line-break:strict} p {text-indent:1em}"
            }
            Self::JpDietBill => include_str!("../assets/jp-diet-bill.css"),
            Self::JpAmendment => {
                "@page {size:A4;margin:27mm 30mm 22mm} body {font-size:11pt;line-height:1.75;line-break:strict} td,th {font-size:10pt;line-height:1.75} th {text-align:center;letter-spacing:6em}"
            }
            Self::JpGazette => {
                "@page {size:A4;margin:24mm 16mm 21mm} body {font-size:8.5pt;line-height:1.4;line-break:strict;column-count:2;column-gap:24pt;column-rule:0.6pt solid black;--sorane-lines-per-column:30} p {margin:0} td,th {font-size:8pt;line-height:1.45} th {text-align:center;letter-spacing:3em}"
            }
            Self::JpBook => {
                "@page {size:A5;margin:18mm} body {font-size:10.5pt;line-height:1.75;line-break:strict;text-align:justify} p {text-indent:1em}"
            }
            Self::JpReport => {
                "@page {size:A4;margin:20mm 18mm} body {font-size:10.5pt;line-height:1.65;line-break:strict} p {widows:3;orphans:3}"
            }
        }
    }
}

/// Optional vertical manuscript grid.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grid {
    /// Maximum characters per line.
    #[serde(deserialize_with = "grid_count")]
    pub characters: u16,
    /// Line slots per band.
    #[serde(deserialize_with = "grid_count")]
    pub lines: u16,
}

fn grid_count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let n = u16::deserialize(d)?;
    if (1..=200).contains(&n) {
        Ok(n)
    } else {
        Err(serde::de::Error::custom("grid counts must be 1..=200"))
    }
}

/// Generic font preference; the PDF engine still needs a supplied font.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Font {
    /// Japanese serif type.
    Mincho,
    /// Japanese sans-serif type.
    Gothic,
}

/// Opening bracket placement at the start of a paragraph (JLREQ §3.1.5).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum ParagraphStartBracket {
    /// Engine default placement.
    Auto,
    /// Align opening bracket flush with the line head.
    Flush,
    /// Half-width indent.
    HalfWidth,
    /// Full-width indent.
    FullWidth,
}

impl ParagraphStartBracket {
    fn as_css(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Flush => "flush",
            Self::HalfWidth => "half-width",
            Self::FullWidth => "full-width",
        }
    }
}

fn gyodori_lines<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
    let v = Option::<u8>::deserialize(d)?;
    if let Some(n) = v
        && !(1..=12).contains(&n)
    {
        return Err(serde::de::Error::custom("gyodori lines must be 1..=12"));
    }
    Ok(v)
}

fn widow_char_count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u8>, D::Error> {
    let v = Option::<u8>::deserialize(d)?;
    if let Some(n) = v
        && !(2..=6).contains(&n)
    {
        return Err(serde::de::Error::custom("widow_chars must be 2..=6"));
    }
    Ok(v)
}

/// The optional `typesetting` object in Markdown metadata and .law.json.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Starting layout.
    pub profile: Profile,
    /// Override the default writing direction.
    #[serde(default)]
    pub writing_mode: Option<WritingMode>,
    /// Override grid dimensions.
    pub grid: Option<Grid>,
    /// Generic family.
    pub font: Option<Font>,
    /// JLREQ §4.1.6 line allocation (`-sorane-gyodori`) for `h1` headings (`1..=12`).
    #[serde(default, deserialize_with = "gyodori_lines")]
    pub gyodori_h1: Option<u8>,
    /// JLREQ §4.1.6 line allocation (`-sorane-gyodori`) for `h2` headings (`1..=12`).
    #[serde(default, deserialize_with = "gyodori_lines")]
    pub gyodori_h2: Option<u8>,
    /// JLREQ §4.1.6 line allocation (`-sorane-gyodori`) for `h3` headings (`1..=12`).
    #[serde(default, deserialize_with = "gyodori_lines")]
    pub gyodori_h3: Option<u8>,
    /// JLREQ §3.4.3 automatic parentheses around inline warichu notes.
    #[serde(default)]
    pub warichu_brackets: Option<bool>,
    /// JLREQ §3.1.5 paragraph-start opening bracket placement.
    #[serde(default)]
    pub paragraph_start_bracket: Option<ParagraphStartBracket>,
    /// Minimum trailing characters kept off a lone final line (`2..=6`).
    #[serde(default, deserialize_with = "widow_char_count")]
    pub widow_chars: Option<u8>,
}
impl Settings {
    /// Use the profile defaults.
    pub fn new(profile: Profile) -> Self {
        Self {
            profile,
            writing_mode: None,
            grid: None,
            font: None,
            gyodori_h1: None,
            gyodori_h2: None,
            gyodori_h3: None,
            warichu_brackets: None,
            paragraph_start_bracket: None,
            widow_chars: None,
        }
    }
    /// Read and validate the front matter object.
    pub fn from_metadata(m: &Metadata) -> Result<Option<Self>, String> {
        m.values
            .get("typesetting")
            .map(|v| serde_json::from_value(v.clone()).map_err(|e| format!("typesetting: {e}")))
            .transpose()
    }
    /// Resolved direction.
    pub fn mode(self) -> WritingMode {
        self.writing_mode.unwrap_or(match self.profile {
            Profile::JpGeneral | Profile::JpGovernment | Profile::JpReport => {
                WritingMode::Horizontal
            }
            _ => WritingMode::Vertical,
        })
    }
    /// Stylesheet containing only built-in rules and typed settings.
    pub fn css(self) -> String {
        let mut css = self.profile.css().to_owned();
        let direction = if self.mode() == WritingMode::Vertical {
            "vertical-rl"
        } else {
            "horizontal-tb"
        };
        writeln!(
            css,
            "\nhtml {{ writing-mode: {direction}; --sorane-typesetting-profile: {}; }}",
            self.profile.name()
        )
        .unwrap();
        if matches!(
            self.profile,
            Profile::JpGazette | Profile::JpAmendment | Profile::JpDietBill
        ) {
            css.push_str(
                "table.sorane-vertical-comparison { --sorane-comparison-rules: continuous; }\n",
            );
        }
        if let Some(grid) = self.grid {
            writeln!(
                css,
                "body {{ --sorane-characters-per-line: {}; --sorane-lines-per-column: {}; }}",
                grid.characters, grid.lines
            )
            .unwrap();
        }
        if let Some(font) = self.font {
            let family = match font {
                Font::Mincho => "serif",
                Font::Gothic => "sans-serif",
            };
            writeln!(css, "body {{ font-family: {family}; }}").unwrap();
        }
        if let Some(n) = self.gyodori_h1 {
            writeln!(css, "h1 {{ -sorane-gyodori: {n}; }}").unwrap();
        }
        if let Some(n) = self.gyodori_h2 {
            writeln!(css, "h2 {{ -sorane-gyodori: {n}; }}").unwrap();
        }
        if let Some(n) = self.gyodori_h3 {
            writeln!(css, "h3 {{ -sorane-gyodori: {n}; }}").unwrap();
        }
        if self.warichu_brackets == Some(true) {
            css.push_str(".sorane-warichu { -sorane-warichu-brackets: auto; }\n");
        }
        if let Some(bracket) = self.paragraph_start_bracket {
            writeln!(
                css,
                "body {{ -sorane-paragraph-start-bracket: {}; }}",
                bracket.as_css()
            )
            .unwrap();
        }
        if let Some(n) = self.widow_chars {
            writeln!(css, "p {{ -sorane-widow-chars: {n}; }}").unwrap();
        }
        css
    }
}
