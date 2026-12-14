// SPDX-License-Identifier: MIT OR Apache-2.0

// FNV-1a locks output across runtimes without redistributing the corpus.
#[allow(dead_code)]
pub fn fingerprint(html: &str) -> String {
    let hash = html.bytes().fold(0xcbf29ce484222325_u64, |state, byte| {
        (state ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    format!("{hash:016x}")
}

#[allow(dead_code)]
pub fn decode_svgs(html: &str) -> Vec<String> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    html.split("data:image/svg+xml;base64,")
        .skip(1)
        .map(|data| {
            let encoded = data.split('"').next().unwrap();
            String::from_utf8(STANDARD.decode(encoded).unwrap()).unwrap()
        })
        .collect()
}

#[allow(dead_code)]
pub fn decode_svg(html: &str) -> String {
    decode_svgs(html).into_iter().next().unwrap()
}
