// SPDX-License-Identifier: MIT OR Apache-2.0

//! CSS cascade, logical-axis normalization, pseudo-element resolution, and `@page` master selection.

mod cascade;
mod page;
mod types;

use crate::css::{Stylesheet, parse_stylesheet};

pub use cascade::compute_styles;
pub use page::{
    PageMarks, PageMasterSet, ResolvedFootnoteArea, ResolvedMarginBox, ResolvedPageMaster,
};
pub use types::{
    AlignItemsStyle, BoxDecorationBreak, BreakInside, BreakValue, ColumnSpan, ComputedStyle,
    Display, FlexDirectionStyle, FlexWrapStyle, FloatValue, FootnoteDisplay, FootnotePolicy,
    HangingPunctuation, JustifyContentStyle, LineBreak, LogicalEdges, PhysicalEdges, PositionValue,
    PseudoStyles, RubyAlign, RubyPosition, StyledTree, TextAlign, TextAlignLast,
    TextCombineUpright, TextOrientation, WritingMode,
};

/// Minimal user-agent print stylesheet establishing HTML element defaults.
pub fn ua_print_stylesheet() -> Stylesheet {
    parse_stylesheet(
        "\
head, style, script, meta, link, title, rp, template { display: none; }
html, body, main, section, article, aside, nav, header, footer, div, p, blockquote, figure, figcaption, pre, hr, ul, ol, dl, dt, dd, details, summary, address { display: block; }
li { display: list-item; }
table { display: table; }
thead { display: table-header-group; }
tbody { display: table-row-group; }
tfoot { display: table-footer-group; }
tr { display: table-row; }
th, td { display: table-cell; }
caption { display: table-caption; }
ruby { display: ruby; }
rb { display: ruby-base; }
rt { display: ruby-text; font-size: 0.5em; }
h1 { display: block; font-size: 2em; font-weight: 700; margin: 0.67em 0; }
h2 { display: block; font-size: 1.5em; font-weight: 700; margin: 0.75em 0; }
h3 { display: block; font-size: 1.17em; font-weight: 700; margin: 0.83em 0; }
h4 { display: block; font-size: 1em; font-weight: 700; margin: 1em 0; }
h5 { display: block; font-size: 0.83em; font-weight: 700; margin: 1.17em 0; }
h6 { display: block; font-size: 0.67em; font-weight: 700; margin: 1.33em 0; }
p { margin-block: 0.8em; }
pre { white-space: pre; font-family: monospace; }
code, kbd, samp { font-family: monospace; }
strong, b, th { font-weight: 700; }
em, i { font-style: italic; }
u, ins { text-decoration: underline; }
del, s { text-decoration: line-through; }
mark { background-color: #fff3a3; }
ins { background-color: #e6f6e6; }
del { color: #9a2c2c; }
sup, sub { font-size: 0.72em; }
small { font-size: 0.833em; }
",
    )
}
