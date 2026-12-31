// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;
#[cfg(unix)]
use std::os::unix::fs::symlink;
use std::process::Command;

use sorane_mark::{
    Audience, ChunkOptions, CriticMarkup, DiskFenceCache, FenceCache, HeadingIds, LintOptions,
    ProjectConfig, RenderOptions, lint, lint_workspace_with_known_paths, render, render_fence,
};

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn make_temp_dir(name: &str) -> TempDirGuard {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sorane-mark-sec-{name}-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    TempDirGuard(dir)
}

#[test]
fn multibyte_paths_and_roadmap_bounds_do_not_panic() {
    let files = [
        ("第1章.md", "# Chapter 1\n\n[Next](仕様書1.md)\n"),
        ("仕様書1.md", "# Spec 1\n\nOk.\n"),
        ("あa", "# Short\n"),
    ];
    let known = std::collections::HashSet::new();
    let report = lint_workspace_with_known_paths(
        &files,
        &known,
        &RenderOptions::default(),
        &LintOptions::default(),
    )
    .unwrap();
    assert_eq!(report.files.len(), 3);

    let big_roadmap = concat!(
        "```roadmap\n",
        "periods: [Q1, Q2, Q3]\n",
        "lanes:\n",
        "  - name: Core\n",
        "    items:\n",
        "      - label: Launch\n",
        "        start: 4294967295\n",
        "        span: 4294967295\n",
        "```\n",
    );
    let chunks = sorane_mark::chunk(
        big_roadmap,
        &RenderOptions::default(),
        &ChunkOptions {
            expand_structured_fences: true,
            ..ChunkOptions::default()
        },
    )
    .unwrap();
    assert!(!chunks.chunks.is_empty());
}

#[test]
fn svg_validator_blocks_bypasses_and_allows_safe_custom_data_attrs() {
    let non_ascii_attr =
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect あ="1" width="10" height="10"/></svg>"#;
    assert!(render_fence(non_ascii_attr, "svg").unwrap().is_ok());

    let safe_data_attr = r#"<svg xmlns="http://www.w3.org/2000/svg"><rect data-id="1" width="10" height="10"/></svg>"#;
    assert!(render_fence(safe_data_attr, "svg").unwrap().is_ok());

    let repeated_rects = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg"><defs><g id="big">{}</g></defs>{}</svg>"##,
        r#"<rect width="1" height="1"/>"#.repeat(300),
        r##"<use href="#big"/>"##.repeat(60),
    );
    for bad in [
        r#"<?xml-stylesheet type="text/xsl" href="https://evil.org/x.xsl"?><svg xmlns="http://www.w3.org/2000/svg"/>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><div xmlns="http://www.w3.org/1999/xhtml"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><set attributeName="href" to="javascript:alert(1)"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><animate attributeName="x" from="0" to="1"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><feImage href="https://evil.org/a.png"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect style="fill:u\72l(https://evil.org/x)"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><style>@\69mport "https://evil.org/a.css";</style></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect style="background:image-set(url('https://evil.org/a.png') 1x)"/></svg>"#,
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><defs><g id="ok"/></defs><use href="#ok" xlink:href="https://evil.org/bad.svg#x"/></svg>"##,
        r#"<svg xmlns="http://www.w3.org/2000/svg"><image src="javascript:alert(1)"/></svg>"#,
        r#"<svg xmlns="http://www.w3.org/2000/svg" xml:base="https://evil.org/"/>"#,
        &repeated_rects,
    ] {
        assert!(
            render_fence(bad, "svg").unwrap().is_err(),
            "expected err for: {bad}"
        );
    }
}

#[test]
fn publication_includes_isolate_containers_and_bound_expansions() {
    let mut options = RenderOptions {
        audience: Some(Audience::External),
        targets: vec!["slides".into()],
        ..RenderOptions::default()
    };
    options.includes.insert(
        "evil.md".into(),
        "Included note.\n:::\nExposed tail?\n".into(),
    );
    options.includes.insert(
        "unclosed.md".into(),
        ":::only[slides]\nnever closed\n".into(),
    );

    let doc_src = concat!(
        ":::internal-only\n",
        "Secret top\n",
        "::: include evil.md\n",
        "SECRET_AFTER_INCLUDE\n",
        ":::\n",
    );
    let rendered = render(doc_src, &options).unwrap();
    assert!(
        !rendered.html.contains("SECRET_AFTER_INCLUDE"),
        "{}",
        rendered.html
    );
    assert!(
        !rendered.html.contains("Included note."),
        "{}",
        rendered.html
    );

    let err = render("::: include unclosed.md\n", &options).unwrap_err();
    assert!(err.message.contains("unclosed"), "{}", err.message);

    // Oversized front matter inside repeated empty-body include triggers MAX_INCLUDE_BYTES.
    let mut big_fm_opts = RenderOptions::default();
    let big_fm = format!("---\npad: \"{}\"\n---\n", "x".repeat(600_000));
    big_fm_opts.includes.insert("heavy.md".into(), big_fm);
    let many_heavy = "{{include:heavy.md}}\n".repeat(10);
    assert!(render(&many_heavy, &big_fm_opts).is_err());

    // Over 256 include calls hits MAX_INCLUDE_CALLS.
    let mut call_opts = RenderOptions::default();
    call_opts.includes.insert("tiny.md".into(), "ok".into());
    let many_calls = "{{include:tiny.md}} ".repeat(260);
    assert!(render(&many_calls, &call_opts).is_err());
}

