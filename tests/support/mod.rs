// SPDX-License-Identifier: MIT OR Apache-2.0

// FNV-1a locks output across runtimes without redistributing the corpus.
pub fn fingerprint(html: &str) -> String {
    let hash = html.bytes().fold(0xcbf29ce484222325_u64, |state, byte| {
        (state ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    format!("{hash:016x}")
}
