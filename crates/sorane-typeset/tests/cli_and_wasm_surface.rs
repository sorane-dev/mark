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

    fn push_test_font_args(cmd: &mut Command) {
        cmd.args([
            "--font-regular",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "--font-bold",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
            "--font-italic",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Oblique.ttf",
            "--font-bold-italic",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-BoldOblique.ttf",
            "--font-mono",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "--font-cjk",
            "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
        ]);
    }

    #[test]
    fn cli_renders_markdown_to_deterministic_pdf_and_ir_json() {
        let out_dir = temp_dir("md");
        let pdf1 = out_dir.join("book1.pdf");
        let pdf2 = out_dir.join("book2.pdf");
        let ir_json = out_dir.join("book.ir.json");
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
                cmd.args(["--dump-ir", ir.to_str().unwrap()]);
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
}
