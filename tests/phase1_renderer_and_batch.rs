// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    cell::Cell,
    fs,
    path::Path,
    process::Command,
    sync::Mutex,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sorane_mark::{
    DiskFenceCache, FenceContext, FenceError, MemoryFenceCache, RenderExtensions, RenderOptions,
    Renderer, StandaloneOptions, Theme, render, render_standalone,
    render_standalone_with_extensions, render_standalone_with_theme_pair,
    render_standalone_with_theme_pair_and_extensions, render_with_extensions, render_with_theme,
    render_with_theme_and_extensions, render_with_theme_pair,
    render_with_theme_pair_and_extensions,
};

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn make_temp_dir(name: &str) -> TempDirGuard {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "sorane-phase1-{name}-{}-{unique}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    TempDirGuard(dir)
}

fn read_tree_bytes(root: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
    fn walk(base: &Path, dir: &Path, out: &mut std::collections::BTreeMap<String, Vec<u8>>) {
        let mut entries: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                walk(base, &path, out);
            } else {
                let rel = path
                    .strip_prefix(base)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                out.insert(rel, fs::read(&path).unwrap());
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    walk(root, root, &mut out);
    out
}

#[test]
fn renderer_builder_matches_free_functions_and_json_contract() {
    let source = "---\ntitle: Builder Contract\n---\n\n# 見出し {#intro}\n\n{申請|しんせい}の案内。\n\n```qr\nhttps://sorane.dev\n```\n\n```badge\nok\n```\n";
    let options = RenderOptions::default();
    let standalone = StandaloneOptions::default();
    let light = Theme::light();
    let dark = Theme::dark();

    // 1. Unthemed: Renderer::new() / with_options() vs render() & JSON shape
    let expected_plain = render(source, &options).unwrap();
    let built_plain = Renderer::new().options(&options).render(source).unwrap();
    assert_eq!(built_plain.document, expected_plain);
    assert!(built_plain.stylesheet.is_none());
    assert!(built_plain.clone().into_themed().is_none());
    assert_eq!(
        serde_json::to_value(&built_plain).unwrap(),
        serde_json::to_value(&expected_plain).unwrap()
    );
    assert_eq!(
        Renderer::with_options(&options)
            .render_standalone(source, &standalone)
            .unwrap(),
        render_standalone(source, &options, None, &standalone).unwrap()
    );

    // 2. Single theme: .theme() & .theme_opt(Some(..)) vs render_with_theme()
    let expected_single = render_with_theme(source, &options, &light).unwrap();
    let built_single = Renderer::with_options(&options)
        .theme(&light)
        .render(source)
        .unwrap();
    assert_eq!(
        serde_json::to_value(&built_single).unwrap(),
        serde_json::to_value(&expected_single).unwrap()
    );
    assert_eq!(built_single.clone().into_themed(), Some(expected_single));
    assert_eq!(
        built_single.standalone_html(&standalone),
        render_standalone(source, &options, Some(&light), &standalone).unwrap()
    );

    let cleared = Renderer::with_options(&options)
        .theme(&light)
        .without_theme()
        .render(source)
        .unwrap();
    assert_eq!(cleared.document, expected_plain);
    assert!(cleared.stylesheet.is_none());

    let opt_none = Renderer::with_options(&options)
        .theme(&dark)
        .theme_opt(None)
        .render(source)
        .unwrap();
    assert_eq!(opt_none.document, expected_plain);

    // 3. Dual theme: .theme_pair() vs render_with_theme_pair()
    let expected_dual = render_with_theme_pair(source, &options, &light, &dark).unwrap();
    let built_dual = Renderer::with_options(&options)
        .theme_pair(&light, &dark)
        .render(source)
        .unwrap();
    assert_eq!(
        serde_json::to_value(&built_dual).unwrap(),
        serde_json::to_value(&expected_dual).unwrap()
    );
    assert_eq!(built_dual.clone().into_themed(), Some(expected_dual));
    assert_eq!(
        Renderer::with_options(&options)
            .theme_pair(&light, &dark)
            .render_standalone(source, &standalone)
            .unwrap(),
        render_standalone_with_theme_pair(source, &options, &light, &dark, &standalone).unwrap()
    );

    // 4. Extensions: before_builtin / after_builtin across unthemed, single, dual
    fn make_ext<'a>(calls: &'a Cell<usize>) -> RenderExtensions<'a> {
        RenderExtensions::new().after_builtin(
            move |ctx: &FenceContext<'_>| -> Option<Result<String, FenceError>> {
                if ctx.language == "badge" {
                    calls.set(calls.get() + 1);
                    Some(Ok(format!(
                        "<span class=\"badge\">{}</span>",
                        ctx.source.trim()
                    )))
                } else {
                    None
                }
            },
        )
    }

    let c1 = Cell::new(0);
    let c2 = Cell::new(0);
    let mut e1 = make_ext(&c1);
    let mut e2 = make_ext(&c2);
    assert_eq!(
        Renderer::with_options(&options)
            .render_with_extensions(source, &mut e1)
            .unwrap()
            .document,
        render_with_extensions(source, &options, &mut e2).unwrap()
    );
    assert_eq!(c1.get(), 1);
    assert_eq!(c2.get(), 1);

    let mut e1 = make_ext(&c1);
    let mut e2 = make_ext(&c2);
    assert_eq!(
        Renderer::with_options(&options)
            .theme(&dark)
            .render_with_extensions(source, &mut e1)
            .unwrap()
            .into_themed(),
        Some(render_with_theme_and_extensions(source, &options, &dark, &mut e2).unwrap())
    );

    let mut e1 = make_ext(&c1);
    let mut e2 = make_ext(&c2);
    assert_eq!(
        Renderer::with_options(&options)
            .theme_pair(&light, &dark)
            .render_with_extensions(source, &mut e1)
            .unwrap()
            .into_themed(),
        Some(
            render_with_theme_pair_and_extensions(source, &options, &light, &dark, &mut e2)
                .unwrap()
        )
    );

    let mut e1 = make_ext(&c1);
    let mut e2 = make_ext(&c2);
    assert_eq!(
        Renderer::with_options(&options)
            .theme_opt(Some(&light))
            .render_standalone_with_extensions(source, &standalone, &mut e1)
            .unwrap(),
        render_standalone_with_extensions(source, &options, Some(&light), &standalone, &mut e2)
            .unwrap()
    );

    let mut e1 = make_ext(&c1);
    let mut e2 = make_ext(&c2);
    assert_eq!(
        Renderer::with_options(&options)
            .theme_pair(&light, &dark)
            .render_standalone_with_extensions(source, &standalone, &mut e1)
            .unwrap(),
        render_standalone_with_theme_pair_and_extensions(
            source,
            &options,
            &light,
            &dark,
            &standalone,
            &mut e2,
        )
        .unwrap()
    );
}