#[test]
fn highlight_linenos_cap_and_markdown_linear_scan() {
    let pathological = format!("```markdown\n{}\n```\n", "[x](".repeat(25_000));
    let opts = RenderOptions {
        highlight_code: true,
        ..RenderOptions::default()
    };
    let doc = render(&pathological, &opts).unwrap();
    assert!(doc.html.contains("language-markdown"));

    let big_lines = format!(
        "```rust linenos=true\n{}\n```\n",
        "let x = 1;\n".repeat(8_200)
    );
    let doc_big = render(&big_lines, &opts).unwrap();
    assert!(!doc_big.html.contains("class=\"hl-line\""));
}

#[test]
fn sheet_depth_limit_and_unsafe_image_urls_are_rejected() {
    let mut nested = "cols:\n  - title: leaf\n".to_owned();
    for depth in 0..12 {
        nested = format!(
            "rows:\n  - cols:\n      - title: d{depth}\n        {}",
            nested.replace('\n', "\n        ")
        );
    }
    assert!(render_fence(&nested, "sheet").unwrap().is_err());

    let xss_sheet = "cols:\n  - image: javascript:alert(1)\n";
    assert!(render_fence(xss_sheet, "sheet").unwrap().is_err());

    let xss_annotated = "src: javascript:alert(1)\ncallouts: []\n";
    assert!(
        render_fence(xss_annotated, "annotated-image")
            .unwrap()
            .is_err()
    );
}

#[test]
fn project_config_profiles_override_back_to_defaults() {
    let toml = r#"
[options]
heading_ids = "docs"
critic_markup = "preserve"
highlight_code = true
preserve_speaker_notes = true
targets = ["internal"]

[lint]
include_render_diagnostics = false
check_fences = false

[standalone]
print_styles = false

[chunks]
max_heading_level = 2
include_code_in_text = false
overlap_chars = 64

[profiles.reset.options]
heading_ids = "sites"
critic_markup = "accept"
highlight_code = false
preserve_speaker_notes = false
targets = []

[profiles.reset.lint]
include_render_diagnostics = true
check_fences = true

[profiles.reset.standalone]
print_styles = true

[profiles.reset.chunks]
max_heading_level = 6
include_code_in_text = true
overlap_chars = 0
"#;
    let cfg = ProjectConfig::from_toml(toml).unwrap();
    let resolved = cfg.resolve_profile("reset").unwrap();
    let opts = resolved.options.unwrap();
    assert_eq!(opts.heading_ids, HeadingIds::Sites);
    assert_eq!(opts.critic_markup, CriticMarkup::Accept);
    assert!(!opts.highlight_code);
    assert!(!opts.preserve_speaker_notes);
    assert!(opts.targets.is_empty());

    let l = resolved.lint.unwrap();
    assert!(l.include_render_diagnostics);
    assert!(l.check_fences);

    let s = resolved.standalone.unwrap();
    assert!(s.print_styles);

    let c = resolved.chunks.unwrap();
    assert_eq!(c.max_heading_level, 6);
    assert!(c.include_code_in_text);
    assert_eq!(c.overlap_chars, 0);
}

#[test]
fn secret_lint_reports_all_include_matches_and_skips_synthetic_redactions() {
    let mut opts = RenderOptions {
        audience: Some(Audience::External),
        includes: BTreeMap::from([(
            "keys.md".into(),
            "k1: ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nk2: ghp_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb\n"
                .into(),
        )]),
        ..RenderOptions::default()
    };
    opts.vars
        .insert("fake".into(), serde_json::json!("REDACTED"));

    let src = concat!(
        "::: include keys.md\n",
        "Safe: [redacted: super_secret_token]\n",
        "Var: {{vars.fake}}\n",
    );
    let lint_opts = LintOptions {
        custom_secret_patterns: vec!["REDACTED".into()],
        ..LintOptions::default()
    };
    let report = lint(src, &opts, &lint_opts).unwrap();
    let secrets: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.rule == "potential-secret")
        .collect();
    // 2 GitHub tokens from include + 1 from {{vars.fake}}, NOT [redacted: ...].
    assert_eq!(secrets.len(), 3, "{secrets:?}");
}

