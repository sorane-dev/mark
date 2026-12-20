// SPDX-License-Identifier: MIT OR Apache-2.0

//! CSS cascade, logical-axis normalization, pseudo-element resolution, and `@page` master selection.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    css::{
        MarginBoxType, PagePseudo, PageRule, RawDeclaration, Stylesheet, parse_inline_style,
        parse_stylesheet,
        selector::{PseudoElement, Specificity, matches_selector},
        values::{
            ContentValue, CounterOp, LengthPercentage, PageSize, PageSizeSpec, StringSetEntry,
            eval_calc_pt, parse_box_shorthand_2, parse_box_shorthand_4, parse_content_value,
            parse_counter_ops, parse_length_percentage, parse_page_size, parse_string_set,
            resolve_vars,
        },
    },
    dom::{Dom, NodeId},
};

/// Writing mode controlling logical-to-physical axis projection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum WritingMode {
    /// Horizontal top-to-bottom (`horizontal-tb`).
    #[default]
    HorizontalTb,
    /// Vertical right-to-left (`vertical-rl`).
    VerticalRl,
    /// Vertical left-to-right (`vertical-lr`).
    VerticalLr,
}

impl WritingMode {
    /// Return whether lines advance vertically along the inline axis.
    pub fn is_vertical(self) -> bool {
        matches!(self, Self::VerticalRl | Self::VerticalLr)
    }
}

/// Glyph orientation inside vertical writing modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum TextOrientation {
    /// UAX #50 default (`mixed`).
    #[default]
    Mixed,
    /// All glyphs upright (`upright`).
    Upright,
    /// All glyphs rotated sideways (`sideways`).
    Sideways,
}

/// Tate-chu-yoko (`text-combine-upright`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum TextCombineUpright {
    /// Normal layout (`none`).
    #[default]
    None,
    /// Combine entire inline box upright (`all`).
    All,
}

/// Line breaking strictness for Japanese kinsoku shori.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum LineBreak {
    /// UA default (`auto`).
    #[default]
    Auto,
    /// Permissive breaking (`loose`).
    Loose,
    /// Standard breaking (`normal`).
    Normal,
    /// Strict JLREQ breaking (`strict`).
    Strict,
    /// Break at any typographic boundary (`anywhere`).
    Anywhere,
}

/// Hanging punctuation policy (`hanging-punctuation`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum HangingPunctuation {
    /// Disabled (`none`).
    #[default]
    None,
    /// Allow end punctuation to hang (`allow-end`).
    AllowEnd,
    /// Hang opening punctuation (`first`).
    First,
    /// Hang closing punctuation (`last`).
    Last,
    /// Force end punctuation to hang (`force-end`).
    ForceEnd,
}

/// Ruby annotation placement relative to base text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum RubyPosition {
    /// Over (top in horizontal, right in `vertical-rl`).
    #[default]
    Over,
    /// Under (bottom in horizontal, left in `vertical-rl`).
    Under,
}

/// Ruby annotation justification.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum RubyAlign {
    /// Distribute extra space around ruby characters (`space-around`).
    #[default]
    SpaceAround,
    /// Start-aligned (`start`).
    Start,
    /// Centered (`center`).
    Center,
    /// Space between characters (`space-between`).
    SpaceBetween,
}

/// CSS `display` box type subset.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum Display {
    /// `block`
    Block,
    /// `inline`
    #[default]
    Inline,
    /// `inline-block`
    InlineBlock,
    /// `list-item`
    ListItem,
    /// `table`
    Table,
    /// `table-header-group`
    TableHeaderGroup,
    /// `table-row-group`
    TableRowGroup,
    /// `table-footer-group`
    TableFooterGroup,
    /// `table-row`
    TableRow,
    /// `table-cell`
    TableCell,
    /// `table-caption`
    TableCaption,
    /// `flex`
    Flex,
    /// `grid`
    Grid,
    /// `ruby`
    Ruby,
    /// `ruby-base`
    RubyBase,
    /// `ruby-text`
    RubyText,
    /// `none`
    None,
}

impl Display {
    /// Return whether this display value establishes a block-level box.
    pub fn is_block_level(self) -> bool {
        matches!(
            self,
            Self::Block
                | Self::ListItem
                | Self::Table
                | Self::TableHeaderGroup
                | Self::TableRowGroup
                | Self::TableFooterGroup
                | Self::TableRow
                | Self::TableCaption
                | Self::Flex
                | Self::Grid
        )
    }
}

/// Fragmentation break control for `break-before` and `break-after`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum BreakValue {
    /// No forced break (`auto`).
    #[default]
    Auto,
    /// Force break to next page (`page` / `always`).
    Page,
    /// Force break to right/recto page (`right`).
    Right,
    /// Force break to left/verso page (`left`).
    Left,
    /// Force break to next column (`column`).
    Column,
    /// Avoid breaking at this boundary (`avoid`).
    Avoid,
}

/// Fragmentation break control for `break-inside`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum BreakInside {
    /// Allow breaks inside (`auto`).
    #[default]
    Auto,
    /// Avoid breaking inside (`avoid`).
    Avoid,
}

/// Control how box backgrounds, borders, and rounded corners behave across fragmentation breaks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum BoxDecorationBreak {
    /// Slice decorations across fragment edges (`slice`).
    #[default]
    Slice,
    /// Repeat full corner radii and padding on every fragment (`clone`).
    Clone,
}

/// CSS `float` value including GCPM footnotes and page floats.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum FloatValue {
    /// Normal flow (`none`).
    #[default]
    None,
    /// Physical left float (`left`).
    Left,
    /// Physical right float (`right`).
    Right,
    /// Page float top (`top`).
    Top,
    /// Page float bottom (`bottom`).
    Bottom,
    /// GCPM footnote float (`footnote`).
    Footnote,
    /// Logical block-start float (`block-start`).
    BlockStart,
    /// Logical block-end float (`block-end`).
    BlockEnd,
    /// Logical inline-start float (`inline-start`).
    InlineStart,
    /// Logical inline-end float (`inline-end`).
    InlineEnd,
}

/// Inline text alignment (`text-align`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum TextAlign {
    /// Logical start (`start`).
    #[default]
    Start,
    /// Logical end (`end`).
    End,
    /// Physical left (`left`).
    Left,
    /// Physical right (`right`).
    Right,
    /// Centered (`center`).
    Center,
    /// Justified (`justify`).
    Justify,
}

/// Last-line inline alignment (`text-align-last`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum TextAlignLast {
    /// Inherit behavior from `text-align` (`auto`).
    #[default]
    Auto,
    /// Logical start (`start`).
    Start,
    /// Logical end (`end`).
    End,
    /// Physical left (`left`).
    Left,
    /// Physical right (`right`).
    Right,
    /// Centered (`center`).
    Center,
    /// Justified (`justify`).
    Justify,
}

/// Multi-column span behavior (`column-span`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum ColumnSpan {
    /// Stay within the current column (`none`).
    #[default]
    None,
    /// Span all columns (`all`).
    All,
}

/// GCPM footnote display mode (`footnote-display`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum FootnoteDisplay {
    /// Block-level footnote (`block`).
    #[default]
    Block,
    /// Inline footnote (`inline`).
    Inline,
    /// Compact footnote (`compact`).
    Compact,
}

/// GCPM footnote placement policy (`footnote-policy`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum FootnotePolicy {
    /// Allow footnote deferral to the next page if space is tight (`auto`).
    #[default]
    Auto,
    /// Keep the referring line and its footnote on the same page (`line`).
    Line,
    /// Keep the entire referring block and its footnote on the same page (`block`).
    Block,
}

/// Flexbox main-axis direction (`flex-direction`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum FlexDirectionStyle {
    /// Horizontal left-to-right (`row`).
    #[default]
    Row,
    /// Horizontal right-to-left (`row-reverse`).
    RowReverse,
    /// Vertical top-to-bottom (`column`).
    Column,
    /// Vertical bottom-to-top (`column-reverse`).
    ColumnReverse,
}

/// Flexbox wrapping policy (`flex-wrap`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum FlexWrapStyle {
    /// Single line (`nowrap`).
    #[default]
    NoWrap,
    /// Multi-line wrap (`wrap`).
    Wrap,
    /// Multi-line reverse wrap (`wrap-reverse`).
    WrapReverse,
}

