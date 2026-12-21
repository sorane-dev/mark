// SPDX-License-Identifier: MIT OR Apache-2.0

//! Host tests for WASM option parsers and end-to-end `sorane-typeset` CLI integration tests.

use sorane_typeset::{
    font::FontRole,
    pdf::PdfStandard,
    wasm::{parse_font_role, parse_pdf_options_json, parse_pdf_standard},
};

#[test]
fn wasm_parse_font_role_handles_aliases_and_errors() {
    assert_eq!(parse_font_role("regular").unwrap(), FontRole::Regular);
    assert_eq!(parse_font_role("BOLD").unwrap(), FontRole::Bold);
    assert_eq!(parse_font_role("italic").unwrap(), FontRole::Italic);
    assert_eq!(
        parse_font_role("bold-italic").unwrap(),
        FontRole::BoldItalic
    );
    assert_eq!(
        parse_font_role("bold_italic").unwrap(),
        FontRole::BoldItalic
    );
    assert_eq!(parse_font_role("mono").unwrap(), FontRole::Mono);
    assert_eq!(parse_font_role("cjk").unwrap(), FontRole::CjkFallback);
    assert_eq!(
        parse_font_role("cjk-fallback").unwrap(),
        FontRole::CjkFallback
    );
    assert!(parse_font_role("unknown-role").is_err());
}

#[test]
fn wasm_parse_pdf_options_json_handles_defaults_standards_and_errors() {
    let default_opts = parse_pdf_options_json(None).unwrap();
    assert!(default_opts.tagged);
    assert!(default_opts.enable_links);
    assert_eq!(default_opts.standard, PdfStandard::Default);

    let blank_opts = parse_pdf_options_json(Some("   ")).unwrap();
    assert!(blank_opts.tagged);

    let custom = parse_pdf_options_json(Some(
        r#"{"title":"Book","lang":"ja","tagged":false,"standard":"pdf-a2b-ua1","enable_links":false}"#,
    ))
    .unwrap();
    assert_eq!(custom.title.as_deref(), Some("Book"));
    assert_eq!(custom.lang.as_deref(), Some("ja"));
    assert!(!custom.tagged);
    assert!(!custom.enable_links);
    assert_eq!(custom.standard, PdfStandard::PdfA2bUa1);

    assert_eq!(parse_pdf_standard("pdf/a-2b").unwrap(), PdfStandard::PdfA2b);
    assert_eq!(parse_pdf_standard("pdf-ua1").unwrap(), PdfStandard::PdfUa1);
    assert!(parse_pdf_standard("pdf-x99").is_err());
    assert!(parse_pdf_options_json(Some("{not-json")).is_err());
}

