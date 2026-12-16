// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{hint::black_box, sync::Mutex, thread, time::Instant};

use sorane_mark::{
    LintOptions, MemoryFenceCache, RenderExtensions, RenderOptions, Renderer, StandaloneOptions,
    Theme, analyze, lint, render, render_standalone_with_theme_pair,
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
}