/// Cross-axis item alignment for flex/grid containers (`align-items`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum AlignItemsStyle {
    /// Stretch items to fill cross axis (`stretch`).
    #[default]
    Stretch,
    /// Align items at start (`start` / `flex-start`).
    Start,
    /// Align items at end (`end` / `flex-end`).
    End,
    /// Center items (`center`).
    Center,
}

/// Main-axis content distribution for flex/grid containers (`justify-content`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub enum JustifyContentStyle {
    /// Pack items toward start (`start` / `flex-start`).
    #[default]
    Start,
    /// Pack items toward end (`end` / `flex-end`).
    End,
    /// Center items (`center`).
    Center,
    /// Distribute with space between items (`space-between`).
    SpaceBetween,
    /// Distribute with equal space around items (`space-around`).
    SpaceAround,
    /// Distribute with equal space between and around items (`space-evenly`).
    SpaceEvenly,
}

/// Logical four-edge box property container.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct LogicalEdges<T> {
    /// Leading edge along the block axis.
    pub block_start: T,
    /// Trailing edge along the block axis.
    pub block_end: T,
    /// Leading edge along the inline axis.
    pub inline_start: T,
    /// Trailing edge along the inline axis.
    pub inline_end: T,
}

impl<T: Copy> LogicalEdges<T> {
    /// Create edges with all four sides set to `value`.
    pub const fn uniform(value: T) -> Self {
        Self {
            block_start: value,
            block_end: value,
            inline_start: value,
            inline_end: value,
        }
    }
}

/// Physical four-edge box property container (`top`, `right`, `bottom`, `left`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct PhysicalEdges<T> {
    /// Top edge.
    pub top: T,
    /// Right edge.
    pub right: T,
    /// Bottom edge.
    pub bottom: T,
    /// Left edge.
    pub left: T,
}

/// Logical-normalized computed style for a DOM element or pseudo-element.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ComputedStyle {
    /// Resolved writing mode.
    pub writing_mode: WritingMode,
    /// Vertical glyph orientation.
    pub text_orientation: TextOrientation,
    /// Tate-chu-yoko combination.
    pub text_combine_upright: TextCombineUpright,
    /// Emphasis marks (`text-emphasis` / `-webkit-text-emphasis`).
    pub text_emphasis: Option<String>,
    /// Line-break strictness (JLREQ).
    pub line_break: LineBreak,
    /// Hanging punctuation rule.
    pub hanging_punctuation: HangingPunctuation,
    /// Ruby placement.
    pub ruby_position: RubyPosition,
    /// Ruby alignment.
    pub ruby_align: RubyAlign,

    /// Computed font size in points (`pt`).
    pub font_size_pt: f32,
    /// Numeric font weight (`100..=900`).
    pub font_weight: u16,
    /// Font style keyword (`normal`, `italic`, `oblique`).
    pub font_style: String,
    /// Font family stack string.
    pub font_family: Option<String>,
    /// Line height multiplier or raw length string.
    pub line_height: Option<String>,
    /// Inline text alignment.
    pub text_align: TextAlign,
    /// Last-line text alignment.
    pub text_align_last: TextAlignLast,
    /// First-line indentation along the inline axis.
    pub text_indent: Option<LengthPercentage>,
    /// Whitespace handling (`normal`, `pre`, `pre-wrap`, `nowrap`, etc.).
    pub white_space: String,
    /// Foreground color literal.
    pub color: Option<String>,

    /// Computed `display` box type.
    pub display: Display,
    /// Logical inline size (`width` in horizontal, `height` in vertical).
    pub inline_size: LengthPercentage,
    /// Logical block size (`height` in horizontal, `width` in vertical).
    pub block_size: LengthPercentage,
    /// Minimum logical inline size.
    pub min_inline_size: Option<LengthPercentage>,
    /// Maximum logical inline size.
    pub max_inline_size: Option<LengthPercentage>,
    /// Minimum logical block size.
    pub min_block_size: Option<LengthPercentage>,
    /// Maximum logical block size.
    pub max_block_size: Option<LengthPercentage>,
    /// Logical margins.
    pub margin: LogicalEdges<LengthPercentage>,
    /// Logical padding.
    pub padding: LogicalEdges<LengthPercentage>,
    /// Logical border widths in points (`pt`).
    pub border_width: LogicalEdges<f32>,

    /// Named page assignment (`page: landscape`).
    pub page: Option<String>,
    /// Forced/avoided break before box.
    pub break_before: BreakValue,
    /// Forced/avoided break after box.
    pub break_after: BreakValue,
    /// Break policy inside box.
    pub break_inside: BreakInside,
    /// Fragment decoration behavior (`box-decoration-break: slice | clone`).
    pub box_decoration_break: BoxDecorationBreak,
    /// Minimum lines at block start (`orphans`).
    pub orphans: u16,
    /// Minimum lines at block end (`widows`).
    pub widows: u16,
    /// Float / footnote placement.
    pub float: FloatValue,
    /// GCPM `string-set` captures.
    pub string_set: Vec<StringSetEntry>,
    /// CSS `counter-reset` operations.
    pub counter_reset: Vec<CounterOp>,
    /// CSS `counter-increment` operations.
    pub counter_increment: Vec<CounterOp>,
    /// CSS generated `content` value.
    pub content: ContentValue,
    /// Multi-column count (`column-count`).
    pub column_count: Option<u8>,
    /// Multi-column gap in points (`pt`).
    pub column_gap_pt: Option<f32>,
    /// Multi-column separator rule string (`column-rule`).
    pub column_rule: Option<String>,
    /// Multi-column span behavior (`column-span`).
    pub column_span: ColumnSpan,
    /// GCPM footnote display mode (`footnote-display`).
    pub footnote_display: FootnoteDisplay,
    /// GCPM footnote placement policy (`footnote-policy`).
    pub footnote_policy: FootnotePolicy,
    /// Flexbox main-axis direction (`flex-direction`).
    pub flex_direction: FlexDirectionStyle,
    /// Flexbox wrapping policy (`flex-wrap`).
    pub flex_wrap: FlexWrapStyle,
    /// Flexbox grow factor (`flex-grow`).
    pub flex_grow: f32,
    /// Flexbox shrink factor (`flex-shrink`).
    pub flex_shrink: f32,
    /// Row gap between grid/flex tracks in points (`pt`).
    pub row_gap_pt: Option<f32>,
    /// Raw CSS `grid-template-columns` value.
    pub grid_template_columns: Option<String>,
    /// Cross-axis item alignment (`align-items`).
    pub align_items: AlignItemsStyle,
    /// Main-axis content distribution (`justify-content`).
    pub justify_content: JustifyContentStyle,
    /// Background color literal (`background-color` / `background`).
    pub background_color: Option<String>,
    /// Border color literal (`border-color` / `border`).
    pub border_color: Option<String>,
    /// Logical inline-start accent border color (`border-inline-start` / `border-left`).
    pub border_inline_start_color: Option<String>,
    /// Uniform corner radius in points (`border-radius`).
    pub border_radius_pt: f32,
    /// Additional horizontal/vertical glyph tracking in points (`letter-spacing`).
    pub letter_spacing_pt: f32,
    /// Text underline decoration (`text-decoration: underline`).
    pub text_decoration_underline: bool,
    /// Text strikethrough decoration (`text-decoration: line-through`).
    pub text_decoration_line_through: bool,

    /// Inherited and declared CSS custom properties (`--*`).
    pub custom_properties: BTreeMap<String, String>,
}

