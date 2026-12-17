// SPDX-License-Identifier: MIT OR Apache-2.0

mod hints;
mod links_folding;
mod occurrences;
mod rename;
mod scan;

pub(super) use hints::inlay_hints;
pub(super) use links_folding::{document_links, folding_ranges};
pub(super) use rename::{prepare_rename, references, rename};
