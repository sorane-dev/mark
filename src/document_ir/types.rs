// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;

use serde::Serialize;

use crate::{
    Audience, CriticChange, Diagnostic, FenceBlockDocument, FenceCapabilities, FenceTableAlign,
    ManualProfile, Metadata, PolicyItem,
};

/// UTF-8 byte range in the original (unnormalized) input document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ByteRange {
    pub start: usize,
    pub end: usize,
}

/// Summary entry for a resolved heading in [`DocumentIr::headings`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentHeadingSummary {
    pub level: u8,
    pub id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explicit_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crossref_prefix: Option<String>,
    pub text: String,
    pub span: ByteRange,
}

/// Resolved cross-reference target (`@fig:...`, `@tbl:...`, `@eq:...`, `@sec:...`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentCrossRefTarget {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Rendered bibliography entry resolved from BibTeX / CSL-JSON fences or host bibliographies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DocumentCitationEntry {
    pub id: String,
    pub html: String,
}

/// Footnote definition extracted from the document body.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentFootnote {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<usize>,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor_id: Option<String>,
    pub blocks: Vec<DocumentBlock>,
    pub span: ByteRange,
}

/// A single cell inside a [`DocumentBlock::Table`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentTableCell {
    pub inlines: Vec<DocumentInline>,
    pub text: String,
    pub colspan: usize,
    pub rowspan: usize,
    pub is_header: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<FenceTableAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nested_table: Option<Box<DocumentBlock>>,
}

/// A header or body row inside [`DocumentBlock::Table`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentTableRow {
    pub cells: Vec<DocumentTableCell>,
    pub span: ByteRange,
}

/// A list item inside [`DocumentBlock::List`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentListItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    pub blocks: Vec<DocumentBlock>,
    pub span: ByteRange,
}

/// A term/definition group inside [`DocumentBlock::DefinitionList`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentDefinitionItem {
    pub term: Vec<DocumentInline>,
    pub definitions: Vec<Vec<DocumentBlock>>,
    pub span: ByteRange,
}

/// Inline element inside a [`DocumentBlock`] or [`DocumentTableCell`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum DocumentInline {
    Text {
        text: String,
    },
    Strong {
        children: Vec<DocumentInline>,
    },
    Emphasis {
        children: Vec<DocumentInline>,
    },
    Strikethrough {
        children: Vec<DocumentInline>,
    },
    Underline {
        children: Vec<DocumentInline>,
    },
    Highlight {
        children: Vec<DocumentInline>,
    },
    Superscript {
        children: Vec<DocumentInline>,
    },
    Subscript {
        children: Vec<DocumentInline>,
    },
    Code {
        text: String,
    },
    Math {
        tex: String,
        display: bool,
    },
    Ruby {
        base: String,
        ruby: String,
    },
    JapaneseStyle {
        style: String,
        text: String,
    },
    Link {
        href: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        children: Vec<DocumentInline>,
    },
    Image {
        src: String,
        alt: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    CrossRef {
        raw: String,
        target_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        resolved: bool,
    },
    Citation {
        raw: String,
        keys: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        formatted: Option<String>,
    },
    FootnoteRef {
        label: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        number: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_id: Option<String>,
    },
    TermRef {
        id: String,
        display: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        definition: Option<String>,
    },
    EntityRef {
        kind: String,
        id: String,
        display: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        anchor_id: Option<String>,
    },
    WikiLink {
        target: String,
        display: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        resolved_href: Option<String>,
        is_embed: bool,
    },
    CriticIns {
        children: Vec<DocumentInline>,
    },
    CriticDel {
        children: Vec<DocumentInline>,
    },
    CriticComment {
        text: String,
    },
    CriticHighlight {
        children: Vec<DocumentInline>,
    },
    /// Inline index term (`[term]{.index sub="..." sort="..."}`).
    IndexTerm {
        text: String,
        term: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        sub: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        sort: Option<String>,
    },
    /// Inline sidenote (`[note]{.sidenote}`).
    Sidenote {
        text: String,
    },
    SoftBreak,
    HardBreak,
    RawHtml {
        html: String,
    },
}

/// Top-level or nested block element inside [`DocumentIr::blocks`].
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum DocumentBlock {
    Heading {
        level: u8,
        id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        explicit_id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        crossref_prefix: Option<String>,
        text: String,
        inlines: Vec<DocumentInline>,
        span: ByteRange,
    },
    Paragraph {
        inlines: Vec<DocumentInline>,
        text: String,
        span: ByteRange,
    },
    Table {
        #[serde(skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        alignments: Vec<Option<FenceTableAlign>>,
        headers: Vec<DocumentTableRow>,
        rows: Vec<DocumentTableRow>,
        span: ByteRange,
    },
    List {
        ordered: bool,
        start: u64,
        items: Vec<DocumentListItem>,
        span: ByteRange,
    },
    BlockQuote {
        blocks: Vec<DocumentBlock>,
        span: ByteRange,
    },
    Callout {
        kind: String,
        tone: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        fold: Option<bool>,
        blocks: Vec<DocumentBlock>,
        span: ByteRange,
    },
    Container {
        kind: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "BTreeMap::is_empty")]
        attrs: BTreeMap<String, String>,
        blocks: Vec<DocumentBlock>,
        span: ByteRange,
    },
    CodeFence {
        language: String,
        info: String,
        source: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        capabilities: Option<FenceCapabilities>,
        #[serde(skip_serializing_if = "Option::is_none")]
        rendered_blocks: Option<FenceBlockDocument>,
        span: ByteRange,
    },
    MathBlock {
        tex: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        span: ByteRange,
    },
    Figure {
        src: String,
        alt: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        align: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        width: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        height: Option<String>,
        caption: Vec<DocumentInline>,
        span: ByteRange,
    },
    DefinitionList {
        items: Vec<DocumentDefinitionItem>,
        span: ByteRange,
    },
    ThematicBreak {
        span: ByteRange,
    },
    Toc {
        span: ByteRange,
    },
    Bibliography {
        span: ByteRange,
    },
    /// Generated list or index directive (`:::index`, `:::list-of-figures`,
    /// `:::list-of-tables`, `:::list-of-requirements`, `:::list-of-issues`).
    AutoList {
        kind: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        span: ByteRange,
    },
    RawHtml {
        html: String,
        span: ByteRange,
    },
}

/// Complete resolved intermediate representation of a Markdown document.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DocumentIr {
    pub metadata: Option<Metadata>,
    pub expanded_vars: BTreeMap<String, serde_json::Value>,
    pub audience: Option<Audience>,
    pub manual_profile: Option<ManualProfile>,
    pub headings: Vec<DocumentHeadingSummary>,
    pub blocks: Vec<DocumentBlock>,
    pub footnotes: Vec<DocumentFootnote>,
    pub crossrefs: BTreeMap<String, DocumentCrossRefTarget>,
    pub citations: Vec<DocumentCitationEntry>,
    pub policies: Vec<PolicyItem>,
    pub critic_changes: Vec<CriticChange>,
    pub diagnostics: Vec<Diagnostic>,
    pub review_source_fallback: bool,
}