impl Default for ComputedStyle {
    fn default() -> Self {
        Self {
            writing_mode: WritingMode::HorizontalTb,
            text_orientation: TextOrientation::Mixed,
            text_combine_upright: TextCombineUpright::None,
            text_emphasis: None,
            line_break: LineBreak::Auto,
            hanging_punctuation: HangingPunctuation::None,
            ruby_position: RubyPosition::Over,
            ruby_align: RubyAlign::SpaceAround,
            font_size_pt: 12.0,
            font_weight: 400,
            font_style: "normal".to_owned(),
            font_family: None,
            line_height: None,
            text_align: TextAlign::Start,
            text_align_last: TextAlignLast::Auto,
            text_indent: None,
            white_space: "normal".to_owned(),
            color: None,
            display: Display::Inline,
            inline_size: LengthPercentage::Auto,
            block_size: LengthPercentage::Auto,
            min_inline_size: None,
            max_inline_size: None,
            min_block_size: None,
            max_block_size: None,
            margin: LogicalEdges::uniform(LengthPercentage::Zero),
            padding: LogicalEdges::uniform(LengthPercentage::Zero),
            border_width: LogicalEdges::uniform(0.0),
            page: None,
            break_before: BreakValue::Auto,
            break_after: BreakValue::Auto,
            break_inside: BreakInside::Auto,
            box_decoration_break: BoxDecorationBreak::Slice,
            orphans: 2,
            widows: 2,
            float: FloatValue::None,
            string_set: Vec::new(),
            counter_reset: Vec::new(),
            counter_increment: Vec::new(),
            content: ContentValue::Normal,
            column_count: None,
            column_gap_pt: None,
            column_rule: None,
            column_span: ColumnSpan::None,
            footnote_display: FootnoteDisplay::Block,
            footnote_policy: FootnotePolicy::Auto,
            flex_direction: FlexDirectionStyle::Row,
            flex_wrap: FlexWrapStyle::NoWrap,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            row_gap_pt: None,
            grid_template_columns: None,
            align_items: AlignItemsStyle::Stretch,
            justify_content: JustifyContentStyle::Start,
            background_color: None,
            border_color: None,
            border_inline_start_color: None,
            border_radius_pt: 0.0,
            letter_spacing_pt: 0.0,
            text_decoration_underline: false,
            text_decoration_line_through: false,
            custom_properties: BTreeMap::new(),
        }
    }
}

impl ComputedStyle {
    fn inherit_from(parent: &Self) -> Self {
        Self {
            writing_mode: parent.writing_mode,
            text_orientation: parent.text_orientation,
            text_combine_upright: parent.text_combine_upright,
            text_emphasis: parent.text_emphasis.clone(),
            line_break: parent.line_break,
            hanging_punctuation: parent.hanging_punctuation,
            ruby_position: parent.ruby_position,
            ruby_align: parent.ruby_align,
            font_size_pt: parent.font_size_pt,
            font_weight: parent.font_weight,
            font_style: parent.font_style.clone(),
            font_family: parent.font_family.clone(),
            line_height: parent.line_height.clone(),
            text_align: parent.text_align,
            text_align_last: parent.text_align_last,
            text_indent: parent.text_indent,
            white_space: parent.white_space.clone(),
            color: parent.color.clone(),
            letter_spacing_pt: parent.letter_spacing_pt,
            text_decoration_underline: parent.text_decoration_underline,
            text_decoration_line_through: parent.text_decoration_line_through,
            orphans: parent.orphans,
            widows: parent.widows,
            custom_properties: parent.custom_properties.clone(),
            ..Self::default()
        }
    }
}

/// Resolved pseudo-element styles attached to a DOM element.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PseudoStyles {
    /// `::before`
    pub before: Option<ComputedStyle>,
    /// `::after`
    pub after: Option<ComputedStyle>,
    /// `::footnote-call`
    pub footnote_call: Option<ComputedStyle>,
    /// `::footnote-marker`
    pub footnote_marker: Option<ComputedStyle>,
}

/// Computed styles for every node in a [`Dom`] arena.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StyledTree {
    /// Computed style per [`NodeId`] (indexed by `id.0`).
    pub styles: Vec<ComputedStyle>,
    /// Optional pseudo-element styles per [`NodeId`].
    pub pseudos: Vec<PseudoStyles>,
}

impl StyledTree {
    /// Look up the computed style for `id`.
    pub fn style(&self, id: NodeId) -> &ComputedStyle {
        &self.styles[id.0]
    }

    /// Look up pseudo-element styles for `id`.
    pub fn pseudo(&self, id: NodeId) -> &PseudoStyles {
        &self.pseudos[id.0]
    }
}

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
p { margin: 0.8em 0; }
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

#[derive(Clone, Copy)]
struct DeclPriority {
    important_origin: u8,
    layer_rank: usize,
    specificity: Specificity,
    source_order: usize,
}

impl DeclPriority {
    fn key(self) -> (u8, usize, Specificity, usize) {
        (
            self.important_origin,
            self.layer_rank,
            self.specificity,
            self.source_order,
        )
    }
}

struct MatchedDecl<'a> {
    decl: &'a RawDeclaration,
    priority: DeclPriority,
}

/// Run CSS cascade and logical-axis normalization over `dom` using UA + author `stylesheet`.
pub fn compute_styles(dom: &Dom, author: &Stylesheet) -> StyledTree {
    let ua = ua_print_stylesheet();
    let count = dom.nodes.len();
    let mut styles = vec![ComputedStyle::default(); count];
    let mut pseudos = vec![PseudoStyles::default(); count];

    if let Some(html_id) = dom.document_element() {
        let base = ComputedStyle::default();
        compute_subtree(
            dom,
            html_id,
            &base,
            12.0,
            &ua,
            author,
            &mut styles,
            &mut pseudos,
        );
    }

    StyledTree { styles, pseudos }
}

fn layer_rank(sheet: &Stylesheet, layer: Option<&str>, important: bool) -> usize {
    let max_layers = sheet.layer_order.len();
    let base_rank = match layer {
        Some(name) => sheet
            .layer_order
            .iter()
            .position(|l| l == name)
            .unwrap_or(max_layers),
        None => max_layers + 1,
    };
    if important {
        // Important layered declarations invert layer priority relative to normal order.
        (max_layers + 2).saturating_sub(base_rank)
    } else {
        base_rank
    }
}

#[allow(clippy::too_many_arguments)]
fn compute_subtree(
    dom: &Dom,
    node_id: NodeId,
    parent_style: &ComputedStyle,
    root_font_size_pt: f32,
    ua: &Stylesheet,
    author: &Stylesheet,
    styles: &mut [ComputedStyle],
    pseudos: &mut [PseudoStyles],
) {
    if dom.element(node_id).is_none() {
        return;
    }
    let is_root = dom.document_element() == Some(node_id);

    let style = resolve_element_style(
        dom,
        node_id,
        parent_style,
        root_font_size_pt,
        ua,
        author,
        None,
    );
    let next_root_fs = if is_root {
        style.font_size_pt
    } else {
        root_font_size_pt
    };

    let pseudo_set = PseudoStyles {
        before: resolve_pseudo_if_matched(
            dom,
            node_id,
            &style,
            next_root_fs,
            ua,
            author,
            PseudoElement::Before,
        ),
        after: resolve_pseudo_if_matched(
            dom,
            node_id,
            &style,
            next_root_fs,
            ua,
            author,
            PseudoElement::After,
        ),
        footnote_call: resolve_pseudo_if_matched(
            dom,
            node_id,
            &style,
            next_root_fs,
            ua,
            author,
            PseudoElement::FootnoteCall,
        ),
        footnote_marker: resolve_pseudo_if_matched(
            dom,
            node_id,
            &style,
            next_root_fs,
            ua,
            author,
            PseudoElement::FootnoteMarker,
        ),
    };

    styles[node_id.0] = style.clone();
    pseudos[node_id.0] = pseudo_set;

    for &child in &dom.node(node_id).children {
        compute_subtree(
            dom,
            child,
            &style,
            next_root_fs,
            ua,
            author,
            styles,
            pseudos,
        );
    }
}

