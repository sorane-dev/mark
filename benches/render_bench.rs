// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{fmt::Write as _, hint::black_box, sync::Mutex, thread, time::Instant};

use sorane_mark::{
    LintOptions, MemoryFenceCache, RenderExtensions, RenderOptions, Renderer, SpecSuiteAttachment,
    SpecSuiteManifest, StandaloneOptions, Theme, TypstExportOptions, analyze, build_spec_graph,
    export_typst, extract_specs, lint, parse_document, render, render_standalone_with_theme_pair,
};

#[cfg(feature = "diagrams")]
use sorane_mark::{DiskFenceCache, render_with_extensions};

const MIXED_DOC: &str = r#"---
title: 手続き案内
design_system: dads
---

# 手続き案内 {#intro}

{申請|しんせい}には本人確認書類が必要です。

> [!NOTE]
> 受付時間は平日 9:00 から 17:00 までです。

| 項目 | 内容 |
| --- | --- |
| 期限 | 14日以内 |
| 窓口 | 総合案内 |

$$
x = \frac{-b \pm \sqrt{b^2 - 4ac}}{2a}
$$

```rust
fn submit_form<'a>(applicant: &'a str, count: usize) -> Result<(), &'static str> {
    if applicant.is_empty() || count == 0 {
        return Err("invalid input");
    }
    Ok(())
}
```

```json
{"service": "registry", "retry": 3, "enabled": true}
```

```yaml
region: ap-northeast-1
replicas: 2
```

```diff
--- a/config.toml
+++ b/config.toml
@@ -1,2 +1,2 @@
-mode = "legacy"
+mode = "dual"
```

```html
<section data-mode="auto"><p>完了しました。</p></section>
```
"#;

#[cfg(feature = "diagrams")]
const DIAGRAM_DOC: &str = r#"# Diagrams

```mermaid
flowchart LR
  Start --> Validate --> Done
```

```qr
https://sorane.dev/docs
```
"#;

fn build_large_spec_doc(sections: usize) -> String {
    let mut out = String::with_capacity(sections * 1024);
    out.push_str(
        "---\ntitle: Large Technical Specification\nlang: en\nversion: 1.2.0\n---\n\n\
         # Large Technical Specification {#sec:top}\n\n\
         The key words \"MUST\", \"SHOULD\", \"NOT RECOMMENDED\", and \"MAY\" are to be \
         interpreted as described in BCP 14 [RFC2119] [RFC8174].\n\n",
    );
    for i in 1..=sections {
        let _ = writeln!(
            out,
            "## Section {i}: Subsystem {i} {{#sec:sub-{i}}}\n\n\
             :::normative [Rule Group {i}]\n\
             Implementations MUST verify [Canonical Envelope {i}]{{.index sub=\"v{i}\" sort=\"envelope-{i:03}\"}} \
             against @algo:verify-{i} and @ex:sample-{i}[Normative margin note {i}.]{{.sidenote}}.[^norm-{i}]\n\
             :::\n\n\
             :::requirement{{id=REQ-{i:03} level=MUST title=\"Requirement {i}\" profile=core since=1.1}}\n\
             Subsystem {i} MUST enforce bounded memory and deterministic serialization.\n\
             :::\n\n\
             :::algorithm{{id=algo:verify-{i} title=\"Verify {i}\" inputs=\"frame, key\" outputs=\"ok | err\" invariants=\"constant-time\"}}\n\
             1. Parse header for subsystem {i}.\n\
             2. Validate digest and length bounds.\n\
             :::\n\n\
             :::example{{id=ex:sample-{i} title=\"Sample {i}\"}}\n\
             Run `sorane-render --spec-suite spec-suite.toml`.\n\
             :::\n\n\
             :::issue{{id=ISSUE-{i:03} status=open owner=spec-wg title=\"Clarify edge {i}\"}}\n\
             Confirm retry timeout boundary.\n\
             :::\n\n\
             ```error-codes\n\
             codes:\n\
               - code: E_SUB_{i:03}\n\
                 severity: error\n\
                 http_status: 400\n\
                 message: Invalid payload in subsystem {i}\n\
             ```\n\n\
             | Parameter | Default | Max |\n\
             | --- | ---: | ---: |\n\
             | `depth_{i}` | 16 | 64 |\n\
             | `bytes_{i}` | 4096 | 1048576 |\n\n\
             [^norm-{i}]: Normative stream note {i}.\n",
        );
    }
    out.push_str(
        "```limits\ntitle: Global Budgets\nlimits:\n  - name: max_depth\n    default: \"64\"\n    configurable: true\n    error_code: E_SUB_001\n```\n\n\
         ```compat-matrix\ntitle: Targets\ntargets: [Web, PDF, Typst]\nrows:\n  - feature: Spec Suite\n    Web: supported\n    PDF: supported\n    Typst: supported\n```\n\n\
         :::list-of-requirements\n:::list-of-issues\n:::index\n",
    );
    out
}