#[cfg(feature = "cli")]
mod cli_tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        process::Command,
        sync::Arc,
        time::{SystemTime, UNIX_EPOCH},
    };

    use hayro::hayro_syntax::Pdf;

    fn fixture_path(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/typesetting")
            .join(name)
    }

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "sorane-typeset-cli-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fixture_font(path: &str) -> PathBuf {
        std::env::var_os("SORANE_TYPESET_TEST_FONTS")
            .map(PathBuf::from)
            .unwrap_or_else(|| "/usr/share/fonts".into())
            .join(path)
    }

    fn push_test_font_args(cmd: &mut Command) {
        for (flag, path) in [
            ("--font-regular", "truetype/dejavu/DejaVuSans.ttf"),
            ("--font-bold", "truetype/dejavu/DejaVuSans-Bold.ttf"),
            (
                "--font-italic",
                "truetype/dejavu/DejaVuSansMono-Oblique.ttf",
            ),
            (
                "--font-bold-italic",
                "truetype/dejavu/DejaVuSansMono-BoldOblique.ttf",
            ),
            ("--font-mono", "truetype/dejavu/DejaVuSansMono.ttf"),
            ("--font-cjk", "opentype/ipafont-gothic/ipag.ttf"),
        ] {
            cmd.arg(flag).arg(fixture_font(path));
        }
    }

    #[test]
    fn check_reports_layout_errors_and_strict_mode_preserves_the_output() {
        let dir = temp_dir("layout-check");
        let source = dir.join("sample.html");
        let pdf = dir.join("previous.pdf");
        let report = dir.join("report.json");
        fs::write(&pdf, b"previous").unwrap();
        fs::write(&source,"<html lang=ja><style>body {--sorane-characters-per-line:199}</style><p>葛\u{e0100}\u{10fffd}</p><table class='sorane-vertical-comparison'><tr><td>甲</td></tr></table>").unwrap();
        for check in [true, false] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_sorane-typeset"));
            if check {
                cmd.arg("check");
            } else {
                cmd.arg("--strict-layout")
                    .arg("--layout-report")
                    .arg(&report)
                    .arg("-o")
                    .arg(&pdf);
            }
            let output = cmd
                .args(["--profile", "jp-book", "--font-regular"])
                .arg(fixture_font("opentype/ipafont-gothic/ipag.ttf"))
                .arg(&source)
                .output()
                .unwrap();
            assert!(!output.status.success());
            let data: serde_json::Value = serde_json::from_slice(&if check {
                output.stdout
            } else {
                fs::read(&report).unwrap()
            })
            .unwrap();
            assert_eq!(data["profile"], "jp-book");
            let findings = data["diagnostics"].as_array().unwrap();
            for code in [
                "vertical-comparison-fallback",
                "unsupported-ivs",
                "missing-glyph",
                "grid-too-tall",
            ] {
                assert_eq!(
                    findings
                        .iter()
                        .filter(|d| d["code"] == code && d["page"] == 1)
                        .count(),
                    1,
                    "{data}"
                );
            }
            assert_eq!(fs::read(&pdf).unwrap(), b"previous");
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn markdown_and_law_profiles_drive_real_pagination() {
        let dir = temp_dir("profiles");
        let source = dir.join("book.md");
        let law = dir.join("sample.law.json");
        fs::write(
            &source,
            "---\ntypesetting:\n  profile: jp-book\n---\n日本語",
        )
        .unwrap();
        let mut manuscript: serde_json::Value = serde_json::from_str(include_str!(
            "../../../examples/legislation/amendment.law.json"
        ))
        .unwrap();
        manuscript["typesetting"] = serde_json::json!({"profile":"jp-diet-bill"});
        fs::write(&law, serde_json::to_vec(&manuscript).unwrap()).unwrap();
        for (path, name, pages) in [(&source, "jp-book", 1), (&law, "jp-diet-bill", 5)] {
            let output = Command::new(env!("CARGO_BIN_EXE_sorane-typeset"))
                .args(["check", "--font-regular"])
                .arg(fixture_font("opentype/ipafont-gothic/ipag.ttf"))
                .arg(path)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let data: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(data["profile"], name);
            assert_eq!(data["pages"].as_array().unwrap().len(), pages);
            if name == "jp-book" {
                assert!(data["pages"][0]["size_pt"]["width_pt"].as_f64().unwrap() < 430.);
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cli_renders_markdown_to_deterministic_pdf_and_ir_json() {
        let out_dir = temp_dir("md");
        let pdf1 = out_dir.join("book1.pdf");
        let pdf2 = out_dir.join("book2.pdf");
        let ir_json = out_dir.join("book.ir.json");
        let layout_json = out_dir.join("book.layout.json");
        let input = fixture_path("01-horizontal-book.md");

        for (out_path, dump_ir) in [(&pdf1, Some(&ir_json)), (&pdf2, None)] {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_sorane-typeset"));
            push_test_font_args(&mut cmd);
            cmd.args([
                "--page-size",
                "A4",
                "--page-margin",
                "18mm 16mm",
                "--title-page",
                "--inline-footnotes",
                "--sectionize",
                "--target-counter-pages",
                "--title",
                "CLI Horizontal Book",
                "--lang",
                "ja",
                "-o",
                out_path.to_str().unwrap(),
            ]);
            if let Some(ir) = dump_ir {
                cmd.arg("--dump-ir")
                    .arg(ir)
                    .arg("--layout-report")
                    .arg(&layout_json);
            }
            cmd.arg(&input);

            let output = cmd.output().expect("failed to execute sorane-typeset CLI");
            assert!(
                output.status.success(),
                "CLI failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }

        let bytes1 = fs::read(&pdf1).unwrap();
        let bytes2 = fs::read(&pdf2).unwrap();
        assert_eq!(bytes1, bytes2, "CLI PDF output must be byte-identical");

        let parsed = Pdf::new(Arc::new(bytes1)).expect("hayro should parse CLI PDF");
        assert!(parsed.pages().len() >= 2);

        let ir_text = fs::read_to_string(&ir_json).unwrap();
        let ir_val: serde_json::Value = serde_json::from_str(&ir_text).unwrap();
        assert!(
            ir_val["pages"]
                .as_array()
                .is_some_and(|pages| pages.len() >= 2)
        );

        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(layout_json).unwrap()).unwrap();
        assert_eq!(report["pages"][0]["page"], 1);
        assert_eq!(
            report["pages"].as_array().unwrap().len(),
            parsed.pages().len()
        );
        assert_eq!(report["convergence"]["converged"], true);
        assert!(
            report["outlines"]
                .as_array()
                .is_some_and(|entries| !entries.is_empty())
        );

        let _ = fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn strict_layout_reports_unresolved_links_without_writing_pdf() {
        let out_dir = temp_dir("strict-layout");
        let input = out_dir.join("input.html");
        let pdf = out_dir.join("document.pdf");
        let layout = out_dir.join("layout.json");
        fs::write(&input, r##"<html lang="en"><body><h1>Report</h1><p><a href="#missing">Reference</a></p></body></html>"##).unwrap();

        let mut cmd = Command::new(env!("CARGO_BIN_EXE_sorane-typeset"));
        push_test_font_args(&mut cmd);
        let output = cmd
            .arg("--strict-layout")
            .arg("--layout-report")
            .arg(&layout)
            .arg("-o")
            .arg(&pdf)
            .arg(&input)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!pdf.exists());
        assert!(String::from_utf8_lossy(&output.stderr).contains("unresolved PDF link on page 1"));
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(&layout).unwrap()).unwrap();
        assert_eq!(
            report["pages"][0]["unresolved_fragments"],
            serde_json::json!(["missing"])
        );
        let _ = fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn cli_renders_webpub_directory_to_pdf() {
        let out_dir = temp_dir("webpub");
        let webpub_dir = out_dir.join("pub");
        fs::create_dir_all(&webpub_dir).unwrap();
        fs::write(
            webpub_dir.join("style.css"),
            "@page { size: A5; margin: 14mm; } body { font-size: 10pt; }",
        )
        .unwrap();
        fs::write(
            webpub_dir.join("ch1.html"),
            "<!DOCTYPE html><html lang=\"ja\"><head><meta charset=\"utf-8\"></head><body><h1>第1章</h1><p>CLI WebPub 結合テストです。</p></body></html>",
        )
        .unwrap();
        fs::write(
            webpub_dir.join("ch2.html"),
            "<!DOCTYPE html><html lang=\"ja\"><head><meta charset=\"utf-8\"></head><body><h1>第2章</h1><p>ページ番号が連続します。</p></body></html>",
        )
        .unwrap();
        fs::write(
            webpub_dir.join("publication.json"),
            r#"{
  "name": "CLI WebPub Sample",
  "inLanguage": "ja",
  "readingOrder": [
    { "url": "ch1.html", "name": "Chapter 1" },
    { "url": "ch2.html", "name": "Chapter 2" }
  ],
  "resources": [
    { "url": "style.css", "rel": "stylesheet" }
  ]
}"#,
        )
        .unwrap();
        let pdf_path = out_dir.join("webpub.pdf");

        let mut cmd = Command::new(env!("CARGO_BIN_EXE_sorane-typeset"));
        push_test_font_args(&mut cmd);
        cmd.args(["--webpub", "-o", pdf_path.to_str().unwrap()])
            .arg(&webpub_dir);

        let output = cmd.output().expect("failed to execute sorane-typeset CLI");
        assert!(
            output.status.success(),
            "CLI WebPub failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let bytes = fs::read(&pdf_path).unwrap();
        let parsed = Pdf::new(Arc::new(bytes)).expect("hayro should parse WebPub PDF");
        assert!(parsed.pages().len() >= 2);

        let _ = fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn cli_errors_clearly_when_no_fonts_are_specified() {
        let input = fixture_path("01-horizontal-book.md");
        let output = Command::new(env!("CARGO_BIN_EXE_sorane-typeset"))
            .arg(&input)
            .output()
            .expect("failed to execute sorane-typeset CLI");
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("no fonts loaded"),
            "expected helpful missing-fonts message, got: {stderr}"
        );
    }

    #[test]
    fn cli_supports_named_font_family_and_syntax_highlight() {
        let out_dir = temp_dir("named-font-hl");
        let md_path = out_dir.join("code.md");
        let css_path = out_dir.join("fonts.css");
        let pdf_path = out_dir.join("code.pdf");
        let ir_path = out_dir.join("code.ir.json");

        fs::write(
            &md_path,
            "# Heading Title\n\nBody text with custom serif.\n\n```rust\n// sample\nfn greet(n: i32) -> &'static str {\n    \"hello\"\n}\n```\n",
        )
        .unwrap();
        fs::write(
            &css_path,
            "h1 { font-family: \"HeadingSans\", sans-serif; }\np { font-family: \"BookSerif\", serif; }\n",
        )
        .unwrap();

        let mut cmd = Command::new(env!("CARGO_BIN_EXE_sorane-typeset"));
        for (family, path) in [
            ("BookSerif", "truetype/dejavu/DejaVuSerif.ttf"),
            ("HeadingSans:bold", "truetype/dejavu/DejaVuSans-Bold.ttf"),
        ] {
            cmd.arg("--font-family")
                .arg(format!("{family}={}", fixture_font(path).display()));
        }
        for (flag, path) in [
            ("--font-mono", "truetype/dejavu/DejaVuSansMono.ttf"),
            (
                "--font-italic",
                "truetype/dejavu/DejaVuSansMono-Oblique.ttf",
            ),
            ("--font-cjk", "opentype/ipafont-gothic/ipag.ttf"),
        ] {
            cmd.arg(flag).arg(fixture_font(path));
        }
        cmd.args([
            "--extra-css",
            css_path.to_str().unwrap(),
            "--highlight",
            "--dump-ir",
            ir_path.to_str().unwrap(),
            "-o",
            pdf_path.to_str().unwrap(),
        ])
        .arg(&md_path);

        let output = cmd.output().expect("failed to execute sorane-typeset CLI");
        assert!(
            output.status.success(),
            "CLI failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let bytes = fs::read(&pdf_path).unwrap();
        let parsed = Pdf::new(Arc::new(bytes)).expect("hayro should parse CLI PDF");
        assert!(!parsed.pages().is_empty());

        let ir_val: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&ir_path).unwrap()).unwrap();
        let items = ir_val["pages"][0]["items"].as_array().unwrap();
        let find_font_id = |needle: &str| -> Option<u64> {
            items.iter().find_map(|ti| {
                let run = ti["item"].get("TextRun")?;
                let txt = run["text"].as_str()?;
                if txt.contains(needle) {
                    run["font_id"].as_u64()
                } else {
                    None
                }
            })
        };
        assert_eq!(find_font_id("Body text"), Some(3));
        assert_eq!(find_font_id("Heading Title"), Some(4));

        let _ = fs::remove_dir_all(&out_dir);
    }
}
