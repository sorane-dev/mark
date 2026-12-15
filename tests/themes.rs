// SPDX-License-Identifier: MIT OR Apache-2.0

mod support;

use sorane_mark::{RenderOptions, Theme, ThemeTokenSource, render, render_with_theme};

const DOCUMENT: &str = "---\ndesign_system: common\n---\n# 朝\n\n> [!NOTE]\n> 朝《あさ》\n\n```rust\nlet a = \"文書\";\n```\n";

#[test]
fn themed_document_keeps_semantic_output_and_scopes_css() {
    let theme = Theme::from_yaml(
        r##"
name: common
colors:
  primary: "#164a8a"
  surface: "#FFF"
  link: "#164a8a"
  info: "#3460fb"
  accents: ["#abc"]
  chart: ["#123456"]
typography:
  font_family: Noto Sans JP
  east_asian_font: Noto Serif JP
  heading_font_family: Noto Sans JP
  sizes: {body: 12, h1: "32px", h2: "1.5rem", slide_title: 32}
  line_height: 1.65
spacing: {paragraph_after: "6pt", heading_before: "0mm", heading_after: "12.7mm"}
slide_size: {preset: "16:9"}
"##,
    )
    .unwrap();
    let options = RenderOptions::default();
    let base = render(DOCUMENT, &options).unwrap();
    let themed = render_with_theme(DOCUMENT, &options, &theme).unwrap();
    let class = &themed.stylesheet.class_name;
    let css = &themed.stylesheet.css;
    assert_eq!(
        themed.document.html,
        format!("<div class=\"{class}\">\n{}</div>\n", base.html)
    );
    assert_eq!(themed.document.headings, base.headings);
    assert_eq!(themed.document.fences, base.fences);
    assert_eq!(themed.document.metadata, base.metadata);
    assert_eq!(theme.chart_colors(), ["#123456"]);
    assert!(css.contains(&format!(":where(.{class}) a")));
    assert!(css.contains(&format!(":where(.{class}) aside.callout-note")));
    assert!(css.contains("--sm-size-body: 1rem;"));
    assert!(css.contains("--sm-size-h1: 2rem;"));
    assert!(css.contains("--sm-paragraph-after: 0.5rem;"));
    assert!(css.contains("--sm-heading-before: 0rem;"));
    assert!(css.contains("--sm-heading-after: 3rem;"));
    assert!(
        css.contains("--sm-font-body: \"Noto Sans JP\", \"Noto Serif JP\", system-ui, sans-serif;")
    );
    assert_eq!(theme.stylesheet(), themed.stylesheet);
    assert_ne!(
        theme.stylesheet().class_name,
        Theme::default().stylesheet().class_name
    );
}

#[test]
fn compiled_css_resolves_aliases_only_from_top_level_root_rules() {
    let css = "/* build */ :root {--original:#ABC; --link: var(--original); --unsafe: url(example.css);} \
        .another-theme { --original: #000; } @media (prefers-color-scheme: dark) { :root {--original:#fff;} } \
        :root { --foreground:#123456; }";
    let yaml =
        "colors: {link: 'var(--link)', text: 'var(--foreground)', chart: ['var(--original)']}";
    let theme = Theme::from_yaml_with_tokens(yaml, Some(ThemeTokenSource::Css(css))).unwrap();
    assert_eq!(theme.color("link"), Some("#aabbcc"));
    assert_eq!(theme.color("text"), Some("#123456"));
    assert_eq!(theme.chart_colors(), ["#aabbcc"]);
    assert!(
        Theme::from_yaml_with_tokens(
            "colors: {text: 'var(--unsafe)'}",
            Some(ThemeTokenSource::Css(css))
        )
        .is_err()
    );
    assert!(
        Theme::from_yaml_with_tokens(
            "colors: {text: 'var(--a)'}",
            Some(ThemeTokenSource::Css(":root{--a:var(--b);--b:var(--a)}"))
        )
        .is_err()
    );
}

