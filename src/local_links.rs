// SPDX-License-Identifier: MIT OR Apache-2.0

pub(crate) fn valid_label(label: &str) -> bool {
    label.len() <= 40
        && label
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
        && label
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'_')
}