fn collect_matching_decls<'a>(
    dom: &Dom,
    node_id: NodeId,
    ua: &'a Stylesheet,
    author: &'a Stylesheet,
    inline_decls: &'a [RawDeclaration],
    pseudo: Option<PseudoElement>,
) -> Vec<MatchedDecl<'a>> {
    let mut matched = Vec::new();

    for rule in &ua.style_rules {
        for sel in &rule.selectors.0 {
            if sel.pseudo_element == pseudo && matches_selector(dom, node_id, sel) {
                for decl in &rule.declarations {
                    matched.push(MatchedDecl {
                        decl,
                        priority: DeclPriority {
                            important_origin: if decl.important { 3 } else { 0 },
                            layer_rank: 0,
                            specificity: sel.specificity,
                            source_order: rule.source_order,
                        },
                    });
                }
            }
        }
    }

    for rule in &author.style_rules {
        for sel in &rule.selectors.0 {
            if sel.pseudo_element == pseudo && matches_selector(dom, node_id, sel) {
                for decl in &rule.declarations {
                    matched.push(MatchedDecl {
                        decl,
                        priority: DeclPriority {
                            important_origin: if decl.important { 2 } else { 1 },
                            layer_rank: layer_rank(author, rule.layer.as_deref(), decl.important),
                            specificity: sel.specificity,
                            source_order: rule.source_order,
                        },
                    });
                }
            }
        }
    }

    if pseudo.is_none() {
        for (idx, decl) in inline_decls.iter().enumerate() {
            matched.push(MatchedDecl {
                decl,
                priority: DeclPriority {
                    important_origin: if decl.important { 2 } else { 1 },
                    layer_rank: author.layer_order.len() + 3,
                    specificity: Specificity(u16::MAX, 0, 0),
                    source_order: author.style_rules.len() + idx,
                },
            });
        }
    }

    matched.sort_by_key(|m| m.priority.key());
    matched
}

fn resolve_pseudo_if_matched(
    dom: &Dom,
    node_id: NodeId,
    parent_style: &ComputedStyle,
    root_font_size_pt: f32,
    ua: &Stylesheet,
    author: &Stylesheet,
    pseudo: PseudoElement,
) -> Option<ComputedStyle> {
    let matched = collect_matching_decls(dom, node_id, ua, author, &[], Some(pseudo));
    if matched.is_empty() {
        return None;
    }
    Some(apply_matched_decls(
        parent_style,
        root_font_size_pt,
        &matched,
    ))
}

fn resolve_element_style(
    dom: &Dom,
    node_id: NodeId,
    parent_style: &ComputedStyle,
    root_font_size_pt: f32,
    ua: &Stylesheet,
    author: &Stylesheet,
    pseudo: Option<PseudoElement>,
) -> ComputedStyle {
    let inline_decls = if pseudo.is_none() {
        dom.attr(node_id, "style")
            .map(parse_inline_style)
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let matched = collect_matching_decls(dom, node_id, ua, author, &inline_decls, pseudo);
    apply_matched_decls(parent_style, root_font_size_pt, &matched)
}

fn apply_matched_decls(
    parent_style: &ComputedStyle,
    root_font_size_pt: f32,
    matched: &[MatchedDecl<'_>],
) -> ComputedStyle {
    let mut style = ComputedStyle::inherit_from(parent_style);
    let mut winners: BTreeMap<&str, &str> = BTreeMap::new();

    // Collapse to winning declaration per property name in ascending cascade priority order.
    for m in matched {
        if m.decl.name.starts_with("--") {
            style
                .custom_properties
                .insert(m.decl.name.clone(), m.decl.value.clone());
        } else {
            winners.insert(m.decl.name.as_str(), m.decl.value.as_str());
        }
    }

    // Pass 1: resolve font-size and writing-mode before dependent/physical-to-logical mappings.
    if let Some(&raw_fs) = winners.get("font-size") {
        let resolved = resolve_vars(raw_fs, &style.custom_properties);
        if let Some(pt) =
            resolve_font_size_pt(&resolved, parent_style.font_size_pt, root_font_size_pt)
        {
            style.font_size_pt = pt;
        }
    }
    if let Some(&raw_wm) = winners.get("writing-mode") {
        let resolved = resolve_vars(raw_wm, &style.custom_properties);
        style.writing_mode = parse_writing_mode(&resolved, style.writing_mode);
    }

    let wm = style.writing_mode;
    let fs = style.font_size_pt;

    // Pass 2: apply all remaining declarations in deterministic BTreeMap key order,
    // except apply shorthands before longhands by checking shorthands first.
    let mut deferred_longhands: Vec<(&str, &str)> = Vec::new();
    for (&name, &raw_val) in &winners {
        if matches!(name, "font-size" | "writing-mode") {
            continue;
        }
        if is_shorthand(name) {
            let val = resolve_vars(raw_val, &style.custom_properties);
            apply_property(&mut style, name, &val, wm, fs, root_font_size_pt);
        } else {
            deferred_longhands.push((name, raw_val));
        }
    }
    for (name, raw_val) in deferred_longhands {
        let val = resolve_vars(raw_val, &style.custom_properties);
        apply_property(&mut style, name, &val, wm, fs, root_font_size_pt);
    }

    style
}

fn is_shorthand(name: &str) -> bool {
    matches!(
        name,
        "margin"
            | "padding"
            | "margin-block"
            | "margin-inline"
            | "padding-block"
            | "padding-inline"
            | "border"
            | "border-width"
            | "border-color"
            | "border-top"
            | "border-right"
            | "border-bottom"
            | "border-left"
            | "border-block-start"
            | "border-block-end"
            | "border-inline-start"
            | "border-inline-end"
            | "text-emphasis"
            | "-webkit-text-emphasis"
            | "gap"
            | "flex"
    )
}

fn resolve_font_size_pt(raw: &str, parent_pt: f32, root_pt: f32) -> Option<f32> {
    let t = raw.trim().to_ascii_lowercase();
    match t.as_str() {
        "xx-small" => Some(7.0),
        "x-small" => Some(8.0),
        "small" => Some(10.0),
        "medium" => Some(12.0),
        "large" => Some(14.0),
        "x-large" => Some(18.0),
        "xx-large" => Some(24.0),
        "smaller" => Some(parent_pt * 0.833),
        "larger" => Some(parent_pt * 1.2),
        _ if t.starts_with("calc(") => eval_calc_pt(&t, parent_pt, root_pt),
        _ => parse_length_percentage(&t)?.to_pt(parent_pt, root_pt, Some(parent_pt)),
    }
}

fn parse_writing_mode(raw: &str, fallback: WritingMode) -> WritingMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "horizontal-tb" => WritingMode::HorizontalTb,
        "vertical-rl" => WritingMode::VerticalRl,
        "vertical-lr" => WritingMode::VerticalLr,
        _ => fallback,
    }
}

fn map_physical_edges_to_logical<T: Copy>(
    wm: WritingMode,
    phys: PhysicalEdges<T>,
) -> LogicalEdges<T> {
    match wm {
        WritingMode::HorizontalTb => LogicalEdges {
            block_start: phys.top,
            block_end: phys.bottom,
            inline_start: phys.left,
            inline_end: phys.right,
        },
        WritingMode::VerticalRl => LogicalEdges {
            block_start: phys.right,
            block_end: phys.left,
            inline_start: phys.top,
            inline_end: phys.bottom,
        },
        WritingMode::VerticalLr => LogicalEdges {
            block_start: phys.left,
            block_end: phys.right,
            inline_start: phys.top,
            inline_end: phys.bottom,
        },
    }
}

fn set_physical_edge<T: Copy>(wm: WritingMode, edges: &mut LogicalEdges<T>, side: &str, val: T) {
    match (wm, side) {
        (WritingMode::HorizontalTb, "top")
        | (WritingMode::VerticalRl, "right")
        | (WritingMode::VerticalLr, "left") => edges.block_start = val,
        (WritingMode::HorizontalTb, "bottom")
        | (WritingMode::VerticalRl, "left")
        | (WritingMode::VerticalLr, "right") => edges.block_end = val,
        (WritingMode::HorizontalTb, "left")
        | (WritingMode::VerticalRl | WritingMode::VerticalLr, "top") => edges.inline_start = val,
        (WritingMode::HorizontalTb, "right")
        | (WritingMode::VerticalRl | WritingMode::VerticalLr, "bottom") => edges.inline_end = val,
        _ => {}
    }
}

fn parse_border_width_pt(raw: &str, fs: f32, root_fs: f32) -> Option<f32> {
    for tok in raw.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        match lower.as_str() {
            "none" | "hidden" => return Some(0.0),
            "thin" => return Some(0.75),
            "medium" => return Some(1.5),
            "thick" => return Some(2.25),
            _ => {
                if let Some(pt) =
                    parse_length_percentage(&lower).and_then(|l| l.to_pt(fs, root_fs, None))
                {
                    return Some(pt);
                }
            }
        }
    }
    None
}