fn build_multi_chapter_suite(
    components: usize,
    chapters_per_component: usize,
) -> (String, Vec<(String, String)>) {
    let mut toml = String::from(
        "id = \"bench-suite\"\n\
         title = \"Multi-Component Benchmark Suite\"\n\
         version = \"1.2.0\"\n\
         lang = \"en\"\n\
         pdf_standard = \"pdf-a3b-ua1\"\n\n",
    );
    let mut files = Vec::with_capacity(components * chapters_per_component);
    for c in 1..=components {
        let comp_id = format!("comp{c}");
        let _ = writeln!(
            toml,
            "[[components]]\nid = \"{comp_id}\"\ntitle = \"Component {c}\"\nroot = \"components/{comp_id}\"\nchapters = ["
        );
        for ch in 1..=chapters_per_component {
            let rel = format!("ch{ch:02}.md");
            let _ = writeln!(toml, "  \"{rel}\",");
            let prev_req = if ch > 1 {
                format!("REQ-C{c}-{}", ch - 1)
            } else if c > 1 {
                format!("REQ-C{}-1", c - 1)
            } else {
                format!("REQ-C{c}-{ch}")
            };
            let content = format!(
                "---\ntitle: Component {c} Chapter {ch}\nlang: en\n---\n\n\
                 # Component {c} Chapter {ch} {{#sec:c{c}-ch{ch}}}\n\n\
                 :::requirement{{id=REQ-C{c}-{ch} level=MUST title=\"C{c} Ch{ch} Rule\" basis=\"{prev_req}\"}}\n\
                 Implementations MUST uphold [[requirement:{prev_req}]] and verify [[err:E_C{c}_{ch}]].\n\
                 :::\n\n\
                 ```error-codes\n\
                 codes:\n\
                   - code: E_C{c}_{ch}\n\
                     severity: error\n\
                     message: Error in component {c} chapter {ch}\n\
                 ```\n"
            );
            files.push((format!("components/{comp_id}/{rel}"), content));
        }
        toml.push_str("]\n\n");
    }
    (toml, files)
}

fn run_bench<F>(name: &str, iterations: usize, mut f: F)
where
    F: FnMut(),
{
    f();
    let start = Instant::now();
    for _ in 0..iterations {
        f();
    }
    let elapsed = start.elapsed();
    let total_ms = elapsed.as_secs_f64() * 1000.0;
    let avg_ms = total_ms / iterations as f64;
    let ops_sec = if elapsed.as_secs_f64() > 0.0 {
        iterations as f64 / elapsed.as_secs_f64()
    } else {
        0.0
    };
    println!("| {name:<34} | {iterations:>10} | {avg_ms:>10.3} | {ops_sec:>10.1} |");
}

