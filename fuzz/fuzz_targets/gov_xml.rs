// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_main]

use libfuzzer_sys::fuzz_target;
use sorane_gov_xml::{
    PureRustXslt1Engine, SandboxOptions, XsltEngine, XsltOptions, detect_kind,
    formats::xml_view::apply_xml_view,
    inspect, sanitize_form_html,
    x509::{parse_x509_base64, parse_x509_der},
    zip::ZipArchive,
};

const MAX_FUZZ_BYTES: usize = 64 * 1024;

fuzz_target!(|data: &[u8]| {
    if data.is_empty() || data.len() > MAX_FUZZ_BYTES {
        return;
    }

    let _ = detect_kind(data);
    if let Ok(doc) = inspect(data) {
        let _ = doc.to_markdown();
        let _ = doc.to_html();
        let _ = doc.to_summary_svg();
    }

    let _ = parse_x509_der(data);

    if let Ok(archive) = ZipArchive::open(data) {
        let _ = archive.expand_nested_zips(1);
    }
    let _ = sorane_gov_xml::inspect_zip(data);

    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };

    let _ = parse_x509_base64(text);
    let _ = sanitize_form_html(text, &SandboxOptions::default());

    let mut split = text.len() / 2;
    while split > 0 && !text.is_char_boundary(split) {
        split -= 1;
    }
    let (left, right) = text.split_at(split);

    let _ = apply_xml_view(left.as_bytes(), right.as_bytes());
    let engine = PureRustXslt1Engine::new();
    let opts = XsltOptions {
        max_depth: 16,
        max_steps: 5_000,
        max_output_bytes: 64 * 1024,
        allow_document_fn: false,
    };
    let _ = engine.transform(left, right, None, &opts);
});