#[cfg(unix)]
#[test]
fn disk_fence_cache_and_cli_reject_symlinks_and_path_escapes() {
    let tmp = make_temp_dir("fs-hardening");
    let root = &tmp.0;

    // 1) DiskFenceCache rejects symlink entries.
    let cache_dir = root.join("cache");
    let mut cache = DiskFenceCache::open(&cache_dir).unwrap();
    let target_file = root.join("outside.txt");
    std::fs::write(&target_file, "SECRET").unwrap();
    let shard = cache_dir.join("ab");
    std::fs::create_dir_all(&shard).unwrap();
    symlink(&target_file, shard.join("abcdef")).unwrap();
    assert!(cache.get("abcdef").is_none());

    // 2) CLI upward config search stops at .git and blocks ../ escape in config theme.
    let outer = root.join("outer");
    let repo = outer.join("repo");
    let sub = repo.join("sub");
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(
        outer.join("sorane-mark.toml"),
        "[options]\nheading_ids = \"docs\"\n",
    )
    .unwrap();
    let doc = sub.join("doc.md");
    std::fs::write(&doc, "# Top\n\n## A - B\n").unwrap();
    let cli = env!("CARGO_BIN_EXE_sorane-render");
    let out = Command::new(cli).arg(&doc).output().unwrap();
    assert!(out.status.success());
    let html = String::from_utf8(out.stdout).unwrap();
    assert!(
        html.contains(r#"id="a-b""#),
        "upward search crossed .git: {html}"
    );

    let escape_cfg = repo.join("sorane-mark.toml");
    std::fs::write(root.join("outside.yaml"), "colors:\n  surface: '#111111'\n").unwrap();
    std::fs::write(&escape_cfg, "theme = \"../../outside.yaml\"\n").unwrap();
    let escape_out = Command::new(cli)
        .args(["--config"])
        .arg(&escape_cfg)
        .arg(&doc)
        .output()
        .unwrap();
    assert!(!escape_out.status.success());
}

#[cfg(feature = "standard-fences")]
#[test]
fn diagrams_and_ascii_fences_handle_many_themes_and_boundaries() {
    let gantt = "gantt\nsection A\nTask 1 : a1, 2026-01-01, 5d\n";
    for i in 0..70 {
        let hex = format!("#{:02x}{:02x}{:02x}", i, 255 - i, (i * 3) % 255);
        let theme = sorane_mark::Theme::from_yaml(&format!(
            "colors:\n  surface: '{hex}'\n  primary: '#2563eb'\n"
        ))
        .unwrap();
        assert!(
            sorane_mark::render_fence_with_theme(gantt, "mermaid", &theme)
                .unwrap()
                .is_ok()
        );
    }
    let _ = render_fence("0-7: Flag\n8-15: Len\\", "packet");
    let _ = render_fence("x\n", "structurizr");
}

#[cfg(feature = "calendars")]
#[test]
fn calendar_blocks_vtimezone_granularity_and_huge_recurrence_spans() {
    let bad_tz = concat!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:Test\n",
        "BEGIN:VTIMEZONE\nTZID:Evil\nBEGIN:STANDARD\n",
        "DTSTART:20260101T000000\nTZOFFSETFROM:+0000\nTZOFFSETTO:+0000\n",
        "RRULE:FREQ=SECONDLY;COUNT=10\n",
        "END:STANDARD\nEND:VTIMEZONE\n",
        "BEGIN:VEVENT\nUID:1\nDTSTAMP:20261201T000000Z\nDTSTART;TZID=Evil:20261201T010000\n",
        "SUMMARY:X\nEND:VEVENT\nEND:VCALENDAR\n",
    );
    assert!(
        render_fence(bad_tz, "icalendar preview from=2026-12-01 to=2026-12-31")
            .unwrap()
            .is_err()
    );

    let huge_daily = concat!(
        "BEGIN:VCALENDAR\nVERSION:2.0\nPRODID:Test\nBEGIN:VEVENT\n",
        "UID:1\nDTSTAMP:20261201T000000Z\nDTSTART:19000101T000000Z\n",
        "RRULE:FREQ=DAILY\nSUMMARY:X\nEND:VEVENT\nEND:VCALENDAR\n",
    );
    assert!(
        render_fence(
            huge_daily,
            "icalendar preview from=2026-12-01 to=2026-12-31"
        )
        .unwrap()
        .is_err()
    );
}

#[cfg(feature = "browser-mockups")]
#[test]
fn browser_html_mockup_rejects_scripts_svg_and_external_css() {
    for bad in [
        "<script>alert(1)</script><main>hi</main>",
        "<main><svg xmlns=\"http://www.w3.org/2000/svg\"/></main>",
        "<img src=\"data:image/svg+xml,<svg/>\">",
        "<a href=\"javascript:alert(1)\">x</a>",
        "<style>@import url(https://evil.org/x.css);</style><main>x</main>",
        "<div style=\"background:u\\72l(https://evil.org/x)\">x</div>",
    ] {
        assert!(render_fence(bad, "browser html").unwrap().is_err(), "{bad}");
    }
}