fn parse_break_value(raw: &str) -> BreakValue {
    match raw.trim().to_ascii_lowercase().as_str() {
        "page" | "always" => BreakValue::Page,
        "right" | "recto" => BreakValue::Right,
        "left" | "verso" => BreakValue::Left,
        "column" => BreakValue::Column,
        "avoid" | "avoid-page" | "avoid-column" => BreakValue::Avoid,
        _ => BreakValue::Auto,
    }
}

fn apply_property(
    style: &mut ComputedStyle,
    name: &str,
    val: &str,
    wm: WritingMode,
    fs: f32,
    root_fs: f32,
) {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return;
    }
    match name {
        "display" => {
            style.display = match trimmed.to_ascii_lowercase().as_str() {
                "block" => Display::Block,
                "inline" => Display::Inline,
                "inline-block" => Display::InlineBlock,
                "list-item" => Display::ListItem,
                "table" => Display::Table,
                "table-header-group" => Display::TableHeaderGroup,
                "table-row-group" => Display::TableRowGroup,
                "table-footer-group" => Display::TableFooterGroup,
                "table-row" => Display::TableRow,
                "table-cell" => Display::TableCell,
                "table-caption" => Display::TableCaption,
                "flex" | "inline-flex" => Display::Flex,
                "grid" | "inline-grid" => Display::Grid,
                "ruby" => Display::Ruby,
                "ruby-base" => Display::RubyBase,
                "ruby-text" => Display::RubyText,
                "none" => Display::None,
                _ => style.display,
            };
        }
        "text-orientation" => {
            style.text_orientation = match trimmed.to_ascii_lowercase().as_str() {
                "upright" => TextOrientation::Upright,
                "sideways" => TextOrientation::Sideways,
                _ => TextOrientation::Mixed,
            };
        }
        "text-combine-upright" => {
            style.text_combine_upright = match trimmed.to_ascii_lowercase().as_str() {
                "all" => TextCombineUpright::All,
                _ => TextCombineUpright::None,
            };
        }
        "text-emphasis" | "-webkit-text-emphasis" => {
            style.text_emphasis = Some(trimmed.to_owned());
        }
        "line-break" => {
            style.line_break = match trimmed.to_ascii_lowercase().as_str() {
                "loose" => LineBreak::Loose,
                "normal" => LineBreak::Normal,
                "strict" => LineBreak::Strict,
                "anywhere" => LineBreak::Anywhere,
                _ => LineBreak::Auto,
            };
        }
        "hanging-punctuation" => {
            style.hanging_punctuation = match trimmed.to_ascii_lowercase().as_str() {
                "allow-end" => HangingPunctuation::AllowEnd,
                "first" => HangingPunctuation::First,
                "last" => HangingPunctuation::Last,
                "force-end" => HangingPunctuation::ForceEnd,
                _ => HangingPunctuation::None,
            };
        }
        "ruby-position" => {
            style.ruby_position = match trimmed.to_ascii_lowercase().as_str() {
                "under" => RubyPosition::Under,
                _ => RubyPosition::Over,
            };
        }
        "ruby-align" => {
            style.ruby_align = match trimmed.to_ascii_lowercase().as_str() {
                "start" => RubyAlign::Start,
                "center" => RubyAlign::Center,
                "space-between" => RubyAlign::SpaceBetween,
                _ => RubyAlign::SpaceAround,
            };
        }
        "font-weight" => {
            let lower = trimmed.to_ascii_lowercase();
            style.font_weight = match lower.as_str() {
                "normal" => 400,
                "bold" => 700,
                _ => lower.parse::<u16>().unwrap_or(style.font_weight),
            };
        }
        "font-style" => style.font_style = trimmed.to_ascii_lowercase(),
        "font-family" => style.font_family = Some(trimmed.to_owned()),
        "line-height" => style.line_height = Some(trimmed.to_owned()),
        "text-align" => {
            style.text_align = match trimmed.to_ascii_lowercase().as_str() {
                "start" => TextAlign::Start,
                "end" => TextAlign::End,
                "left" => TextAlign::Left,
                "right" => TextAlign::Right,
                "center" => TextAlign::Center,
                "justify" => TextAlign::Justify,
                _ => style.text_align,
            };
        }
        "text-align-last" => {
            style.text_align_last = match trimmed.to_ascii_lowercase().as_str() {
                "start" => TextAlignLast::Start,
                "end" => TextAlignLast::End,
                "left" => TextAlignLast::Left,
                "right" => TextAlignLast::Right,
                "center" => TextAlignLast::Center,
                "justify" => TextAlignLast::Justify,
                _ => TextAlignLast::Auto,
            };
        }
        "text-decoration" | "text-decoration-line" => {
            let mut underline = false;
            let mut line_through = false;
            let mut reset = false;
            for tok in trimmed.split_ascii_whitespace() {
                match tok.to_ascii_lowercase().as_str() {
                    "none" => {
                        reset = true;
                        underline = false;
                        line_through = false;
                    }
                    "underline" => underline = true,
                    "line-through" => line_through = true,
                    _ => {}
                }
            }
            if reset {
                style.text_decoration_underline = false;
                style.text_decoration_line_through = false;
            } else {
                if underline {
                    style.text_decoration_underline = true;
                }
                if line_through {
                    style.text_decoration_line_through = true;
                }
            }
        }
        "text-indent" => style.text_indent = parse_length_percentage(trimmed),
        "letter-spacing" => {
            if trimmed.eq_ignore_ascii_case("normal") {
                style.letter_spacing_pt = 0.0;
            } else if let Some(pt) =
                parse_length_percentage(trimmed).and_then(|l| l.to_pt(fs, root_fs, None))
            {
                style.letter_spacing_pt = pt.clamp(-fs * 0.25, fs * 2.0);
            }
        }
        "white-space" => style.white_space = trimmed.to_ascii_lowercase(),
        "color" => style.color = Some(trimmed.to_owned()),

        // Logical & physical sizing normalized to logical axes using resolved `wm`
        "inline-size" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.inline_size = v;
            }
        }
        "block-size" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.block_size = v;
            }
        }
        "width" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.block_size = v;
                } else {
                    style.inline_size = v;
                }
            }
        }
        "height" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.inline_size = v;
                } else {
                    style.block_size = v;
                }
            }
        }
        "min-inline-size" => style.min_inline_size = parse_length_percentage(trimmed),
        "max-inline-size" => style.max_inline_size = parse_length_percentage(trimmed),
        "min-block-size" => style.min_block_size = parse_length_percentage(trimmed),
        "max-block-size" => style.max_block_size = parse_length_percentage(trimmed),
        "min-width" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.min_block_size = Some(v);
                } else {
                    style.min_inline_size = Some(v);
                }
            }
        }
        "max-width" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.max_block_size = Some(v);
                } else {
                    style.max_inline_size = Some(v);
                }
            }
        }
        "min-height" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.min_inline_size = Some(v);
                } else {
                    style.min_block_size = Some(v);
                }
            }
        }
        "max-height" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                if wm.is_vertical() {
                    style.max_inline_size = Some(v);
                } else {
                    style.max_block_size = Some(v);
                }
            }
        }

        // Logical & physical margins
        "margin" => {
            if let Some([t, r, b, l]) = parse_box_shorthand_4(trimmed) {
                style.margin = map_physical_edges_to_logical(
                    wm,
                    PhysicalEdges {
                        top: t,
                        right: r,
                        bottom: b,
                        left: l,
                    },
                );
            }
        }
        "margin-block" => {
            if let Some([s, e]) = parse_box_shorthand_2(trimmed) {
                style.margin.block_start = s;
                style.margin.block_end = e;
            }
        }
        "margin-inline" => {
            if let Some([s, e]) = parse_box_shorthand_2(trimmed) {
                style.margin.inline_start = s;
                style.margin.inline_end = e;
            }
        }
        "margin-block-start" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.margin.block_start = v;
            }
        }
        "margin-block-end" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.margin.block_end = v;
            }
        }
        "margin-inline-start" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.margin.inline_start = v;
            }
        }
        "margin-inline-end" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.margin.inline_end = v;
            }
        }
        "margin-top" | "margin-right" | "margin-bottom" | "margin-left" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                set_physical_edge(wm, &mut style.margin, &name["margin-".len()..], v);
            }
        }

        // Logical & physical padding
        "padding" => {
            if let Some([t, r, b, l]) = parse_box_shorthand_4(trimmed) {
                style.padding = map_physical_edges_to_logical(
                    wm,
                    PhysicalEdges {
                        top: t,
                        right: r,
                        bottom: b,
                        left: l,
                    },
                );
            }
        }
        "padding-block" => {
            if let Some([s, e]) = parse_box_shorthand_2(trimmed) {
                style.padding.block_start = s;
                style.padding.block_end = e;
            }
        }
        "padding-inline" => {
            if let Some([s, e]) = parse_box_shorthand_2(trimmed) {
                style.padding.inline_start = s;
                style.padding.inline_end = e;
            }
        }
        "padding-block-start" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.padding.block_start = v;
            }
        }
        "padding-block-end" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.padding.block_end = v;
            }
        }
        "padding-inline-start" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.padding.inline_start = v;
            }
        }
        "padding-inline-end" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                style.padding.inline_end = v;
            }
        }
        "padding-top" | "padding-right" | "padding-bottom" | "padding-left" => {
            if let Some(v) = parse_length_percentage(trimmed) {
                set_physical_edge(wm, &mut style.padding, &name["padding-".len()..], v);
            }
        }

        // Border widths, radius, and colors
        "border" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width = LogicalEdges::uniform(pt);
            }
            if let Some(col) = extract_color_token(trimmed) {
                style.border_color = Some(col);
            }
        }
        "border-radius" => {
            if let Some(first) = trimmed.split_ascii_whitespace().next()
                && let Some(pt) =
                    parse_length_percentage(first).and_then(|l| l.to_pt(fs, root_fs, None))
            {
                style.border_radius_pt = pt.max(0.0);
            }
        }
        "border-color" => {
            style.border_color = Some(trimmed.to_owned());
        }
        "border-inline-start-color" => {
            let col = trimmed.to_owned();
            if style.border_color.is_none() {
                style.border_color = Some(col.clone());
            }
            style.border_inline_start_color = Some(col);
        }
        "border-left-color" => {
            let col = trimmed.to_owned();
            if !wm.is_vertical() {
                if style.border_color.is_none() {
                    style.border_color = Some(col.clone());
                }
                style.border_inline_start_color = Some(col);
            } else {
                style.border_color = Some(col);
            }
        }
        "border-top-color" => {
            let col = trimmed.to_owned();
            if wm.is_vertical() {
                if style.border_color.is_none() {
                    style.border_color = Some(col.clone());
                }
                style.border_inline_start_color = Some(col);
            } else {
                style.border_color = Some(col);
            }
        }
        "border-right-color"
        | "border-bottom-color"
        | "border-block-start-color"
        | "border-block-end-color"
        | "border-inline-end-color" => {
            style.border_color = Some(trimmed.to_owned());
        }
        "background-color" => {
            let lower = trimmed.to_ascii_lowercase();
            style.background_color =
                (!matches!(lower.as_str(), "none" | "transparent")).then(|| trimmed.to_owned());
        }
        "background" => {
            let lower = trimmed.to_ascii_lowercase();
            if matches!(lower.as_str(), "none" | "transparent") {
                style.background_color = None;
            } else if let Some(col) = extract_color_token(trimmed) {
                style.background_color = Some(col);
            }
        }
        "border-width" => {
            if let Some([t, r, b, l]) = parse_box_shorthand_4(trimmed) {
                style.border_width = map_physical_edges_to_logical(
                    wm,
                    PhysicalEdges {
                        top: t.to_pt(fs, root_fs, None).unwrap_or(0.0),
                        right: r.to_pt(fs, root_fs, None).unwrap_or(0.0),
                        bottom: b.to_pt(fs, root_fs, None).unwrap_or(0.0),
                        left: l.to_pt(fs, root_fs, None).unwrap_or(0.0),
                    },
                );
            }
        }
        "border-block-start" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width.block_start = pt;
            }
            if let Some(col) = extract_color_token(trimmed) {
                style.border_color = Some(col);
            }
        }
        "border-block-end" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width.block_end = pt;
            }
            if let Some(col) = extract_color_token(trimmed) {
                style.border_color = Some(col);
            }
        }
        "border-inline-start" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width.inline_start = pt;
            }
            if let Some(col) = extract_color_token(trimmed) {
                if style.border_color.is_none() {
                    style.border_color = Some(col.clone());
                }
                style.border_inline_start_color = Some(col);
            }
        }
        "border-inline-end" => {
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                style.border_width.inline_end = pt;
            }
            if let Some(col) = extract_color_token(trimmed) {
                style.border_color = Some(col);
            }
        }
        "border-top" | "border-right" | "border-bottom" | "border-left" => {
            let side = &name["border-".len()..];
            if let Some(pt) = parse_border_width_pt(trimmed, fs, root_fs) {
                set_physical_edge(wm, &mut style.border_width, side, pt);
            }
            if let Some(col) = extract_color_token(trimmed) {
                let is_inline_start =
                    (!wm.is_vertical() && side == "left") || (wm.is_vertical() && side == "top");
                if is_inline_start {
                    if style.border_color.is_none() {
                        style.border_color = Some(col.clone());
                    }
                    style.border_inline_start_color = Some(col);
                } else {
                    style.border_color = Some(col);
                }
            }
        }

        // Fragmentation, Paged Media, GCPM, multi-column
        "page" => {
            let p = trimmed.to_ascii_lowercase();
            style.page = (p != "auto" && !p.is_empty()).then_some(trimmed.to_owned());
        }
        "break-before" | "page-break-before" => style.break_before = parse_break_value(trimmed),
        "break-after" | "page-break-after" => style.break_after = parse_break_value(trimmed),
        "break-inside" | "page-break-inside" => {
            style.break_inside = match trimmed.to_ascii_lowercase().as_str() {
                "avoid" | "avoid-page" | "avoid-column" => BreakInside::Avoid,
                _ => BreakInside::Auto,
            };
        }
        "box-decoration-break" | "-webkit-box-decoration-break" => {
            style.box_decoration_break = match trimmed.to_ascii_lowercase().as_str() {
                "clone" => BoxDecorationBreak::Clone,
                _ => BoxDecorationBreak::Slice,
            };
        }
        "orphans" => {
            if let Ok(n) = trimmed.parse::<u16>() {
                style.orphans = n.max(1);
            }
        }
        "widows" => {
            if let Ok(n) = trimmed.parse::<u16>() {
                style.widows = n.max(1);
            }
        }
        "float" => {
            style.float = match trimmed.to_ascii_lowercase().as_str() {
                "left" => FloatValue::Left,
                "right" => FloatValue::Right,
                "top" => FloatValue::Top,
                "bottom" => FloatValue::Bottom,
                "footnote" => FloatValue::Footnote,
                "block-start" => FloatValue::BlockStart,
                "block-end" => FloatValue::BlockEnd,
                "inline-start" => FloatValue::InlineStart,
                "inline-end" => FloatValue::InlineEnd,
                _ => FloatValue::None,
            };
        }
        "string-set" => style.string_set = parse_string_set(trimmed),
        "counter-reset" => style.counter_reset = parse_counter_ops(trimmed, 0),
        "counter-increment" => style.counter_increment = parse_counter_ops(trimmed, 1),
        "content" => style.content = parse_content_value(trimmed),
        "column-count" => {
            let lower = trimmed.to_ascii_lowercase();
            style.column_count = if lower == "auto" {
                None
            } else {
                lower.parse::<u8>().ok().filter(|&n| n >= 1)
            };
        }
        "column-gap" => {
            style.column_gap_pt =
                parse_length_percentage(trimmed).and_then(|l| l.to_pt(fs, root_fs, None));
        }
        "column-rule" => {
            style.column_rule = (!trimmed.eq_ignore_ascii_case("none")).then(|| trimmed.to_owned());
        }
        "column-span" => {
            style.column_span = match trimmed.to_ascii_lowercase().as_str() {
                "all" => ColumnSpan::All,
                _ => ColumnSpan::None,
            };
        }
        "footnote-display" => {
            style.footnote_display = match trimmed.to_ascii_lowercase().as_str() {
                "inline" => FootnoteDisplay::Inline,
                "compact" => FootnoteDisplay::Compact,
                _ => FootnoteDisplay::Block,
            };
        }
        "footnote-policy" => {
            style.footnote_policy = match trimmed.to_ascii_lowercase().as_str() {
                "line" => FootnotePolicy::Line,
                "block" => FootnotePolicy::Block,
                _ => FootnotePolicy::Auto,
            };
        }
        "flex-direction" => {
            style.flex_direction = match trimmed.to_ascii_lowercase().as_str() {
                "row-reverse" => FlexDirectionStyle::RowReverse,
                "column" => FlexDirectionStyle::Column,
                "column-reverse" => FlexDirectionStyle::ColumnReverse,
                _ => FlexDirectionStyle::Row,
            };
        }
        "flex-wrap" => {
            style.flex_wrap = match trimmed.to_ascii_lowercase().as_str() {
                "wrap" => FlexWrapStyle::Wrap,
                "wrap-reverse" => FlexWrapStyle::WrapReverse,
                _ => FlexWrapStyle::NoWrap,
            };
        }
        "flex-grow" => {
            if let Ok(n) = trimmed.parse::<f32>()
                && n >= 0.0
            {
                style.flex_grow = n;
            }
        }
        "flex-shrink" => {
            if let Ok(n) = trimmed.parse::<f32>()
                && n >= 0.0
            {
                style.flex_shrink = n;
            }
        }
        "flex" => {
            let lower = trimmed.to_ascii_lowercase();
            match lower.as_str() {
                "none" => {
                    style.flex_grow = 0.0;
                    style.flex_shrink = 0.0;
                }
                "auto" => {
                    style.flex_grow = 1.0;
                    style.flex_shrink = 1.0;
                }
                _ => {
                    let nums: Vec<f32> = lower
                        .split_whitespace()
                        .filter_map(|t| t.parse::<f32>().ok())
                        .collect();
                    if let Some(&g) = nums.first()
                        && g >= 0.0
                    {
                        style.flex_grow = g;
                        style.flex_shrink = nums.get(1).copied().unwrap_or(1.0).max(0.0);
                    }
                }
            }
        }
        "gap" => {
            if let Some([row_g, col_g]) = parse_box_shorthand_2(trimmed) {
                style.row_gap_pt = row_g.to_pt(fs, root_fs, None);
                style.column_gap_pt = col_g.to_pt(fs, root_fs, None);
            }
        }
        "row-gap" => {
            style.row_gap_pt =
                parse_length_percentage(trimmed).and_then(|l| l.to_pt(fs, root_fs, None));
        }
        "grid-template-columns" => {
            let lower = trimmed.to_ascii_lowercase();
            style.grid_template_columns = (lower != "none").then(|| trimmed.to_owned());
        }
        "align-items" => {
            style.align_items = match trimmed.to_ascii_lowercase().as_str() {
                "start" | "flex-start" => AlignItemsStyle::Start,
                "end" | "flex-end" => AlignItemsStyle::End,
                "center" => AlignItemsStyle::Center,
                _ => AlignItemsStyle::Stretch,
            };
        }
        "justify-content" => {
            style.justify_content = match trimmed.to_ascii_lowercase().as_str() {
                "end" | "flex-end" => JustifyContentStyle::End,
                "center" => JustifyContentStyle::Center,
                "space-between" => JustifyContentStyle::SpaceBetween,
                "space-around" => JustifyContentStyle::SpaceAround,
                "space-evenly" => JustifyContentStyle::SpaceEvenly,
                _ => JustifyContentStyle::Start,
            };
        }
        // Screen-only and currently unmodeled properties are safely ignored per spec.
        _ => {}
    }
}