#[test]
fn compiled_sass_color_properties_support_var_fallbacks_and_names() {
    let yaml = "colors: {surface: 'var(--surface)', link: 'var(--link)', text: 'var(--text)'}";
    let css = ":root { --official-link: #0050d8; --surface: white;
        --link: var(--official-link, black); --text: var(--unavailable, var(--also-missing, #0B0C0C)); }";
    let theme = Theme::from_yaml_with_tokens(yaml, Some(ThemeTokenSource::Css(css))).unwrap();
    assert_eq!(theme.color("surface"), Some("#ffffff"));
    assert_eq!(theme.color("link"), Some("#0050d8"));
    assert_eq!(theme.color("text"), Some("#0b0c0c"));
}

#[test]
fn dtcg_resolves_srgb_and_aliases_without_accepting_unknown_or_cyclic_values() {
    let json = r#"{
      "palette": {"$type":"color", "blue":{"$value":{"colorSpace":"srgb","components":[0,0.5,1]}},
        "transparent":{"$value":{"colorSpace":"srgb","components":[0,0,1],"alpha":0.5}}},
      "role":{"link":{"$value":"{palette.blue}"},"loop":{"$value":"{role.loop}"}}
    }"#;
    let source = Some(ThemeTokenSource::Dtcg(json));
    let theme = Theme::from_yaml_with_tokens(
        "colors: {link: '{role.link}', accents: ['{palette.blue}']}",
        source,
    )
    .unwrap();
    assert_eq!(theme.color("link"), Some("#0080ff"));
    assert_eq!(theme.chart_colors(), ["#0080ff"]);
    for path in ["role.loop", "palette.missing", "palette.transparent"] {
        assert!(
            Theme::from_yaml_with_tokens(&format!("colors: {{text: '{{{path}}}'}}"), source)
                .is_err()
        );
    }
}

#[test]
fn theme_values_cannot_break_out_of_the_generated_css() {
    let bad = [
        "colors: {text: 'red; background:url(https://example.com/a)'}",
        "colors: {text: 'var(--unsupplied)'}",
        "typography: {line_height: -1}",
        "typography: {sizes: {body: '100px;color:red'}}",
        "spacing: {paragraph_after: -1}",
    ];
    for input in bad {
        assert!(Theme::from_yaml(input).is_err(), "{input}");
    }
    let theme = Theme::from_yaml(r#"typography: {font_family: 'Foo"</style><script>'}"#).unwrap();
    let css = theme.stylesheet().css;
    assert!(!css.contains("</style>"));
    assert!(!css.contains("<script>"));
    assert!(css.contains(r"Foo\22 \3c /style\3e"));
}

#[cfg(feature = "diagrams")]
#[test]
fn chart_palette_is_applied_inside_the_svg_image() {
    use sorane_mark::render_fence_with_theme;
    let theme = Theme::from_yaml("colors: {chart: ['#123456', '#fedcba']}").unwrap();
    let chart = "type: column\ncategories: [One]\nseries:\n  - First: [1]\n  - Second: [2]\n";
    let html = render_fence_with_theme(chart, "chart", &theme)
        .unwrap()
        .unwrap();
    let svg = support::decode_svg(&html).to_lowercase();
    assert!(svg.contains("#123456"));
    assert!(svg.contains("#fedcba"));
}

#[test]
fn validates_accents_even_when_chart_is_set_and_styles_collapsible_callouts() {
    assert!(Theme::from_yaml("colors: {chart: ['#123456'], accents: ['not-a-color']}").is_err());
    let css = Theme::from_yaml(
        "colors: {info: '#3460fb', success: '#16a34a', danger: '#dc2626', code_background: '#f8fafc', code_text: '#0f172a'}",
    )
    .unwrap()
    .stylesheet()
    .css;
    assert!(css.contains("aside.callout-note"));
    assert!(css.contains("details.callout-note"));
    assert!(css.contains(".patch-stat-added { color: var(--sm-success); }"));
    assert!(css.contains(".patch-stat-removed { color: var(--sm-danger); }"));
    assert!(css.contains(
        ".terminal-preview pre { background-color: var(--term-17); color: var(--term-16); }"
    ));
    assert!(
        css.contains(
            ".terminal-preview pre code { background-color: transparent; color: inherit; }"
        )
    );
}

#[test]
fn standalone_light_and_dark_theme_presets_are_self_contained() {
    let light = Theme::from_yaml(include_str!("../assets/themes/light.yaml")).unwrap();
    let dark = Theme::from_yaml(include_str!("../assets/themes/dark.yaml")).unwrap();
    assert!(!light.is_dark());
    assert!(dark.is_dark());
    assert!(light.chart_colors().len() >= 4);
    assert!(dark.chart_colors().len() >= 4);

    let themed = render_with_theme("# Dark\n\nBody\n", &RenderOptions::default(), &dark).unwrap();
    assert!(themed.stylesheet.css.contains("--sm-surface: #0f172a;"));
    assert!(themed.stylesheet.css.contains("--sm-text: #f1f5f9;"));
    assert!(themed.document.html.contains(&themed.stylesheet.class_name));
}

#[cfg(feature = "plantuml")]
#[test]
fn plantuml_diagrams_follow_theme_keep_transparent_background_and_respect_overrides() {
    use sorane_mark::{render_fence, render_fence_with_theme};

    let dark = Theme::from_yaml(include_str!("../assets/themes/dark.yaml")).unwrap();
    let empty_surface = Theme::from_yaml("colors:\n  surface: \"#ffffff\"\n").unwrap();

    let seq = "Alice -> Bob: Hello";
    assert_eq!(
        render_fence_with_theme(seq, "plantuml", &empty_surface)
            .unwrap()
            .unwrap(),
        render_fence(seq, "plantuml").unwrap().unwrap()
    );

    let cases = [
        ("sequence", seq),
        ("class", "class User {\n  +id: int\n}"),
        ("state", "[*] --> Active\nActive --> [*]"),
        ("activity", "start\n:Work;\nstop"),
        (
            "component",
            "component API\ncomponent Worker\nAPI --> Worker",
        ),
        (
            "timing",
            "@startuml\nrobust \"DNS\" as D\n@0\nD is idle\n@100\nD is ok\n@enduml",
        ),
        ("mindmap", "@startmindmap\n* Root\n** Branch\n@endmindmap"),
    ];
    for (label, src) in cases {
        let html = render_fence_with_theme(src, "plantuml", &dark)
            .unwrap()
            .unwrap();
        support::assert_transparent_svg(&html, label);
        let svg = support::decode_svg(&html).to_ascii_lowercase();
        assert!(
            svg.contains("#1e293b") || svg.contains("#f1f5f9") || svg.contains("#60a5fa"),
            "{label}: themed PlantUML SVG missing dark palette colors: {svg}"
        );
    }

    let explicit_participant = "skinparam participantBackgroundColor #abcdef\nAlice -> Bob: Hello";
    let override_svg = support::decode_svg(
        &render_fence_with_theme(explicit_participant, "plantuml", &dark)
            .unwrap()
            .unwrap(),
    )
    .to_ascii_lowercase();
    assert!(
        override_svg.contains("#abcdef"),
        "user skinparam should override theme fill: {override_svg}"
    );
    assert!(
        override_svg.contains("#f1f5f9"),
        "unoverridden theme colors should still apply: {override_svg}"
    );

    let explicit_canvas = "skinparam backgroundColor #123456\nAlice -> Bob: Hello";
    let canvas_svg = support::decode_svg(
        &render_fence_with_theme(explicit_canvas, "plantuml", &dark)
            .unwrap()
            .unwrap(),
    )
    .to_ascii_lowercase();
    assert!(
        canvas_svg.contains("#123456"),
        "explicit user canvas backgroundColor should be preserved: {canvas_svg}"
    );
}
