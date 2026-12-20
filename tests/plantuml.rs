// SPDX-License-Identifier: MIT OR Apache-2.0

#![cfg(feature = "plantuml")]

mod support;

use sorane_mark::{Theme, render_fence, render_fence_svg, render_fence_svg_with_theme};

#[test]
fn plantuml_renders_all_supported_diagram_families_with_transparent_canvas() {
    let cases = [
        (
            "sequence",
            "@startuml\nactor User\nparticipant API\nUser -> API: Request\nAPI --> User: Response\n@enduml",
            &["User", "API", "Request"][..],
        ),
        (
            "sequence-bare",
            "Alice -> Bob: Hello",
            &["Alice", "Bob", "Hello"][..],
        ),
        (
            "class",
            "@startuml\nclass Order {\n  +id: int\n}\nclass Item\nOrder --> Item\n@enduml",
            &["Order", "Item"][..],
        ),
        (
            "object",
            "@startuml\nobject user1 {\n  name = \"Alice\"\n}\nobject role1\nuser1 --> role1\n@enduml",
            &["user1", "role1"][..],
        ),
        (
            "activity",
            "@startuml\nstart\nif (ok?) then (yes)\n  :Ship;\nelse (no)\n  :Retry;\nendif\nstop\n@enduml",
            &["Ship", "Retry"][..],
        ),
        (
            "state",
            "@startuml\n[*] --> Idle\nIdle --> Running : go\nRunning --> [*]\n@enduml",
            &["Idle", "Running"][..],
        ),
        (
            "component",
            "@startuml\ncomponent Frontend\ncomponent Backend\nFrontend --> Backend\n@enduml",
            &["Frontend", "Backend"][..],
        ),
        (
            "usecase",
            "@startuml\nactor Customer\nusecase Checkout\nCustomer --> Checkout\n@enduml",
            &["Customer", "Checkout"][..],
        ),
        (
            "mindmap",
            "@startmindmap\n* Core\n** Parser\n** Renderer\n@endmindmap",
            &["Core", "Parser", "Renderer"][..],
        ),
        (
            "wbs",
            "@startwbs\n* Release\n** Design\n** Build\n@endwbs",
            &["Release", "Design", "Build"][..],
        ),
        (
            "gantt",
            "@startgantt\n[Design] lasts 3 days\n[Build] lasts 5 days\n[Build] starts at [Design]'s end\n@endgantt",
            &["Design", "Build"][..],
        ),
        (
            "timing",
            "@startuml\ntitle Timing\nrobust \"Web\" as W\nconcise \"User\" as U\nbinary \"En\" as E\nclock \"Clk\" as C with period 50\n@0\nW is Idle\nU is Ready\nE is low\n@100\nU -> W : req\nW is Busy\nE is high\nW@0 <-> @100 : {100ms}\nhighlight 0 to 100 #fef3c7 : active\n@enduml",
            &["Timing", "Web", "User", "req", "100ms"][..],
        ),
        (
            "er",
            "@startuml\nentity Customer {\n  * id : int <<PK>>\n  name : string\n}\nentity Order {\n  * id : int <<PK>>\n  customer_id : int <<FK>>\n}\nCustomer ||--o{ Order : places\n@enduml",
            &["Customer", "Order", "places"][..],
        ),
        (
            "chronology",
            "@startchronology\ntitle History\n-- Phase 1 --\n2025 : Kickoff : Spec\n[Launch] happens 2026\n@endchronology",
            &["History", "Kickoff", "Launch"][..],
        ),
        (
            "nwdiag",
            "@startnwdiag\nnwdiag {\n  network dmz {\n    address = \"10.0.0.0/24\"\n    web01 [address = \"10.0.0.1\"];\n  }\n  network internal {\n    web01 [address = \"172.16.0.1\"];\n    db01 [address = \"172.16.0.10\"];\n  }\n}\n@endnwdiag",
            &["dmz", "web01", "db01"][..],
        ),
        (
            "json",
            "@startjson\n{\"status\": \"ok\", \"user\": {\"id\": 42, \"roles\": [\"admin\"]}}\n@endjson",
            &["status", "ok", "admin", "42"][..],
        ),
        (
            "yaml",
            "@startyaml\nserver:\n  host: localhost\n  port: 8080\nfeatures:\n  - auth\n@endyaml",
            &["server", "localhost", "8080", "auth"][..],
        ),
        (
            "ebnf",
            "@startebnf\nident = letter, { letter | digit };\nletter = \"a\" | \"b\";\n@endebnf",
            &["ident", "letter", "digit"][..],
        ),
        (
            "regex",
            "@startregex\n/^[a-z]+[0-9]?$/i\n@endregex",
            &["flags: i"][..],
        ),
        (
            "ditaa",
            "@startditaa\n+---+   +---+\n| A |-->| B |\n+---+   +---+\n@endditaa",
            &["A", "B"][..],
        ),
        (
            "salt",
            "@startsalt\n{+\n  Login | \"user\"\n  [X] Remember | ( ) Guest\n  ^Role^\n  --\n  [Submit]\n}\n@endsalt",
            &["Login", "user", "Remember", "Guest", "Role", "Submit"][..],
        ),
        (
            "math",
            "@startmath\nf(x) = \\frac{1}{x+1}\n@endmath",
            &["<line", "f", "x", "1"][..],
        ),
        (
            "latex",
            "@startlatex\nE = mc^2\n@endlatex",
            &["<text", "E", "m", "c", "2"][..],
        ),
    ];

    for (name, src, expected) in cases {
        let rendered = render_fence_svg(src, "plantuml")
            .unwrap_or_else(|| panic!("{name}: expected plantuml fence to be recognized"))
            .unwrap_or_else(|e| panic!("{name}: render failed: {e}"));
        support::assert_transparent_svg_raw(&rendered.svg, name);
        for needle in expected {
            assert!(
                rendered.svg.contains(needle),
                "{name}: expected {needle:?} in SVG:\n{}",
                rendered.svg
            );
        }
    }
}