#[cfg(feature = "specifications")]
#[test]
fn spec_fences_enforce_bounds_security_and_masking() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};

    // 1) JWT: multibyte crash guard + sub/alg/typ/jwk redaction + jwks secret key protection
    assert!(render_fence("あああ", "jwt preview").unwrap().is_err());
    let hdr = URL_SAFE_NO_PAD.encode(
        br#"{"alg":"RS256","typ":"JWT","jwk":{"kty":"RSA","kid":"k1","n":"abc","d":"PRIVATE_D"}}"#,
    );
    let pld = URL_SAFE_NO_PAD
        .encode(br#"{"sub":"user-42","exp":9223372036854775807,"iat":-9223372036854775808}"#);
    let jwt_html = render_fence(
        &format!("{hdr}.{pld}.sig"),
        "jwt preview redact=sub,alg,typ layout=tree source=full",
    )
    .unwrap()
    .unwrap();
    assert!(!jwt_html.contains("user-42"), "{jwt_html}");
    assert!(!jwt_html.contains("PRIVATE_D"), "{jwt_html}");

    let jwks = r#"{"keys":[{"kty":"oct","kid":"s1","k":"TOP_SECRET_KEY"}]}"#;
    let jwks_html = render_fence(jwks, "jwks preview source=full")
        .unwrap()
        .unwrap();
    assert!(!jwks_html.contains("TOP_SECRET_KEY"), "{jwks_html}");

    // 2) OpenAPI exponential $ref DAG terminates and avoids massive schema explosion
    let mut schemas = serde_json::Map::new();
    schemas.insert("N0".into(), serde_json::json!({"type": "string"}));
    for i in 1..=28 {
        let prev = format!("#/components/schemas/N{}", i - 1);
        schemas.insert(
            format!("N{i}"),
            serde_json::json!({
                "oneOf": [{"$ref": prev}, {"$ref": format!("#/components/schemas/N{}", i - 1)}]
            }),
        );
    }
    let openapi_dag = serde_json::json!({
        "openapi": "3.0.3",
        "info": {"title": "DAG", "version": "1"},
        "paths": {"/x": {"get": {"operationId": "getX", "responses": {"200": {"description": "ok", "content": {"application/json": {"schema": {"$ref": "#/components/schemas/N28"}}}}}}}},
        "components": {"schemas": schemas}
    });
    assert!(
        render_fence(&openapi_dag.to_string(), "openapi")
            .unwrap()
            .is_ok()
    );

    // 3) JSON Patch ancestor->descendant move/copy rejected + exponential copy bomb capped + move self missing rejected
    let patch_move_cycle = serde_json::json!({
        "target": {"a": {"b": 1}},
        "patch": [{"op": "move", "from": "/a", "path": "/a/child"}]
    });
    assert!(
        render_fence(&patch_move_cycle.to_string(), "json-patch preview")
            .unwrap()
            .is_err()
    );
    let patch_copy_cycle = serde_json::json!({
        "target": {"a": {"b": 1}},
        "patch": [{"op": "copy", "from": "/a", "path": "/a/child"}]
    });
    let patch_copy_cycle_html = render_fence(&patch_copy_cycle.to_string(), "json-patch preview")
        .unwrap()
        .unwrap();
    assert!(
        patch_copy_cycle_html.contains("Simulation failed:"),
        "{patch_copy_cycle_html}"
    );
    let mut bomb_ops = Vec::new();
    for i in 1..=12 {
        bomb_ops.push(serde_json::json!({"op": "add", "path": format!("/a{i}"), "value": []}));
        bomb_ops.push(serde_json::json!({
            "op": "copy",
            "from": format!("/a{}", i - 1),
            "path": format!("/a{i}/-")
        }));
        bomb_ops.push(serde_json::json!({
            "op": "copy",
            "from": format!("/a{}", i - 1),
            "path": format!("/a{i}/-")
        }));
    }
    let patch_copy_bomb = serde_json::json!({
        "target": {"a0": [1, 2, 3, 4, 5, 6, 7, 8]},
        "patch": bomb_ops
    });
    let patch_copy_bomb_html = render_fence(&patch_copy_bomb.to_string(), "json-patch preview")
        .unwrap()
        .unwrap();
    assert!(
        patch_copy_bomb_html.contains("Simulation failed:"),
        "{patch_copy_bomb_html}"
    );
    let patch_move_missing = serde_json::json!({
        "target": {},
        "patch": [{"op": "move", "from": "/missing", "path": "/missing"}]
    });
    let patch_move_missing_html =
        render_fence(&patch_move_missing.to_string(), "json-patch preview")
            .unwrap()
            .unwrap();
    assert!(
        patch_move_missing_html.contains("Simulation failed:"),
        "{patch_move_missing_html}"
    );

    // 4) GraphQL deep nested type list rejected cleanly
    let deep_gql = format!(
        "type Query {{ f: {}Int{} }}",
        "[".repeat(64),
        "]".repeat(64)
    );
    assert!(render_fence(&deep_gql, "graphql preview").unwrap().is_err());

    // 5) Law deep XML text does not stack overflow & >1024 empty articles rejected
    let deep_xml = format!(
        "<Law><LawBody><Article Num=\"1\"><Paragraph Num=\"1\"><ParagraphSentence>{}text{}</ParagraphSentence></Paragraph></Article></LawBody></Law>",
        "<Sentence>".repeat(128),
        "</Sentence>".repeat(128),
    );
    assert!(render_fence(&deep_xml, "egov-law preview").unwrap().is_ok());
    let many_articles = format!(
        "articles:\n{}",
        (0..1030)
            .map(|i| format!("  - title: Art {i}\n"))
            .collect::<String>()
    );
    assert!(
        render_fence(&many_articles, "law-provision preview")
            .unwrap()
            .is_err()
    );

    // 6) Config hyphenated/dotted keys, systemd mid-quoted env, HAR default masking
    let dotenv_html = render_fence("api-key=secret_1\ndb.password=secret_2\n", "dotenv preview")
        .unwrap()
        .unwrap();
    assert!(
        !dotenv_html.contains("secret_1") && !dotenv_html.contains("secret_2"),
        "{dotenv_html}"
    );

    let unit = "[Service]\nExecStart=/bin/app\nEnvironment=API_KEY=\"secret with spaces\" FLAG='safe value'\n";
    let unit_html = render_fence(unit, "systemd preview").unwrap().unwrap();
    assert!(!unit_html.contains("secret with spaces"), "{unit_html}");
    assert!(unit_html.contains("FLAG='safe value'"), "{unit_html}");

    let har = r#"{
      "log": {
        "entries": [{
          "request": {
            "method": "GET",
            "url": "https://user:pass123@api.example.org/v1?token=tok123&page=2",
            "headers": [{"name": "Authorization", "value": "Bearer xyz"}]
          },
          "response": {
            "status": 200,
            "headers": [{"name": "Set-Cookie", "value": "sid=abc"}]
          }
        }]
      }
    }"#;
    let har_masked = render_fence(har, "har preview").unwrap().unwrap();
    assert!(!har_masked.contains("pass123"));
    assert!(!har_masked.contains("tok123"));
    assert!(!har_masked.contains("Bearer xyz"));
    assert!(!har_masked.contains("sid=abc"));
    let har_unmasked = render_fence(har, "har preview mask=false")
        .unwrap()
        .unwrap();
    assert!(har_unmasked.contains("Bearer xyz"));

    // 7) Spec row caps: SQL empty tables, table-schema keys, compose networks/volumes, metrics families
    let many_sql = "CREATE TABLE t ();\n".repeat(1030);
    assert!(render_fence(&many_sql, "sql-ddl").unwrap().is_err());

    let many_compose_nets = format!(
        "services:\n  web:\n    image: nginx\nnetworks:\n{}",
        (0..1030)
            .map(|i| format!("  n{i}: {{}}\n"))
            .collect::<String>()
    );
    assert!(
        render_fence(&many_compose_nets, "docker-compose preview")
            .unwrap()
            .is_err()
    );

    let many_metrics = (0..1030)
        .map(|i| format!("# HELP m_{i} desc\n# TYPE m_{i} counter\n"))
        .collect::<String>();
    assert!(
        render_fence(&many_metrics, "openmetrics preview")
            .unwrap()
            .is_err()
    );
}