#[test]
fn renderer_and_mutex_fence_cache_work_across_threads() {
    let options = RenderOptions::default();
    let light = Theme::light();
    let dark = Theme::dark();
    let renderer = Renderer::with_options(&options).theme_pair(&light, &dark);

    let shared_qr = "```qr\nhttps://sorane.dev/shared\n```\n";
    let docs: Vec<String> = (0..12)
        .map(|i| format!("# Doc {i}\n\n{shared_qr}\n```qr\nhttps://sorane.dev/item/{i}\n```\n"))
        .collect();

    let expected: Vec<String> = docs
        .iter()
        .map(|src| renderer.render(src).unwrap().document.html)
        .collect();

    let mem_cache = Mutex::new(MemoryFenceCache::new());
    let actual: Vec<String> = thread::scope(|scope| {
        let handles: Vec<_> = docs
            .iter()
            .map(|src| {
                let r = &renderer;
                let c = &mem_cache;
                scope.spawn(move || {
                    let mut cache_ref = c;
                    let mut ext = RenderExtensions::new().with_cache(&mut cache_ref);
                    r.render_with_extensions(src, &mut ext)
                        .unwrap()
                        .document
                        .html
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(actual, expected);

    let (mem_hits_pass1, mem_misses_pass1) = {
        let cache_guard = mem_cache.lock().unwrap();
        // 1 shared invariant qr + 12 unique invariant qrs -> 13 unique entries, 24 total lookups per pass.
        assert_eq!(cache_guard.len(), docs.len() + 1);
        assert_eq!(cache_guard.hits() + cache_guard.misses(), docs.len() * 2);
        (cache_guard.hits(), cache_guard.misses())
    };
    let mem_second_pass: Vec<String> = thread::scope(|scope| {
        let handles: Vec<_> = docs
            .iter()
            .map(|src| {
                let r = &renderer;
                let c = &mem_cache;
                scope.spawn(move || {
                    let mut cache_ref = c;
                    let mut ext = RenderExtensions::new().with_cache(&mut cache_ref);
                    r.render_with_extensions(src, &mut ext)
                        .unwrap()
                        .document
                        .html
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(mem_second_pass, expected);
    {
        let cache_guard = mem_cache.lock().unwrap();
        assert_eq!(cache_guard.misses(), mem_misses_pass1);
        assert_eq!(cache_guard.hits(), mem_hits_pass1 + docs.len() * 2);
    }

    let tmp = make_temp_dir("thread-disk-cache");
    let disk_cache = Mutex::new(DiskFenceCache::open(tmp.0.join("cache")).unwrap());
    let disk_results: Vec<String> = thread::scope(|scope| {
        let handles: Vec<_> = docs
            .iter()
            .map(|src| {
                let r = &renderer;
                let c = &disk_cache;
                scope.spawn(move || {
                    let mut cache_ref = c;
                    let mut ext = RenderExtensions::new().with_cache(&mut cache_ref);
                    r.render_with_extensions(src, &mut ext)
                        .unwrap()
                        .document
                        .html
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(disk_results, expected);
    let (hits_pass1, misses_pass1) = {
        let g = disk_cache.lock().unwrap();
        (g.hits(), g.misses())
    };
    assert!(misses_pass1 > docs.len());
    assert_eq!(hits_pass1 + misses_pass1, docs.len() * 2);

    // Second pass reuses the persistent disk cache across worker threads.
    let second_pass: Vec<String> = thread::scope(|scope| {
        let handles: Vec<_> = docs
            .iter()
            .map(|src| {
                let r = &renderer;
                let c = &disk_cache;
                scope.spawn(move || {
                    let mut cache_ref = c;
                    let mut ext = RenderExtensions::new().with_cache(&mut cache_ref);
                    r.render_with_extensions(src, &mut ext)
                        .unwrap()
                        .document
                        .html
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    assert_eq!(second_pass, expected);
    let g = disk_cache.lock().unwrap();
    assert_eq!(g.misses(), misses_pass1);
    assert_eq!(g.hits(), hits_pass1 + docs.len() * 2);

    #[cfg(feature = "diagrams")]
    {
        let diagram_src = "# Diagrams\n\n```mermaid\nflowchart LR\n  A[開始] --> B[終了]\n```\n\n```chart\nkind: bar\ncategories: [Q1, Q2]\nseries:\n  - name: 売上\n    values: [10, 20]\n```\n\n```dot\ndigraph G { a -> b }\n```\n";
        let expected_diag = renderer.render(diagram_src).unwrap().document.html;
        let diag_cache = Mutex::new(MemoryFenceCache::new());
        let diag_outputs: Vec<String> = thread::scope(|scope| {
            let handles: Vec<_> = (0..6)
                .map(|_| {
                    let r = &renderer;
                    let c = &diag_cache;
                    scope.spawn(move || {
                        let mut cache_ref = c;
                        let mut ext = RenderExtensions::new().with_cache(&mut cache_ref);
                        r.render_with_extensions(diagram_src, &mut ext)
                            .unwrap()
                            .document
                            .html
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for out in diag_outputs {
            assert_eq!(out, expected_diag);
        }
        let (diag_hits_pass1, diag_misses_pass1) = {
            let g = diag_cache.lock().unwrap();
            assert!(!g.is_empty());
            (g.hits(), g.misses())
        };
        let diag_second_pass: Vec<String> = thread::scope(|scope| {
            let handles: Vec<_> = (0..6)
                .map(|_| {
                    let r = &renderer;
                    let c = &diag_cache;
                    scope.spawn(move || {
                        let mut cache_ref = c;
                        let mut ext = RenderExtensions::new().with_cache(&mut cache_ref);
                        r.render_with_extensions(diagram_src, &mut ext)
                            .unwrap()
                            .document
                            .html
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for out in diag_second_pass {
            assert_eq!(out, expected_diag);
        }
        let diag_guard = diag_cache.lock().unwrap();
        assert_eq!(diag_guard.misses(), diag_misses_pass1);
        assert!(
            diag_guard.hits() > diag_hits_pass1,
            "expected shared diagram cache hits on second pass"
        );
    }
}

#[test]
fn cli_batch_parallel_jobs_matches_sequential_and_preserves_incremental_mtime() {
    let bin = env!("CARGO_BIN_EXE_sorane-render");
    let tmp = make_temp_dir("cli-parallel");
    let src_dir = tmp.0.join("docs");
    let sub_dir = src_dir.join("guides");
    let partials_dir = src_dir.join("partials");
    fs::create_dir_all(&sub_dir).unwrap();
    fs::create_dir_all(&partials_dir).unwrap();

    fs::write(partials_dir.join("note.md"), "共通の注記です。\n").unwrap();
    fs::write(
        src_dir.join("index.md"),
        "# ホーム\n\n::: include partials/note.md\n\n```qr\nhttps://sorane.dev/a\n```\n",
    )
    .unwrap();
    fs::write(
        src_dir.join("about.md"),
        "# 概要\n\n```qr\nhttps://sorane.dev/a\n```\n",
    )
    .unwrap();
    fs::write(sub_dir.join("setup.md"), "# セットアップ\n\n本文です。\n").unwrap();

    let out_j1 = tmp.0.join("out-j1");
    let out_j4 = tmp.0.join("out-j4");
    let cache_dir = tmp.0.join("fence-cache");

    let run_j1 = Command::new(bin)
        .args(["--no-config", "--standalone", "--jobs", "1", "--out-dir"])
        .arg(&out_j1)
        .arg(&src_dir)
        .output()
        .unwrap();
    assert!(
        run_j1.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run_j1.stderr)
    );

    let run_j4 = Command::new(bin)
        .args(["--no-config", "--standalone", "--jobs", "4", "--cache-dir"])
        .arg(&cache_dir)
        .arg("--out-dir")
        .arg(&out_j4)
        .arg(&src_dir)
        .output()
        .unwrap();
    assert!(
        run_j4.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&run_j4.stderr)
    );

    let tree_j1 = read_tree_bytes(&out_j1);
    let tree_j4 = read_tree_bytes(&out_j4);
    assert_eq!(tree_j1, tree_j4);
    let index_html = String::from_utf8(tree_j4["index.html"].clone()).unwrap();
    assert!(index_html.contains("共通の注記です。"));

    // Verify batch --chunks-json ordering matches between --jobs 1 and --jobs 4
    let chunks_j1 = Command::new(bin)
        .args(["--no-config", "--chunks-json", "--jobs", "1"])
        .arg(&src_dir)
        .output()
        .unwrap();
    let chunks_j4 = Command::new(bin)
        .args(["--no-config", "--chunks-json", "--jobs", "4"])
        .arg(&src_dir)
        .output()
        .unwrap();
    assert!(chunks_j1.status.success());
    assert!(chunks_j4.status.success());
    assert_eq!(chunks_j1.stdout, chunks_j4.stdout);

    // Incremental output: unchanged files preserve mtime across re-runs.
    let about_out = out_j4.join("about.html");
    let setup_out = out_j4.join("guides/setup.html");
    let about_mtime_before = fs::metadata(&about_out).unwrap().modified().unwrap();
    let setup_mtime_before = fs::metadata(&setup_out).unwrap().modified().unwrap();

    thread::sleep(Duration::from_millis(60));

    let rerun_unchanged = Command::new(bin)
        .args(["--no-config", "--standalone", "--jobs", "4", "--cache-dir"])
        .arg(&cache_dir)
        .arg("--out-dir")
        .arg(&out_j4)
        .arg(&src_dir)
        .output()
        .unwrap();
    assert!(rerun_unchanged.status.success());
    assert_eq!(
        fs::metadata(&about_out).unwrap().modified().unwrap(),
        about_mtime_before
    );
    assert_eq!(
        fs::metadata(&setup_out).unwrap().modified().unwrap(),
        setup_mtime_before
    );

    // Modify one file -> only that output changes mtime.
    fs::write(
        sub_dir.join("setup.md"),
        "# セットアップ改訂\n\n更新しました。\n",
    )
    .unwrap();
    let rerun_changed = Command::new(bin)
        .args(["--no-config", "--standalone", "--jobs", "4", "--cache-dir"])
        .arg(&cache_dir)
        .arg("--out-dir")
        .arg(&out_j4)
        .arg(&src_dir)
        .output()
        .unwrap();
    assert!(rerun_changed.status.success());
    assert_eq!(
        fs::metadata(&about_out).unwrap().modified().unwrap(),
        about_mtime_before
    );
    let setup_mtime_after = fs::metadata(&setup_out).unwrap().modified().unwrap();
    assert!(setup_mtime_after > setup_mtime_before);
    assert!(
        fs::read_to_string(&setup_out)
            .unwrap()
            .contains("更新しました。")
    );

    // Invalid --jobs flags
    for bad in ["0", "abc"] {
        let out = Command::new(bin)
            .args(["--no-config", "--jobs", bad, "--out-dir"])
            .arg(&out_j4)
            .arg(&src_dir)
            .output()
            .unwrap();
        assert!(!out.status.success(), "--jobs {bad} should fail");
    }
    let missing_val = Command::new(bin).args(["--jobs"]).output().unwrap();
    assert!(!missing_val.status.success());
}
