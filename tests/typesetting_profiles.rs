// SPDX-License-Identifier: MIT OR Apache-2.0
use sorane_mark::{
    StandaloneOptions, WritingMode, legislation, lint, render_standalone,
    typesetting::{Profile, Settings},
};

#[test]
fn profiles_resolve_consistently_across_standalone_and_legislation() {
    let src = include_str!("../examples/legislation/amendment.law.json");
    for name in [
        "jp-general",
        "jp-government",
        "jp-report",
        "jp-book",
        "jp-amendment",
        "jp-diet-bill",
        "jp-gazette",
    ] {
        let profile: Profile = name.parse().unwrap();
        let settings = Settings::new(profile);
        assert_eq!(profile.name(), name);
        let md = format!("---\ntypesetting:\n  profile: {name}\n---\n本文");
        let html = render_standalone(&md, &Default::default(), None, &Default::default()).unwrap();
        let law = legislation::render_with_profile(src, None, Some(profile), None).unwrap();
        assert!(
            html.contains(&settings.css()) && law.contains(&settings.css()),
            "{name}"
        );
        assert_eq!(
            html.contains("class=\"sorane-vertical\""),
            settings.mode() == WritingMode::Vertical
        );
    }
    assert!(
        !legislation::render(src, None, WritingMode::Vertical)
            .unwrap()
            .contains("--sorane-typesetting-profile")
    );
}

#[test]
fn typed_grid_and_invalid_settings_are_checked_at_input() {
    let opts:StandaloneOptions=serde_json::from_str(r#"{"typesetting":{"profile":"jp-book","writing_mode":"vertical-rl","font":"mincho","grid":{"characters":28,"lines":14}}}"#).unwrap();
    let html = render_standalone("本文", &Default::default(), None, &opts).unwrap();
    assert!(html.contains("--sorane-characters-per-line: 28; --sorane-lines-per-column: 14;"));
    assert!(html.contains("body { font-family: serif; }"));
    for config in [
        "profile: jp-unknown",
        "profile: jp-book\n  grid:\n    characters: 0\n    lines: 10",
        "profile: jp-report\n  font: unexpected",
    ] {
        let source = format!("---\ntypesetting:\n  {config}\n---\n本文");
        assert!(
            render_standalone(&source, &Default::default(), None, &Default::default()).is_err()
        );
        let report = lint(&source, &Default::default(), &Default::default()).unwrap();
        assert!(
            report
                .issues
                .iter()
                .any(|i| i.rule == "invalid-typesetting" && i.line == 2)
        );
    }
}
