// SPDX-License-Identifier: MIT OR Apache-2.0

//! Style enums, logical/physical edge containers, [`ComputedStyle`], and [`StyledTree`].

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    css::values::{ContentValue, CounterOp, LengthPercentage, StringSetEntry},
    dom::NodeId,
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
    /// Combine maximal ASCII digit sequences up to the specified length.
    Digits(u8),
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

/// CSS `position` property value including GCPM `running(<ident>)`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub enum PositionValue {
    /// Normal flow (`static`).
    #[default]
    Static,
    /// Relative offset (`relative`).
    Relative,
    /// Out-of-flow absolute (`absolute`).
    Absolute,
    /// Out-of-flow fixed (`fixed`).
    Fixed,
    /// Sticky positioning (`sticky`).
    Sticky,
    /// GCPM running element removed from normal flow (`running(<ident>)`).
    Running(String),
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
    /// Preserve full-width punctuation in vertical paragraphs (text-spacing-trim: space-all).
    pub space_all: bool,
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
    /// Positioning mode (`position`), including GCPM `running(<ident>)`.
    pub position: PositionValue,
    /// Float / footnote placement.
    pub float: FloatValue,
    /// GCPM `string-set` captures.
    pub string_set: Vec<StringSetEntry>,
    /// CSS `counter-reset` operations.
    pub counter_reset: Vec<CounterOp>,
    /// CSS `counter-set` operations.
    pub counter_set: Vec<CounterOp>,
    /// CSS `counter-increment` operations.
    pub counter_increment: Vec<CounterOp>,
    /// Suppress default list marker (`list-style: none` / `list-style-type: none`).
    pub list_style_none: bool,
    /// Optional explicit `list-style-type` / `@counter-style` name.
    pub list_style_type: Option<String>,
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
            space_all: false,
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
            position: PositionValue::Static,
            float: FloatValue::None,
            string_set: Vec::new(),
            counter_reset: Vec::new(),
            counter_set: Vec::new(),
            counter_increment: Vec::new(),
            list_style_none: false,
            list_style_type: None,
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
    pub(super) fn inherit_from(parent: &Self) -> Self {
        Self {
            writing_mode: parent.writing_mode,
            text_orientation: parent.text_orientation,
            text_combine_upright: parent.text_combine_upright,
            text_emphasis: parent.text_emphasis.clone(),
            line_break: parent.line_break,
            space_all: parent.space_all,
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
            list_style_none: parent.list_style_none,
            list_style_type: parent.list_style_type.clone(),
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

/// Computed styles for every node in a [`crate::dom::Dom`] arena.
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