fn main() {
    let quick = std::env::args().any(|arg| arg == "--quick");
    let fast_iters = if quick { 3 } else { 50 };
    let heavy_iters = if quick { 2 } else { 20 };

    let plain_opts = RenderOptions::default();
    let hl_opts = RenderOptions {
        highlight_code: true,
        ..Default::default()
    };
    let lint_opts = LintOptions::default();
    let light = Theme::light();
    let dark = Theme::dark();
    let standalone_opts = StandaloneOptions::default();
    let typst_opts = TypstExportOptions::default();

    println!(
        "| {:<34} | {:>10} | {:>10} | {:>10} |",
        "Benchmark", "Iterations", "Avg ms/op", "Ops/sec"
    );
    println!("| {:-<34} | {:-<10} | {:-<10} | {:-<10} |", "", "", "", "");

    run_bench("render_mixed_document", fast_iters, || {
        let doc = render(black_box(MIXED_DOC), black_box(&plain_opts)).unwrap();
        black_box(doc.html.len());
    });

    run_bench("render_mixed_highlighted", fast_iters, || {
        let doc = render(black_box(MIXED_DOC), black_box(&hl_opts)).unwrap();
        black_box(doc.html.len());
    });

    run_bench("render_dual_theme_standalone", heavy_iters, || {
        let html = render_standalone_with_theme_pair(
            black_box(MIXED_DOC),
            black_box(&hl_opts),
            black_box(&light),
            black_box(&dark),
            black_box(&standalone_opts),
        )
        .unwrap();
        black_box(html.len());
    });

    run_bench("analyze_and_lint", fast_iters, || {
        let analysis = analyze(black_box(MIXED_DOC), black_box(&plain_opts)).unwrap();
        let report = lint(
            black_box(MIXED_DOC),
            black_box(&plain_opts),
            black_box(&lint_opts),
        )
        .unwrap();
        black_box((analysis.headings.len(), report.issues.len()));
    });

    #[cfg(feature = "diagrams")]
    {
        run_bench("diagrams_uncached", heavy_iters, || {
            let doc = render(black_box(DIAGRAM_DOC), black_box(&plain_opts)).unwrap();
            black_box(doc.html.len());
        });

        let mut mem_cache = MemoryFenceCache::new();
        {
            let mut ext = RenderExtensions::new().with_cache(&mut mem_cache);
            let _ = render_with_extensions(DIAGRAM_DOC, &plain_opts, &mut ext).unwrap();
        }
        run_bench("diagrams_memory_cache_hit", fast_iters, || {
            let mut ext = RenderExtensions::new().with_cache(&mut mem_cache);
            let doc =
                render_with_extensions(black_box(DIAGRAM_DOC), black_box(&plain_opts), &mut ext)
                    .unwrap();
            black_box(doc.html.len());
        });

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let disk_dir = std::env::temp_dir().join(format!("sorane-bench-disk-{unique}"));
        let mut disk_cache = DiskFenceCache::open(&disk_dir).unwrap();
        {
            let mut ext = RenderExtensions::new().with_cache(&mut disk_cache);
            let _ = render_with_extensions(DIAGRAM_DOC, &plain_opts, &mut ext).unwrap();
        }
        run_bench("diagrams_disk_cache_hit", fast_iters, || {
            let mut ext = RenderExtensions::new().with_cache(&mut disk_cache);
            let doc =
                render_with_extensions(black_box(DIAGRAM_DOC), black_box(&plain_opts), &mut ext)
                    .unwrap();
            black_box(doc.html.len());
        });
        let _ = std::fs::remove_dir_all(&disk_dir);
    }

    let parallel_renderer = Renderer::with_options(&hl_opts).theme_pair(&light, &dark);
    let batch_docs: Vec<&str> = (0..8).map(|_| MIXED_DOC).collect();
    run_bench("batch_parallel_renderer", heavy_iters, || {
        let shared_cache = Mutex::new(MemoryFenceCache::new());
        let total: usize = thread::scope(|scope| {
            let handles: Vec<_> = batch_docs
                .iter()
                .map(|src| {
                    let r = &parallel_renderer;
                    let c = &shared_cache;
                    scope.spawn(move || {
                        let mut cache_ref = c;
                        let mut ext = RenderExtensions::new().with_cache(&mut cache_ref);
                        r.render_with_extensions(black_box(src), &mut ext)
                            .unwrap()
                            .document
                            .html
                            .len()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).sum()
        });
        black_box(total);
    });

    // Large v1.1.0 specification authoring & multi-chapter spec-suite benchmarks
    let large_spec = build_large_spec_doc(if quick { 15 } else { 30 });
    run_bench("large_spec_render", heavy_iters, || {
        let doc = render(black_box(&large_spec), black_box(&hl_opts)).unwrap();
        black_box(doc.html.len());
    });

    run_bench("large_spec_parse_document_ir", heavy_iters, || {
        let ir = parse_document(black_box(&large_spec), black_box(&plain_opts)).unwrap();
        black_box((ir.blocks.len(), ir.crossrefs.len()));
    });

    run_bench("large_spec_export_typst", heavy_iters, || {
        let typ = export_typst(
            black_box(&large_spec),
            black_box(&plain_opts),
            black_box(&typst_opts),
        )
        .unwrap();
        black_box(typ.len());
    });

    run_bench("large_spec_extract_specs", heavy_iters, || {
        let extracted = extract_specs(black_box(&large_spec), black_box(&plain_opts)).unwrap();
        black_box((extracted.specs.len(), extracted.summary.entity_count));
    });

    let (suite_toml, suite_chapters) = build_multi_chapter_suite(3, 4);
    let graph_inputs: Vec<(&str, &str)> = suite_chapters
        .iter()
        .map(|(p, s)| (p.as_str(), s.as_str()))
        .collect();
    run_bench("multi_chapter_spec_graph", heavy_iters, || {
        let graph = build_spec_graph(black_box(&graph_inputs), black_box(&plain_opts)).unwrap();
        black_box((graph.nodes.len(), graph.edges.len()));
    });

    let suite_renderer = Renderer::with_options(&plain_opts);
    run_bench("multi_chapter_spec_suite_plan", heavy_iters, || {
        let manifest = SpecSuiteManifest::from_toml(black_box(&suite_toml)).unwrap();
        manifest.validate().unwrap();
        let flat = manifest.flatten_chapters();
        let rendered_bytes: usize = suite_chapters
            .iter()
            .map(|(_, src)| {
                suite_renderer
                    .render(black_box(src))
                    .unwrap()
                    .document
                    .html
                    .len()
            })
            .sum();
        let ir_bytes = format!("{{\"chapters\":{},\"bytes\":{rendered_bytes}}}", flat.len());
        let staged = vec![SpecSuiteAttachment::from_bytes(
            "spec-ir.json",
            ir_bytes.as_bytes(),
            Some("application/json"),
            Some("Data"),
            Some("Machine-readable specification IR".to_owned()),
        )];
        let plan = manifest.to_typeset_plan_json_with_attachments(&staged);
        black_box((flat.len(), plan.to_string().len()));
    });
}