fn extract_color_token(raw: &str) -> Option<String> {
    for tok in raw.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        if lower.starts_with('#')
            || lower.starts_with("rgb(")
            || lower.starts_with("rgba(")
            || matches!(
                lower.as_str(),
                "black" | "white" | "red" | "gray" | "grey" | "blue" | "green"
            )
        {
            return Some(tok.to_owned());
        }
    }
    None
}

/// Resolved `@footnote` area geometry and separator rule for a page master.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedFootnoteArea {
    /// Space above the footnote area separator rule in points (`pt`).
    pub margin_top_pt: f32,
    /// Space between the separator rule and the first footnote line in points (`pt`).
    pub padding_top_pt: f32,
    /// Separator rule stroke width in points (`pt`).
    pub border_top_width_pt: f32,
    /// Optional separator rule color literal.
    pub border_top_color: Option<String>,
    /// Optional maximum block height of the footnote area in points (`pt`).
    pub max_height_pt: Option<f32>,
}

impl Default for ResolvedFootnoteArea {
    fn default() -> Self {
        Self {
            margin_top_pt: 8.0,
            padding_top_pt: 4.0,
            border_top_width_pt: 0.5,
            border_top_color: Some("#888888".to_owned()),
            max_height_pt: None,
        }
    }
}

/// Resolved margin box descriptor for a specific page master instance.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedMarginBox {
    /// Parsed `content` items for this margin box.
    pub content: ContentValue,
    /// Optional explicit font size in points (`pt`).
    pub font_size_pt: Option<f32>,
    /// Optional foreground color literal.
    pub color: Option<String>,
}