#[cfg(feature = "lsp")]
#[test]
fn lsp_rejects_requests_after_shutdown() {
    use std::io::{BufRead, BufReader, BufWriter, Write};
    use std::process::Stdio;

    let mut child = Command::new(env!("CARGO_BIN_EXE_sorane-lsp"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = BufWriter::new(child.stdin.take().unwrap());
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let send = |w: &mut BufWriter<_>, val: serde_json::Value| {
        let b = serde_json::to_vec(&val).unwrap();
        write!(w, "Content-Length: {}\r\n\r\n", b.len()).unwrap();
        w.write_all(&b).unwrap();
        w.flush().unwrap();
    };
    let read = |r: &mut BufReader<_>| -> serde_json::Value {
        let mut len = 0usize;
        let mut line = String::new();
        loop {
            line.clear();
            assert!(r.read_line(&mut line).unwrap() > 0);
            let t = line.trim_end_matches(['\r', '\n']);
            if t.is_empty() {
                break;
            }
            if let Some((k, v)) = t.split_once(':')
                && k.eq_ignore_ascii_case("Content-Length")
            {
                len = v.trim().parse().unwrap();
            }
        }
        let mut buf = vec![0u8; len];
        std::io::Read::read_exact(r, &mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    };

    send(
        &mut stdin,
        serde_json::json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
    );
    let _ = read(&mut stdout);
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc":"2.0","id":2,"method":"shutdown"}),
    );
    let _ = read(&mut stdout);
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc":"2.0","id":3,"method":"hover","params":{}}),
    );
    let post_shutdown = read(&mut stdout);
    assert_eq!(post_shutdown["error"]["code"], -32600);
    send(
        &mut stdin,
        serde_json::json!({"jsonrpc":"2.0","method":"exit"}),
    );
    let _ = child.wait();
}

#[test]
fn xml_nesting_depth_and_gpx_canonicalization_are_enforced() {
    let deep_svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{}<rect width="1" height="1"/>{}</svg>"#,
        "<g>".repeat(300),
        "</g>".repeat(300),
    );
    assert!(
        render_fence(&deep_svg, "svg").unwrap().is_err(),
        "deeply nested SVG (>256) must be rejected"
    );
    assert_eq!(sorane_mark::parse_svg_dimensions(&deep_svg), (None, None));

    #[cfg(feature = "maps")]
    {
        let gpx_with_dtd = concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<!DOCTYPE gpx [<!ENTITY xxe SYSTEM "file:///etc/passwd">]>"#,
            r#"<gpx version="1.1" creator="test"><wpt lat="35.68" lon="139.76"><name>&xxe;</name></wpt></gpx>"#,
        );
        assert!(
            render_fence(gpx_with_dtd, "gpx preview view=map")
                .unwrap()
                .is_err(),
            "GPX with DOCTYPE must be rejected"
        );

        let gpx_with_comment = concat!(
            r#"<?xml version="1.0" encoding="UTF-8"?>"#,
            r#"<!-- benign comment -->"#,
            r#"<gpx version="1.1" creator="test" xmlns="http://www.topografix.com/GPX/1/1">"#,
            r#"<wpt lat="35.6812" lon="139.7671"><name>Tokyo</name><ele>10</ele></wpt>"#,
            r#"</gpx>"#,
        );
        let rendered = render_fence(gpx_with_comment, "gpx preview view=map").unwrap();
        assert!(
            rendered.is_ok(),
            "canonicalized valid GPX should render cleanly: {rendered:?}"
        );
    }
}

