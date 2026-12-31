// SPDX-License-Identifier: MIT OR Apache-2.0

//! Document export and serialization pipelines (Markdown, standalone HTML, Typst, AI/llms.txt, WebPub, slides, standards, JSON-LD).

pub(crate) mod ai;
pub(crate) mod json_ld;
pub(crate) mod output;
pub(crate) mod publication;
pub(crate) mod slides;
pub(crate) mod slides_html;
pub(crate) mod spec_suite;
pub(crate) mod standards;
pub(crate) mod typst;
