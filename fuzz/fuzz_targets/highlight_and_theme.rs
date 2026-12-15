// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_main]

use libfuzzer_sys::fuzz_target;
use sorane_mark::{
    ProjectConfig, RenderOptions, StandaloneOptions, Theme, render_standalone_with_theme_pair,
    render_with_theme_pair,
};

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let mut mid = text.len() / 2;
    while mid > 0 && !text.is_char_boundary(mid) {
        mid -= 1;
    }
    let (head, body) = text.split_at(mid);
    let opts = RenderOptions {
        highlight_code: true,
        ..Default::default()
    };
    let _ = ProjectConfig::from_toml(head);
    if let Ok(custom) = Theme::from_yaml(head) {
        let dark = Theme::dark();
        let _ = render_with_theme_pair(body, &opts, &custom, &dark);
        let _ = render_standalone_with_theme_pair(
            body,
            &opts,
            &custom,
            &dark,
            &StandaloneOptions::default(),
        );
    } else {
        let light = Theme::light();
        let dark = Theme::dark();
        let _ = render_with_theme_pair(text, &opts, &light, &dark);
    }
});
