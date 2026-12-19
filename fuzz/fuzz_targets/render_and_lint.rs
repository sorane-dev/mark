// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_main]

use std::{collections::BTreeMap, sync::OnceLock};

use libfuzzer_sys::fuzz_target;
use sorane_mark::{
    Audience, ChunkOptions, CriticMarkup, HeadingIds, LintOptions, MetadataFormat, RenderOptions,
    ResolveOptions, StandaloneOptions, Theme, analyze, chunk, fix_lint, lint, parse_metadata,
    render, render_standalone, resolve_markdown, sarif_log, select_body,
};

static LIGHT_THEME: OnceLock<Theme> = OnceLock::new();

fuzz_target!(|data: &[u8]| {
    let Ok(source) = std::str::from_utf8(data) else {
        return;
    };

    let default_opts = RenderOptions::default();
    let _ = render(source, &default_opts);
    let _ = analyze(source, &default_opts);
    let _ = select_body(source, &default_opts);
    if let Ok(report) = lint(source, &default_opts, &LintOptions::default()) {
        let _ = sarif_log(&[("fuzz.md", &report)]);
    }
    let _ = fix_lint(source, &default_opts, &LintOptions::default());
    let _ = chunk(source, &default_opts, &ChunkOptions::default());
    let _ = resolve_markdown(source, &default_opts, &ResolveOptions::default());

    let mut includes = BTreeMap::new();
    includes.insert("inc.md".to_owned(), source.to_owned());
    let active_opts = RenderOptions {
        heading_ids: HeadingIds::Docs,
        audience: Some(Audience::External),
        critic_markup: CriticMarkup::Review,
        highlight_code: true,
        targets: vec!["rag".to_owned(), "slides".to_owned()],
        preserve_speaker_notes: true,
        includes,
        ..Default::default()
    };
    let theme = LIGHT_THEME.get_or_init(Theme::light);
    let _ = render(source, &active_opts);
    let _ = render_standalone(
        source,
        &active_opts,
        Some(theme),
        &StandaloneOptions::default(),
    );
    let _ = select_body(source, &active_opts);
    let _ = chunk(
        source,
        &active_opts,
        &ChunkOptions {
            max_chars: Some(96),
            max_heading_level: 3,
            include_code_in_text: false,
            overlap_chars: 16,
            attach_referenced_footnotes: true,
            repeat_table_headers: true,
            expand_structured_fences: true,
            doc_id: Some("fuzz".to_owned()),
        },
    );
    let _ = resolve_markdown(
        source,
        &active_opts,
        &ResolveOptions {
            include_front_matter: true,
            normalize_blank_lines: false,
            ..Default::default()
        },
    );
    let _ = parse_metadata(source, MetadataFormat::Yaml);
    let _ = parse_metadata(source, MetadataFormat::Toml);
});
