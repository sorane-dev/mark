// SPDX-License-Identifier: MIT OR Apache-2.0

mod support;

#[cfg(feature = "standard-fences")]
mod publication {
    use sorane_mark::{DiagnosticKind, RenderOptions, render, render_fence};

    #[test]
    fn renders_citations_rdf_skos_and_terminal_transcripts_in_one_document() {
        let source = include_str!("fixtures/compatibility/linked-data-and-references.md");
        let document = render(source, &RenderOptions::default()).unwrap();
        assert!(
            document.diagnostics.is_empty(),
            "{:?}",
            document.diagnostics
        );
        let html = document.html;
        for expected in [
            "href=\"#sorane-bib-Guide\">1, p. 12</a>",
            "href=\"#sorane-bib-Survey\">2</a>",
            "id=\"sorane-bib-Guide\">Aki Tanaka. 公開データ手引き. Sorane Press, 2026",
            "Open Data Studies",
            "doi:<a href=\"https://doi.org/10.1000/012\">10.1000/012</a>",
            "<caption>配布メタデータ</caption>",
            "https://example.org/records/desk",
            "<td>_:b1</td>",
            "<td>窓口</td><td>https://example.org/desk</td><td>利用案内</td><td>手続を案内する場所</td>",
            "<figcaption>公開コマンドの出力</figcaption>",
            "<span class=\"term-fg-2 term-bg-17 term-bold\">受付完了</span>",
            "\n2件を保存</code>",
            "<figcaption>処理の途中経過</figcaption>",
            "<span class=\"term-fg-3 term-bg-17\">処理中</span>",
        ] {
            assert!(html.contains(expected), "missing {expected} in {html}");
        }
        assert!(html.find("参考文献") < html.find("<ol class=\"bibliography"));
        assert!(!html.contains("private-input"));
        assert!(!html.contains("<script>"));
        assert!(!html.contains("style="));
        assert_eq!(
            render(source, &RenderOptions::default()).unwrap().html,
            html
        );
    }

    #[test]
    fn csl_publishes_uncited_items_and_later_fences_keep_their_source() {
        let source = include_str!("fixtures/compatibility/csl-publication.md");
        let html = render(source, &RenderOptions::default()).unwrap().html;
        assert!(html.find("末尾") < html.find("<ol class=\"bibliography"));
        assert!(html.contains(
            "id=\"sorane-bib-Archive\">窓口チーム. 公開アーカイブ &lt;script&gt;資料&lt;/script&gt;"
        ));
        assert!(html.contains(
            "2024. <a href=\"https://example.org/archive\">https://example.org/archive</a>"
        ));
        let late = render(&format!("# Start\n\n{source}"), &RenderOptions::default()).unwrap();
        assert!(late.html.contains("language-csl-json"));
        assert!(!late.html.contains("sorane-bib-Archive"));
    }

    #[test]
    fn asciicast_v2_uses_absolute_times_and_applies_cursor_updates() {
        let source = r#"{"version":2,"width":20,"height":3}
[0.2,"o","before"]
[0.4,"i","ignored"]
[1.0,"o","\r\u001b[Kafter"]
[1.3,"o","\r\n\u001b[7mstatus\u001b[0m"]"#;
        let at = render_fence(source, "asciicast preview at=0.9")
            .unwrap()
            .unwrap();
        assert!(at.contains("<pre><code>before</code></pre>"));
        let final_screen = render_fence(source, "asciicast preview").unwrap().unwrap();
        assert!(
            final_screen.contains("after\n<span class=\"term-fg-17 term-bg-16\">status</span>")
        );
        assert!(!final_screen.contains("before"));
        assert!(!final_screen.contains("ignored"));
    }

    #[test]
    fn asciicast_v3_keeps_events_at_the_exact_snapshot_boundary() {
        let source = r#"{"version":3,"term":{"cols":20,"rows":3}}
[0.1,"o","1"]
[0.2,"o","2"]
[0.001,"o","3"]"#;
        let html = render_fence(source, "asciicast preview at=0.3")
            .unwrap()
            .unwrap();
        assert!(html.contains("<pre><code>12</code></pre>"));
    }

    #[test]
    fn invalid_sources_keep_the_fence_and_report_diagnostics() {
        for (info, input) in [
            ("turtle preview", "<relative> <https://example.org/name> ."),
            ("ntriples preview", "@prefix ex: <https://example.org/> ."),
            (
                "turtle preview view=skos",
                "<https://example.org/desk> <https://schema.org/name> \"none\" .",
            ),
            ("ansi preview cols=0", "content"),
            (
                "asciicast preview",
                "{\"version\":3,\"width\":20,\"height\":3}",
            ),
            (
                "csl-json preview",
                r#"[{"id":"dup","type":"book"},{"id":"dup","type":"book"}]"#,
            ),
            ("bibtex preview", "@book{unfinished"),
        ] {
            let source = format!("\x60\x60\x60{info}\n{input}\n\x60\x60\x60\n");
            let document = render(&source, &RenderOptions::default()).unwrap();
            assert_eq!(document.diagnostics.len(), 1, "{info}");
            assert_eq!(document.diagnostics[0].kind, DiagnosticKind::InvalidFence);
            assert!(document.html.contains("<pre><code"), "{info}");
        }
    }

