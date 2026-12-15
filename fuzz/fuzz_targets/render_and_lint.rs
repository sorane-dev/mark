// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_main]

use libfuzzer_sys::fuzz_target;
use sorane_mark::{
    ChunkOptions, LintOptions, RenderOptions, ResolveOptions, analyze, chunk, fix_lint, lint,
    render, resolve_markdown,
};

fuzz_target!(|data: &[u8]| {
    let Ok(source) = std::str::from_utf8(data) else {
        return;
    };
    let opts = RenderOptions::default();
    let _ = render(source, &opts);
    let _ = analyze(source, &opts);
    let _ = lint(source, &opts, &LintOptions::default());
    let _ = fix_lint(source, &opts, &LintOptions::default());
    let _ = chunk(source, &opts, &ChunkOptions::default());
    let _ = resolve_markdown(source, &opts, &ResolveOptions::default());
});