#[test]
fn v1_hardening_bounds_feel_x509_ssh_ebnf_and_frontmatter_vars() {
    // 1. Deeply nested FEEL `not(not(...))` must not overflow the stack
    let nested_feel = format!("{}1{}", "not(".repeat(512), ")".repeat(512));
    let decision_md = format!(
        "```decision\nname: Deep\nhitPolicy: FIRST\ninputs: [x]\noutputs: [y]\nrules:\n  - when: [\"{nested_feel}\"]\n    then: [\"ok\"]\n```\n"
    );
    let _ = render(&decision_md, &RenderOptions::default());

    // 2. Multi-byte UTF-8 inside X.509 ASN.1 UTCTime/GeneralizedTime must not panic
    // DER: SEQUENCE { UTCTime("あああああ") }
    let bad_time_bytes = "あああああ".as_bytes(); // 15 bytes (> 12 bytes, non-ASCII)
    let mut inner = vec![0x17, bad_time_bytes.len() as u8];
    inner.extend_from_slice(bad_time_bytes);
    let mut der = vec![0x30, inner.len() as u8];
    der.extend_from_slice(&inner);
    let b64 = {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in der.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = chunk.get(1).copied().map(u32::from).unwrap_or(0);
            let b2 = chunk.get(2).copied().map(u32::from).unwrap_or(0);
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
            out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 0x3f) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 0x3f) as usize] as char
            } else {
                '='
            });
        }
        out
    };
    let pem = format!("-----BEGIN CERTIFICATE-----\n{b64}\n-----END CERTIFICATE-----\n");
    let _ = render_fence(&pem, "x509 preview");

    // 3. Fullwidth Unicode whitespace in ssh-config key/value must not panic
    #[cfg(feature = "spec-core")]
    {
        let ssh_src = "Host prod\n  HostName\u{3000}10.0.0.1\n  User\u{3000}deploy\n";
        let ssh_html = render_fence(ssh_src, "ssh-config preview")
            .unwrap()
            .expect("ssh-config with fullwidth space should render cleanly");
        assert!(ssh_html.contains("10.0.0.1"));
    }

    // 4. Thousands of consecutive EBNF postfix operators must fail gracefully without stack overflow
    #[cfg(feature = "grammars")]
    {
        let ebnf_bomb = format!("r = \"a\"{};", "*".repeat(5000));
        let ebnf_res = render_fence(&ebnf_bomb, "ebnf preview").unwrap();
        assert!(
            ebnf_res.is_err(),
            "excessive EBNF postfix nesting should be rejected"
        );
    }

    // 5. Front-matter variable expansion exceeding 1 MiB must be rejected in resolve_markdown
    let big_val = "A".repeat(4096);
    let repeats = "{{vars.big}}".repeat(300); // > 1.2 MiB
    let fm_bomb =
        format!("---\nvars:\n  big: \"{big_val}\"\ntitle: \"{repeats}\"\n---\n\n# Body\n");
    let resolved = sorane_mark::resolve_markdown(
        &fm_bomb,
        &RenderOptions::default(),
        &sorane_mark::ResolveOptions {
            include_front_matter: true,
            expand_front_matter_vars: true,
            ..sorane_mark::ResolveOptions::default()
        },
    );
    assert!(
        resolved.is_err(),
        "front-matter variable expansion > 1 MiB must be rejected"
    );

    // 6. Custom secret regex patterns > 64 must be rejected by lint
    let lint_opts = LintOptions {
        custom_secret_patterns: (0..65).map(|i| format!("SECRET_{i}_[0-9]+")).collect(),
        ..LintOptions::default()
    };
    assert!(
        lint("# Hello\n", &RenderOptions::default(), &lint_opts).is_err(),
        "> 64 custom secret patterns must be rejected"
    );
}