/// Commercial print registration and trim marks configured by `@page { marks: ... }`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct PageMarks {
    /// Draw corner trim/crop marks (`crop`).
    pub crop: bool,
    /// Draw 4-edge registration crosshairs (`cross`).
    pub cross: bool,
}

impl PageMarks {
    /// Return whether any print marks are enabled.
    pub fn any(self) -> bool {
        self.crop || self.cross
    }
}

/// Concrete resolved `@page` master for a given `(page_name, page_number, is_blank, rtl)`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedPageMaster {
    /// Physical page size in points (`pt`).
    pub size: PageSize,
    /// Physical page margins in points (`pt`).
    pub margin_pt: PhysicalEdges<f32>,
    /// Commercial print bleed allowance outside the trim box in points (`pt`).
    pub bleed_pt: f32,
    /// Commercial print crop/registration mark flags.
    pub marks: PageMarks,
    /// Optional `@page` background image (e.g. Base64 SVG watermark URI).
    pub background_image: Option<String>,
    /// Active margin boxes keyed deterministically by [`MarginBoxType`].
    pub margin_boxes: BTreeMap<MarginBoxType, ResolvedMarginBox>,
    /// Resolved `@footnote` area declarations, if any rule declared one.
    pub footnote_area: Option<Vec<RawDeclaration>>,
}

impl ResolvedPageMaster {
    /// Parse `@footnote` area geometry and separator rule declarations with sensible defaults.
    pub fn resolved_footnote_area(&self) -> ResolvedFootnoteArea {
        let mut area = ResolvedFootnoteArea::default();
        let Some(ref decls) = self.footnote_area else {
            return area;
        };
        for decl in decls {
            let val = decl.value.trim();
            match decl.name.as_str() {
                "margin" => {
                    if let Some([t, _, _, _]) = parse_box_shorthand_4(val)
                        && let Some(pt) = t.to_pt(10.0, 12.0, None)
                    {
                        area.margin_top_pt = pt.max(0.0);
                    }
                }
                "margin-top" | "margin-block-start" => {
                    if let Some(pt) =
                        parse_length_percentage(val).and_then(|l| l.to_pt(10.0, 12.0, None))
                    {
                        area.margin_top_pt = pt.max(0.0);
                    }
                }
                "padding" => {
                    if let Some([t, _, _, _]) = parse_box_shorthand_4(val)
                        && let Some(pt) = t.to_pt(10.0, 12.0, None)
                    {
                        area.padding_top_pt = pt.max(0.0);
                    }
                }
                "padding-top" | "padding-block-start" => {
                    if let Some(pt) =
                        parse_length_percentage(val).and_then(|l| l.to_pt(10.0, 12.0, None))
                    {
                        area.padding_top_pt = pt.max(0.0);
                    }
                }
                "border-top" | "border-block-start" | "border" => {
                    if let Some(pt) = parse_border_width_pt(val, 10.0, 12.0) {
                        area.border_top_width_pt = pt.max(0.0);
                    }
                    if let Some(col) = extract_color_token(val) {
                        area.border_top_color = Some(col);
                    }
                }
                "border-top-width" => {
                    if let Some(pt) = parse_border_width_pt(val, 10.0, 12.0) {
                        area.border_top_width_pt = pt.max(0.0);
                    }
                }
                "border-top-color" => {
                    area.border_top_color = Some(val.to_owned());
                }
                "max-height" | "max-block-size" => {
                    area.max_height_pt =
                        parse_length_percentage(val).and_then(|l| l.to_pt(10.0, 12.0, None));
                }
                _ => {}
            }
        }
        area
    }
}