    #[test]
    fn rdf_budget_covers_iris_repeated_by_expansion() {
        let source = format!(
            "@prefix ex: <https://example.org/{}> . ex:desk {} .",
            "s".repeat(15_000),
            (0..50)
                .map(|n| format!("ex:p{n} \"desk\""))
                .collect::<Vec<_>>()
                .join(" ; "),
        );
        let error = render_fence(&source, "turtle preview")
            .unwrap()
            .unwrap_err();
        assert!(error.to_string().contains("expanded RDF exceeds"));
    }

    #[test]
    fn ansi_and_asciicast_handle_escaped_event_kind_and_single_pass_escapes() {
        let cast =
            "{\"version\":2,\"width\":40,\"height\":4}\n[0.1, \"\\u006f\", \"escaped-ok\\r\\n\"]\n";
        let html = render_fence(cast, "asciicast preview").unwrap().unwrap();
        assert!(html.contains("escaped-ok"));

        let ansi =
            r"\x1b[32mOK\x1b[0m\n".replace(r"\n", "\n") + "Line2\r\n" + r"\u001b[31mERR\u001b[0m";
        let html = render_fence(&ansi, r#"ansi preview title="   ""#)
            .unwrap()
            .unwrap();
        assert!(html.contains(r#"<span class="term-fg-2"#));
        assert!(html.contains("OK"));
        assert!(html.contains("Line2"));
        assert!(html.contains(r#"<span class="term-fg-1"#));
        assert!(html.contains("ERR"));
        assert!(!html.contains("<figcaption>"));
    }

    #[test]
    fn rdf_and_skos_support_extended_properties_and_disclosure_layouts() {
        let triples = concat!(
            "@prefix ex: <https://example.org/> .\n",
            "ex:desk ex:label \"Front Desk\"@en ;\n",
            "  ex:code \"D-01\" .\n",
        );
        let tree = render_fence(
            triples,
            "turtle preview base=https://example.org/ title=\"Dataset metadata\" layout=tree source=full",
        )
        .unwrap()
        .unwrap();
        assert!(
            tree.contains("<div class=\"rdf-preview\"><figure class=\"spec-preview\"><figcaption>Dataset metadata</figcaption>"),
            "{tree}"
        );
        assert!(
            tree.contains("<summary>Subjects <span class=\"spec-count\">(1)</span></summary>"),
            "{tree}"
        );
        assert!(
            tree.contains("<dt>Base</dt><dd>https://example.org/</dd>"),
            "{tree}"
        );
        assert!(tree.contains("<code class=\"language-turtle\">"), "{tree}");

        let ntriples = "<https://example.org/a> <https://example.org/p> \"v\" .\n";
        let nt_src = render_fence(ntriples, "ntriples preview layout=source")
            .unwrap()
            .unwrap();
        assert!(
            nt_src.contains("<code class=\"language-ntriples\">"),
            "{nt_src}"
        );
        assert!(!nt_src.contains("<table"), "{nt_src}");

        let skos = concat!(
            "@prefix skos: <http://www.w3.org/2004/02/skos/core#> .\n",
            "@prefix ex: <https://example.org/> .\n",
            "ex:Tax a skos:ConceptScheme ; skos:prefLabel \"Public Services\"@en .\n",
            "ex:Desk a skos:Concept ;\n",
            "  skos:inScheme ex:Tax ;\n",
            "  skos:topConceptOf ex:Tax ;\n",
            "  skos:prefLabel \"Desk\"@en ;\n",
            "  skos:altLabel \"Counter\"@en, \"Window\"@en ;\n",
            "  skos:notation \"S-01\" ;\n",
            "  skos:definition \"Service desk\"@en ;\n",
            "  skos:narrower ex:Permit ;\n",
            "  skos:related ex:Form .\n",
            "ex:Permit a skos:Concept ; skos:prefLabel \"Permit\"@en .\n",
            "ex:Form a skos:Concept ; skos:prefLabel \"Form\"@en .\n",
        );
        let skos_table = render_fence(skos, "ttl preview view=skos lang=en")
            .unwrap()
            .unwrap();
        for expected in [
            "<th scope=\"col\">Alternative labels</th>",
            "<th scope=\"col\">Notation</th>",
            "<th scope=\"col\">Related concepts</th>",
            "<th scope=\"col\">Scheme</th>",
            "Counter, Window",
            "<td>S-01</td>",
            "<td>Public Services</td>",
            "<td>Form</td><td>https://example.org/Form</td><td></td><td></td><td></td><td></td><td>Desk</td>",
        ] {
            assert!(
                skos_table.contains(expected),
                "missing {expected} in {skos_table}"
            );
        }
        assert!(
            !skos_table.contains("https://example.org/Tax</td>"),
            "ConceptScheme must not be rendered as a concept row: {skos_table}"
        );

        let skos_tree = render_fence(
            skos,
            "ttl preview view=skos lang=en layout=tree source=full",
        )
        .unwrap()
        .unwrap();
        assert!(
            skos_tree.contains("<summary>Desk (S-01)</summary>"),
            "{skos_tree}"
        );
        assert!(
            skos_tree.contains("<dt>Narrower concepts</dt><dd>Permit</dd>"),
            "{skos_tree}"
        );
        assert!(
            skos_tree.contains("<dt>Top concept</dt><dd>yes</dd>"),
            "{skos_tree}"
        );
        assert!(
            skos_tree.contains("<dt>Schemes</dt><dd>Public Services</dd>"),
            "{skos_tree}"
        );
        assert!(
            skos_tree.contains("<code class=\"language-turtle\">"),
            "{skos_tree}"
        );

        assert!(
            render_fence(
                "@prefix skos: <http://www.w3.org/2004/02/skos/core#> . <urn:a> skos:related \"lit\" .",
                "ttl preview view=skos",
            )
            .unwrap()
            .is_err()
        );
        assert!(
            render_fence(
                "@prefix skos: <http://www.w3.org/2004/02/skos/core#> . <urn:a> skos:inScheme \"lit\" .",
                "ttl preview view=skos",
            )
            .unwrap()
            .is_err()
        );
    }

    #[test]
    fn terminal_supports_dim_metadata_and_source_disclosure() {
        let ansi = r"\x1b[2mfaint\x1b[0m";
        let html = render_fence(ansi, "ansi preview cols=40 rows=5 meta=true source=full")
            .unwrap()
            .unwrap();
        assert!(
            html.contains("<span class=\"term-fg-16 term-bg-17 term-dim\">faint</span>"),
            "{html}"
        );
        assert!(
            html.contains("<p class=\"terminal-meta\">ANSI · 40×5</p>"),
            "{html}"
        );
        assert!(
            html.contains("<details class=\"spec-source\"><summary>Original ANSI</summary>"),
            "{html}"
        );
        assert!(html.contains("<code class=\"language-ansi\">"), "{html}");
        assert!(!html.contains("style="), "{html}");

        let cast = "{\"version\":3,\"term\":{\"cols\":50,\"rows\":10},\"env\":{\"SHELL\":\"/bin/bash\",\"TERM\":\"xterm-256color\"}}\n[0.5,\"o\",\"hi\"]\n[1.0,\"o\",\"!\"]\n";
        let cast_html = render_fence(cast, "asciicast preview meta=true")
            .unwrap()
            .unwrap();
        assert!(
            cast_html.contains("<p class=\"terminal-meta\">asciicast v3 · 50×10 · duration 1.5s · SHELL=/bin/bash · TERM=xterm-256color</p>"),
            "{cast_html}"
        );
    }
}

#[cfg(all(feature = "typst-preview", not(target_arch = "wasm32")))]
#[test]
fn typst_lays_out_math_and_pages_using_the_embedded_world() {
    use sorane_mark::render_fence;

    let source = "= Formula\n$ sum_(i=1)^3 i = 6 $\n#pagebreak()\nThe second page.";
    let html = render_fence(
        source,
        "typst preview width=360 caption=\"Formula example\"",
    )
    .unwrap()
    .unwrap();
    assert!(html.contains("class=\"diagram diagram--typst\""));
    assert!(html.contains("<figcaption>Formula example</figcaption>"));
    let svg = support::decode_svg(&html);
    let document = roxmltree::Document::parse(&svg).unwrap();
    assert!(
        document
            .root_element()
            .has_tag_name(("http://www.w3.org/2000/svg", "svg"))
    );
    assert!(
        document
            .descendants()
            .any(|node| node.tag_name().name() == "path")
    );
    assert!(svg.contains("360"));
    let root = document.root_element();
    assert!(root.children().all(|node| !node.has_tag_name("path")));

    let explicit = render_fence(
        "#set page(fill: rgb(\"#e8ddba\"))\nA page with a fill",
        "typst preview",
    )
    .unwrap()
    .unwrap();
    let svg = support::decode_svg(&explicit);
    assert!(svg.contains("fill=\"#e8ddba\""));
    for invalid in [
        "#read(\"secret.txt\")",
        "#import \"@preview/example:1.0.0\": *",
        "#set page(width: 3000pt)\nToo wide",
        "p1 #pagebreak() p2 #pagebreak() p3 #pagebreak() p4 #pagebreak() p5",
    ] {
        assert!(
            render_fence(invalid, "typst preview").unwrap().is_err(),
            "{invalid}"
        );
    }
}