#[cfg(feature = "spec-core")]
#[test]
fn source_full_and_source_layout_redact_secrets_by_default() {
    let secret = "SuperSecretValue9876543210";

    let cases: &[(&str, String)] = &[
        (
            "dotenv preview source=full",
            format!("API_TOKEN={secret}\n"),
        ),
        (
            "dotenv preview layout=source",
            format!("API_TOKEN={secret}\n"),
        ),
        (
            "ini preview source=full",
            format!("[auth]\npassword = {secret}\n"),
        ),
        (
            "properties preview source=full",
            format!("db.password={secret}\n"),
        ),
        (
            "gitlab-ci preview source=full",
            format!(
                "stages: [deploy]\ndeploy_job:\n  stage: deploy\n  variables:\n    API_SECRET: \"{secret}\"\n  script: [\"echo ok\"]\n"
            ),
        ),
        (
            "gitlab-ci preview layout=diagram source=full",
            format!(
                "stages: [deploy]\ndeploy_job:\n  stage: deploy\n  variables:\n    API_SECRET: \"{secret}\"\n  script: [\"echo ok\"]\n"
            ),
        ),
        (
            "k8s preview source=full",
            format!(
                "apiVersion: v1\nkind: Secret\nmetadata:\n  name: app-secret\nstringData:\n  token: \"{secret}\"\n"
            ),
        ),
        (
            "docker-compose preview source=full",
            format!(
                "services:\n  api:\n    image: alpine:3.20\n    environment:\n      DB_PASSWORD: \"{secret}\"\n"
            ),
        ),
        (
            "dockerfile preview source=full",
            format!("FROM alpine:3.20\nENV API_KEY={secret}\n"),
        ),
        (
            "systemd preview source=full",
            format!("[Service]\nExecStart=/usr/bin/app\nEnvironment=API_SECRET={secret}\n"),
        ),
        (
            "har preview source=full",
            format!(
                r#"{{"log":{{"entries":[{{"request":{{"method":"GET","url":"https://example.com","headers":[{{"name":"Authorization","value":"Bearer {secret}"}}]}},"response":{{"status":200}}}}]}}}}"#
            ),
        ),
        (
            "tfplan preview source=full",
            format!(
                r#"{{"resource_changes":[{{"address":"aws_secretsmanager_secret_version.x","type":"aws_secretsmanager_secret_version","change":{{"actions":["create"],"after":{{"secret_string":"{secret}"}},"after_sensitive":{{"secret_string":true}}}}}}]}}"#
            ),
        ),
    ];

    for (info, src) in cases {
        let html = render_fence(src, info)
            .unwrap()
            .unwrap_or_else(|e| panic!("failed to render {info}: {e}"));
        assert!(
            !html.contains(secret),
            "secret leaked in `{info}` HTML output:\n{html}"
        );
    }

    // Explicit opt-out `mask=false` still allows inspecting raw source
    let unmasked = render_fence(
        &format!("API_TOKEN={secret}\n"),
        "dotenv preview source=full mask=false",
    )
    .unwrap()
    .unwrap();
    assert!(unmasked.contains(secret));
}