/// Collection of parsed `@page` rules supporting CSS Paged Media master resolution.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PageMasterSet {
    /// All `@page` rules in source order.
    pub rules: Vec<PageRule>,
}

impl PageMasterSet {
    /// Construct a [`PageMasterSet`] from a parsed [`Stylesheet`].
    pub fn from_stylesheet(sheet: &Stylesheet) -> Self {
        Self {
            rules: sheet.page_rules.clone(),
        }
    }

    /// Resolve the effective page master for the requested page instance.
    ///
    /// Under RTL progression (e.g. `vertical-rl`), odd pages are `:left` and even pages are `:right`.
    /// Under LTR progression, odd pages are `:right` and even pages are `:left`.
    pub fn resolve(
        &self,
        page_name: Option<&str>,
        page_number_1based: usize,
        is_blank: bool,
        rtl_progression: bool,
    ) -> ResolvedPageMaster {
        let is_first = page_number_1based == 1;
        let side = if rtl_progression {
            if page_number_1based % 2 == 1 {
                PagePseudo::Left
            } else {
                PagePseudo::Right
            }
        } else if page_number_1based % 2 == 1 {
            PagePseudo::Right
        } else {
            PagePseudo::Left
        };

        let mut matching: Vec<(usize, u8, u8, u8, &PageRule)> = self
            .rules
            .iter()
            .filter(|rule| {
                let name_ok = match (&rule.page_name, page_name) {
                    (None, _) => true,
                    (Some(rn), Some(pn)) => rn.eq_ignore_ascii_case(pn),
                    (Some(_), None) => false,
                };
                if !name_ok {
                    return false;
                }
                rule.pseudos.iter().all(|p| match p {
                    PagePseudo::First => is_first,
                    PagePseudo::Blank => is_blank,
                    PagePseudo::Left => side == PagePseudo::Left,
                    PagePseudo::Right => side == PagePseudo::Right,
                })
            })
            .map(|rule| {
                let has_name = u8::from(rule.page_name.is_some());
                let has_first_or_blank = u8::from(
                    rule.pseudos
                        .iter()
                        .any(|p| matches!(p, PagePseudo::First | PagePseudo::Blank)),
                );
                let has_side = u8::from(
                    rule.pseudos
                        .iter()
                        .any(|p| matches!(p, PagePseudo::Left | PagePseudo::Right)),
                );
                (
                    rule.source_order,
                    has_name,
                    has_first_or_blank,
                    has_side,
                    rule,
                )
            })
            .collect();

        matching.sort_by_key(|(order, has_name, has_fb, has_side, _)| {
            (*has_name, *has_fb, *has_side, *order)
        });

        let mut size = PageSize::A4;
        let default_v = 18.0 * 72.0 / 25.4;
        let default_h = 16.0 * 72.0 / 25.4;
        let mut margin_pt = PhysicalEdges {
            top: default_v,
            right: default_h,
            bottom: default_v,
            left: default_h,
        };
        let mut background_image = None;
        let mut bleed_pt = 0.0_f32;
        let mut bleed_auto = false;
        let mut marks = PageMarks::default();
        let mut margin_boxes: BTreeMap<MarginBoxType, ResolvedMarginBox> = BTreeMap::new();
        let mut footnote_area: Option<Vec<RawDeclaration>> = None;

        for (_, _, _, _, rule) in matching {
            for decl in &rule.declarations {
                match decl.name.as_str() {
                    "size" => {
                        if let Some(spec) = parse_page_size(&decl.value) {
                            match spec {
                                PageSizeSpec::Auto => {}
                                PageSizeSpec::OrientationOnly(o) => {
                                    size = size.with_orientation(o);
                                }
                                PageSizeSpec::Explicit {
                                    width_pt,
                                    height_pt,
                                } => {
                                    size = PageSize {
                                        width_pt,
                                        height_pt,
                                    };
                                }
                            }
                        }
                    }
                    "margin" => {
                        if let Some([t, r, b, l]) = parse_box_shorthand_4(&decl.value) {
                            margin_pt = PhysicalEdges {
                                top: t.to_pt(12.0, 12.0, None).unwrap_or(margin_pt.top),
                                right: r.to_pt(12.0, 12.0, None).unwrap_or(margin_pt.right),
                                bottom: b.to_pt(12.0, 12.0, None).unwrap_or(margin_pt.bottom),
                                left: l.to_pt(12.0, 12.0, None).unwrap_or(margin_pt.left),
                            };
                        }
                    }
                    "margin-top" => {
                        if let Some(pt) = parse_length_percentage(&decl.value)
                            .and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            margin_pt.top = pt;
                        }
                    }
                    "margin-right" => {
                        if let Some(pt) = parse_length_percentage(&decl.value)
                            .and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            margin_pt.right = pt;
                        }
                    }
                    "margin-bottom" => {
                        if let Some(pt) = parse_length_percentage(&decl.value)
                            .and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            margin_pt.bottom = pt;
                        }
                    }
                    "margin-left" => {
                        if let Some(pt) = parse_length_percentage(&decl.value)
                            .and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            margin_pt.left = pt;
                        }
                    }
                    "bleed" => {
                        let v = decl.value.trim();
                        if v.eq_ignore_ascii_case("auto") {
                            bleed_auto = true;
                        } else if let Some(pt) =
                            parse_length_percentage(v).and_then(|l| l.to_pt(12.0, 12.0, None))
                        {
                            bleed_auto = false;
                            bleed_pt = pt.max(0.0);
                        }
                    }
                    "marks" => {
                        let mut next = PageMarks::default();
                        for tok in decl.value.split_ascii_whitespace() {
                            match tok.to_ascii_lowercase().as_str() {
                                "none" => {
                                    next = PageMarks::default();
                                    break;
                                }
                                "crop" => next.crop = true,
                                "cross" => next.cross = true,
                                _ => {}
                            }
                        }
                        marks = next;
                    }
                    "background-image" => {
                        let v = decl.value.trim();
                        if v.eq_ignore_ascii_case("none") {
                            background_image = None;
                        } else {
                            background_image = Some(v.to_owned());
                        }
                    }
                    _ => {}
                }
            }

            for mb in &rule.margin_boxes {
                let entry = margin_boxes
                    .entry(mb.box_type)
                    .or_insert_with(|| ResolvedMarginBox {
                        content: ContentValue::None,
                        font_size_pt: None,
                        color: None,
                    });
                for decl in &mb.declarations {
                    match decl.name.as_str() {
                        "content" => entry.content = parse_content_value(&decl.value),
                        "font-size" => {
                            entry.font_size_pt = parse_length_percentage(&decl.value)
                                .and_then(|l| l.to_pt(12.0, 12.0, None));
                        }
                        "color" => entry.color = Some(decl.value.clone()),
                        _ => {}
                    }
                }
            }

            if let Some(ref fn_decls) = rule.footnote_area {
                footnote_area
                    .get_or_insert_with(Vec::new)
                    .extend(fn_decls.iter().cloned());
            }
        }

        if bleed_auto {
            bleed_pt = if marks.any() { 6.0 } else { 0.0 };
        }

        ResolvedPageMaster {
            size,
            margin_pt,
            bleed_pt,
            marks,
            background_image,
            margin_boxes,
            footnote_area,
        }
    }
}