#[test]
fn plantuml_rejects_preprocessor_empty_and_multiple_start_blocks() {
    assert!(
        render_fence("@startuml\n!include secret.puml\n@enduml", "plantuml")
            .unwrap()
            .is_err()
    );
    assert!(render_fence("   \n\t  ", "plantuml").unwrap().is_err());
    assert!(
        render_fence(
            "@startuml\nA -> B\n@enduml\n@startuml\nC -> D\n@enduml",
            "plantuml"
        )
        .unwrap()
        .is_err()
    );
}

#[test]
fn plantuml_applies_dark_theme_and_scale_and_style_overrides() {
    let dark = Theme::from_yaml(include_str!("../assets/themes/dark.yaml")).unwrap();
    let salt = render_fence_svg_with_theme(
        "@startsalt\nscale 1.5\n{\n  Login | \"user\"\n}\n@endsalt",
        "plantuml",
        &dark,
    )
    .unwrap()
    .unwrap();
    support::assert_transparent_svg_raw(&salt.svg, "salt dark");
    assert!(salt.svg.to_ascii_lowercase().contains("#f1f5f9"));

    let json =
        render_fence_svg_with_theme("@startjson\n{\"k\": \"v\"}\n@endjson", "plantuml", &dark)
            .unwrap()
            .unwrap();
    support::assert_transparent_svg_raw(&json.svg, "json dark");
    assert!(json.svg.to_ascii_lowercase().contains("#1e293b"));

    let scaled = render_fence_svg("@startuml\nscale 2\nAlice -> Bob: Hi\n@enduml", "plantuml")
        .unwrap()
        .unwrap();
    let base = render_fence_svg("@startuml\nAlice -> Bob: Hi\n@enduml", "plantuml")
        .unwrap()
        .unwrap();
    let doc_s = roxmltree::Document::parse(&scaled.svg).unwrap();
    let doc_b = roxmltree::Document::parse(&base.svg).unwrap();
    let w_s: f64 = doc_s
        .root_element()
        .attribute("width")
        .unwrap()
        .trim_end_matches("px")
        .parse()
        .unwrap();
    let w_b: f64 = doc_b
        .root_element()
        .attribute("width")
        .unwrap()
        .trim_end_matches("px")
        .parse()
        .unwrap();
    assert!(
        (w_s - w_b * 2.0).abs() < 1.0,
        "expected 2x width: {w_s} vs {w_b}"
    );
}

#[test]
fn plantuml_handles_malformed_and_deeply_nested_inputs_without_panicking() {
    let deep_json = format!("@startjson\n{}{}\n@endjson", "[".repeat(40), "]".repeat(40));
    assert!(render_fence_svg(&deep_json, "plantuml").unwrap().is_err());

    let deep_ebnf = format!(
        "@startebnf\nr = {}{} ;\n@endebnf",
        "(".repeat(40),
        ")".repeat(40)
    );
    assert!(render_fence_svg(&deep_ebnf, "plantuml").unwrap().is_err());

    let deep_salt = format!(
        "@startsalt\n{}\n{}\n@endsalt",
        "{\n".repeat(25),
        "}\n".repeat(25)
    );
    assert!(render_fence_svg(&deep_salt, "plantuml").unwrap().is_err());

    let bad_json = "@startjson\n{not valid}\n@endjson";
    assert!(render_fence_svg(bad_json, "plantuml").unwrap().is_err());

    let empty_ditaa = "@startditaa\n@endditaa";
    assert!(render_fence_svg(empty_ditaa, "plantuml").unwrap().is_err());
}
