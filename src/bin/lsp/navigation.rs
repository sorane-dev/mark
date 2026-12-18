// SPDX-License-Identifier: MIT OR Apache-2.0

mod hints;
mod links_folding;
mod occurrences;
mod rename;
mod scan;

pub(super) use hints::{inlay_hints, is_omitted_directive, resolve_active_edition};
pub(super) use links_folding::{document_links, folding_ranges};
pub(super) use occurrences::collect_policy_occurrences;
pub(super) use rename::{prepare_rename, references, rename};
pub(super) use scan::{cached_doc_for, in_ranges, inline_code_ranges};