#[cfg(unix)]
#[test]
fn batch_render_rejects_symlink_escape_inside_output_dir() {
    let dir = make_temp_dir("batch-symlink");
    let src_dir = dir.0.join("docs");
    let sub_src = src_dir.join("nested");
    let out_dir = dir.0.join("out");
    let outside = dir.0.join("outside");
    std::fs::create_dir_all(&sub_src).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(sub_src.join("page.md"), "# Hello\n").unwrap();
    symlink(&outside, out_dir.join("nested")).unwrap();

    let status = Command::new(env!("CARGO_BIN_EXE_sorane-render"))
        .args([
            "--no-config",
            "--out-dir",
            out_dir.to_str().unwrap(),
            src_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run sorane-render");
    assert!(
        !status.status.success(),
        "batch render must refuse writing through symlinked output subdirectory"
    );
    assert!(
        !outside.join("page.html").exists(),
        "file must not be written outside out-dir via symlink"
    );
}

#[cfg(feature = "spec-core")]
#[test]
fn dotenv_ai_markdown_and_rag_chunks_mask_secrets_by_default() {
    let md = "# Config\n\n```dotenv preview\nAPP_ENV=prod\nAPI_TOKEN=sorane_demo_secret_token_0011223344\n```\n";
    let ai = sorane_mark::export_ai_markdown(
        md,
        &RenderOptions::default(),
        &sorane_mark::AiMarkdownOptions::default(),
    )
    .expect("export ai markdown");
    assert!(ai.markdown.contains("APP_ENV=prod"));
    assert!(
        !ai.markdown.contains("sorane_demo_secret_token_0011223344"),
        "AI Markdown leaked dotenv secret: {}",
        ai.markdown
    );

    let chunk_opts = sorane_mark::ChunkOptions {
        expand_structured_fences: true,
        ..sorane_mark::ChunkOptions::default()
    };
    let doc = sorane_mark::chunk(md, &RenderOptions::default(), &chunk_opts).expect("chunk");
    assert!(!doc.chunks.is_empty());
    for chunk in &doc.chunks {
        assert!(
            !chunk.text.contains("sorane_demo_secret_token_0011223344"),
            "RAG chunk text leaked dotenv secret: {}",
            chunk.text
        );
    }
}

#[cfg(feature = "spec-core")]
#[test]
fn all_secret_fences_mask_in_ai_markdown_and_rag_chunks() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "ini",
            "```ini preview\n[db]\nhost = db.internal\npassword = sorane_demo_ini_pw_1001\n```\n",
            "sorane_demo_ini_pw_1001",
        ),
        (
            "properties",
            "```properties preview\napp.name=portal\ndb.password=sorane_demo_prop_pw_1002\n```\n",
            "sorane_demo_prop_pw_1002",
        ),
        (
            "wireguard",
            "```wireguard preview\n[Interface]\nPrivateKey = soraneDemoWgPrivKey00000000000000000000000=\nAddress = 10.0.0.1/24\n```\n",
            "soraneDemoWgPrivKey00000000000000000000000=",
        ),
        (
            "pem",
            "```pem preview\n-----BEGIN PRIVATE KEY-----\nMIIBVQIBADANBgkqhkiG9w0BAQEFAASCAT8wggE7AgEAAkEAsoraneDemoKey1004\n-----END PRIVATE KEY-----\n```\n",
            "soraneDemoKey1004",
        ),
        (
            "gitlab-ci",
            "```gitlab-ci preview\nvariables:\n  DEPLOY_TOKEN: sorane_demo_gitlab_tok_1005\nbuild:\n  script:\n    - echo ok\n```\n",
            "sorane_demo_gitlab_tok_1005",
        ),
        (
            "k8s",
            "```k8s preview\napiVersion: v1\nkind: Secret\nmetadata:\n  name: app-creds\nstringData:\n  db_password: sorane_demo_k8s_pw_1006\n```\n",
            "sorane_demo_k8s_pw_1006",
        ),
        (
            "docker-compose",
            "```docker-compose preview\nservices:\n  api:\n    image: alpine:3.20\n    environment:\n      API_SECRET: sorane_demo_compose_sec_1007\n```\n",
            "sorane_demo_compose_sec_1007",
        ),
        (
            "dockerfile",
            "```dockerfile preview\nFROM alpine:3.20\nENV API_SECRET=sorane_demo_docker_sec_1008\nRUN echo ok\n```\n",
            "sorane_demo_docker_sec_1008",
        ),
        (
            "systemd",
            "```systemd preview\n[Unit]\nDescription=Demo\n[Service]\nEnvironment=API_SECRET=sorane_demo_systemd_sec_1009\nExecStart=/usr/bin/demo\n```\n",
            "sorane_demo_systemd_sec_1009",
        ),
        (
            "tfplan",
            "```tfplan preview\n{\"resource_changes\":[{\"address\":\"aws_ssm_parameter.db\",\"change\":{\"actions\":[\"create\"],\"after\":{\"value\":\"sorane_demo_tf_sec_1010\"},\"after_sensitive\":{\"value\":true}}}]}\n```\n",
            "sorane_demo_tf_sec_1010",
        ),
        (
            "har",
            "```har preview\n{\"log\":{\"version\":\"1.2\",\"entries\":[{\"request\":{\"method\":\"GET\",\"url\":\"https://example.org/api\",\"headers\":[{\"name\":\"Authorization\",\"value\":\"Bearer sorane_demo_har_tok_1011\"}]},\"response\":{\"status\":200,\"headers\":[]}}]}}\n```\n",
            "sorane_demo_har_tok_1011",
        ),
        (
            "jwks",
            "```jwks preview\n{\"keys\":[{\"kty\":\"oct\",\"kid\":\"k1\",\"k\":\"sorane_demo_jwk_priv_1012\"}]}\n```\n",
            "sorane_demo_jwk_priv_1012",
        ),
    ];

    let render_opts = RenderOptions::default();
    let ai_opts = sorane_mark::AiMarkdownOptions::default();
    let chunk_opts = sorane_mark::ChunkOptions {
        expand_structured_fences: true,
        ..sorane_mark::ChunkOptions::default()
    };

    for &(name, fence_md, secret) in cases {
        let md = format!("# {name}\n\n{fence_md}");
        let ai = sorane_mark::export_ai_markdown(&md, &render_opts, &ai_opts)
            .unwrap_or_else(|e| panic!("export_ai_markdown failed for {name}: {e}"));
        assert!(
            !ai.markdown.contains(secret),
            "AI Markdown leaked secret for {name} fence:\n{}",
            ai.markdown
        );

        let chunked = sorane_mark::chunk(&md, &render_opts, &chunk_opts)
            .unwrap_or_else(|e| panic!("chunk failed for {name}: {e}"));
        assert!(!chunked.chunks.is_empty(), "{name} produced no chunks");
        for c in &chunked.chunks {
            assert!(
                !c.text.contains(secret),
                "RAG chunk text leaked secret for {name} fence:\n{}",
                c.text
            );
        }
    }
}
