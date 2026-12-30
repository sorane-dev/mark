// SPDX-License-Identifier: MIT OR Apache-2.0

use super::{highlight_code, render_code_block, split_highlighted_lines};

#[test]
fn rust_lifetimes_and_raw_strings_highlight_accurately() {
    let html = highlight_code(
        "rust",
        "// note\nfn peek<'a>(s: &'a str) -> r#\"ok\"# {\n    let ch = '\\n';\n    42\n}\n",
    )
    .unwrap();
    assert!(html.contains(r#"<span class="hl-cm">// note</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">fn</span>"#));
    assert!(html.contains(r#"<span class="hl-ty">str</span>"#));
    assert!(html.contains(r#"<span class="hl-str">r#&quot;ok&quot;#</span>"#));
    assert!(html.contains(r#"<span class="hl-str">&#39;\n&#39;</span>"#));
    assert!(html.contains(r#"<span class="hl-num">42</span>"#));
    assert!(html.contains("&#39;a"));
    assert!(!html.contains(r#"<span class="hl-str">&#39;a"#));
}

#[test]
fn json_keys_strings_and_xss_escaping_are_safe() {
    let json_html = highlight_code(
        "json",
        r#"{"key": "<script>&'\"</script>", "n": 12, "ok": true}"#,
    )
    .unwrap();
    assert!(json_html.contains(r#"<span class="hl-attr">&quot;key&quot;</span>"#));
    assert!(json_html.contains(
        r#"<span class="hl-str">&quot;&lt;script&gt;&amp;&#39;\&quot;&lt;/script&gt;&quot;</span>"#
    ));
    assert!(json_html.contains(r#"<span class="hl-num">12</span>"#));
    assert!(json_html.contains(r#"<span class="hl-kw">true</span>"#));

    let html = highlight_code("html", "<div data-x=\"<>&'\">日本語</div>").unwrap();
    assert!(!html.contains("<div"));
    assert!(html.contains(r#"<span class="hl-tag">div</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">data-x</span>"#));
    assert!(html.contains("日本語"));
}

#[test]
fn diff_and_limits_work() {
    let diff_html = highlight_code("diff", "--- a\n+++ b\n@@ -1 +1 @@\n-old\n+new\n").unwrap();
    assert!(diff_html.contains(r#"<span class="hl-hdr">--- a</span>"#));
    assert!(diff_html.contains(r#"<span class="hl-hdr">@@ -1 +1 @@</span>"#));
    assert!(diff_html.contains(r#"<span class="hl-del">-old</span>"#));
    assert!(diff_html.contains(r#"<span class="hl-add">+new</span>"#));

    assert!(highlight_code("unknown-lang", "hello").is_none());
    let big = "a".repeat(256 * 1024 + 1);
    assert!(highlight_code("rust", &big).is_none());
}

#[test]
fn split_highlighted_lines_balances_multiline_spans() {
    let highlighted = highlight_code("rust", "/* line 1\nline 2 */\nlet x = 1;\n").unwrap();
    let lines = split_highlighted_lines(&highlighted);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0], "<span class=\"hl-cm\">/* line 1</span>");
    assert_eq!(lines[1], "<span class=\"hl-cm\">line 2 */</span>");
    assert!(lines[2].contains("<span class=\"hl-kw\">let</span>"));
}

#[test]
fn render_code_block_handles_attributes_shorthand_and_dos_limits() {
    assert!(render_code_block("rust", "", "let x = 1;\n", false).is_none());

    let html = render_code_block(
        "rust{2,10}",
        "title=\"<script>\" linenos start=10",
        "fn a() {}\n/* c\n */\n",
        true,
    )
    .unwrap();
    assert!(html.contains("<figure class=\"sorane-code-block\">"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(!html.contains("style="));
    assert!(html.contains("data-linenos=\"true\""));
    assert!(html.contains("class=\"sorane-code-line sorane-code-line-hl\" data-line=\"10\""));
    assert!(html.contains("class=\"sorane-code-line\" data-line=\"11\""));

    // Huge line range does not expand into a giant set or OOM.
    let huge = render_code_block("txt", "hl=\"1-1000000000\"", "only line 1\n", false).unwrap();
    assert!(huge.contains("sorane-code-line-hl"));
}

#[test]
fn expanded_highlight_languages_emit_expected_tokens() {
    for (lang, sample, expected_span) in [
        (
            "markdown",
            "# 案内\n\n`code`\n",
            "<span class=\"hl-hdr\"># 案内</span>",
        ),
        (
            "dockerfile",
            "FROM rust:1.96\nRUN cargo build --release\n",
            "<span class=\"hl-kw\">FROM</span>",
        ),
        (
            "hcl",
            "resource \"aws_s3_bucket\" \"b\" { count = 1 }\n",
            "<span class=\"hl-kw\">resource</span>",
        ),
        (
            "graphql",
            "query Q($id: ID!) { user @skip(if: false) }\n",
            "<span class=\"hl-attr\">@skip</span>",
        ),
        (
            "protobuf",
            "message Item { string id = 1; }\n",
            "<span class=\"hl-ty\">string</span>",
        ),
        (
            "ruby",
            "def greet(name = :world)\n  puts name\nend\n",
            "<span class=\"hl-attr\">:world</span>",
        ),
        (
            "kotlin",
            "fun greet(val name: String) {}\n",
            "<span class=\"hl-kw\">fun</span>",
        ),
        (
            "swift",
            "protocol Runner { func run() }\n",
            "<span class=\"hl-kw\">protocol</span>",
        ),
        (
            "csharp",
            "namespace Demo { public record Item(int Id); }\n",
            "<span class=\"hl-kw\">record</span>",
        ),
    ] {
        let out = highlight_code(lang, sample)
            .unwrap_or_else(|| panic!("missing highlighter for {lang}"));
        assert!(out.contains(expected_span), "{lang}: {out}");
    }
}

#[test]
fn lang_spec_tables_are_sorted_and_unique() {
    let tables: &[(&str, &[&str])] = &[
        ("RUST_KWS", super::lang::RUST_KWS),
        ("RUST_TYS", super::lang::RUST_TYS),
        ("JS_KWS", super::lang::JS_KWS),
        ("TS_EXTRA_KWS", super::lang::TS_EXTRA_KWS),
        ("JS_TS_TYS", super::lang::JS_TS_TYS),
        ("PYTHON_KWS", super::lang::PYTHON_KWS),
        ("PYTHON_TYS", super::lang::PYTHON_TYS),
        ("GO_KWS", super::lang::GO_KWS),
        ("GO_TYS", super::lang::GO_TYS),
        ("CLIKE_KWS", super::lang::CLIKE_KWS),
        ("CLIKE_TYS", super::lang::CLIKE_TYS),
        ("SHELL_KWS", super::lang::SHELL_KWS),
        ("JSON_KWS", super::lang::JSON_KWS),
        ("SQL_KWS", super::lang::SQL_KWS),
        ("HCL_KWS", super::lang::HCL_KWS),
        ("HCL_TYS", super::lang::HCL_TYS),
        ("GRAPHQL_KWS", super::lang::GRAPHQL_KWS),
        ("GRAPHQL_TYS", super::lang::GRAPHQL_TYS),
        ("PROTOBUF_KWS", super::lang::PROTOBUF_KWS),
        ("PROTOBUF_TYS", super::lang::PROTOBUF_TYS),
        ("RUBY_KWS", super::lang::RUBY_KWS),
        (
            "DOCKERFILE_INSTRUCTIONS",
            super::custom::DOCKERFILE_INSTRUCTIONS,
        ),
    ];
    for (name, slice) in tables {
        for win in slice.windows(2) {
            assert!(
                win[0] < win[1],
                "{name} is not strictly ASCII-sorted: {:?} >= {:?}",
                win[0],
                win[1]
            );
        }
    }
    for (name, slice) in [
        ("SQL_KWS", super::lang::SQL_KWS),
        (
            "DOCKERFILE_INSTRUCTIONS",
            super::custom::DOCKERFILE_INSTRUCTIONS,
        ),
    ] {
        for word in slice {
            assert!(
                word.bytes().all(|b| !b.is_ascii_uppercase()),
                "{name} entry {word:?} must be lowercase for case-insensitive binary search"
            );
        }
    }
}

#[test]
fn sql_handles_doubled_quotes_and_quoted_identifiers() {
    let html = highlight_code(
        "sql",
        "SELECT 'O''Reilly', \"select\", \"my\"\"col\" FROM users;",
    )
    .unwrap();
    assert!(html.contains(r#"<span class="hl-kw">SELECT</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">FROM</span>"#));
    assert!(html.contains(r#"<span class="hl-str">&#39;O&#39;&#39;Reilly&#39;</span>"#));
    assert!(!html.contains(r#"<span class="hl-kw">select</span>"#));
    assert!(html.contains("&quot;select&quot;"));
    assert!(html.contains("&quot;my&quot;&quot;col&quot;"));
}

#[test]
fn yaml_handles_block_scalars_doc_markers_quoted_keys_and_kebab_case() {
    let src = concat!(
        "---\n",
        "\"foo:bar\": 'it''s \\'\n",
        "mode: my-true-value\n",
        "cache: no-cache\n",
        "script: |-\n",
        "  echo true\n",
        "  nested: 42\n",
        "next: false\n",
        "- - item\n",
        "...\n",
    );
    let html = highlight_code("yaml", src).unwrap();
    assert!(html.contains(r#"<span class="hl-kw">---</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">...</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">&quot;foo:bar&quot;</span>"#));
    assert!(html.contains(r#"<span class="hl-str">&#39;it&#39;&#39;s \&#39;</span>"#));
    assert!(html.contains("my-true-value"));
    assert!(html.contains("no-cache"));
    assert!(!html.contains(r#"<span class="hl-kw">true</span>"#));
    assert!(!html.contains(r#"<span class="hl-kw">no</span>"#));
    assert!(html.contains(r#"<span class="hl-str">echo true</span>"#));
    assert!(html.contains(r#"<span class="hl-str">nested: 42</span>"#));
    assert!(!html.contains(r#"<span class="hl-attr">nested</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">next</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">false</span>"#));
}

#[test]
fn toml_handles_multiline_strings_arrays_and_quoted_keys() {
    let src = concat!(
        "[package]\n",
        "\"a.b\" = -42\n",
        "raw = '''C:\\'''\n",
        "bio = \"\"\"\n",
        "line 1\n",
        "\"quoted\"\n",
        "\"\"\" # tail\n",
        "arr = [\n",
        "  [\"a#b\"],\n",
        "]\n",
        "ok = true\n",
    );
    let html = highlight_code("toml", src).unwrap();
    assert!(html.contains(r#"<span class="hl-tag">[package]</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">&quot;a.b&quot;</span>"#));
    assert!(html.contains(r#"<span class="hl-num">-42</span>"#));
    assert!(html.contains(r#"<span class="hl-str">&#39;&#39;&#39;C:\&#39;&#39;&#39;</span>"#));
    assert!(html.contains(r#"<span class="hl-str">line 1</span>"#));
    assert!(html.contains(r#"<span class="hl-str">&quot;quoted&quot;</span>"#));
    assert!(html.contains(r#"<span class="hl-cm"># tail</span>"#));
    assert!(!html.contains(r#"<span class="hl-tag">[&quot;a#b&quot;]</span>"#));
    assert!(html.contains(r#"<span class="hl-str">&quot;a#b&quot;</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">true</span>"#));
}

#[test]
fn markup_handles_cdata_invalid_tags_raw_quotes_and_unquoted_attrs() {
    let src = concat!(
        "<![CDATA[ 1 > 0 && <tag> ]]>",
        "1 </ 2 <? ?>",
        "<input title=\"C:\\\" data-x=val>",
    );
    let html = highlight_code("xml", src).unwrap();
    assert!(html.contains(
        r#"<span class="hl-str">&lt;![CDATA[ 1 &gt; 0 &amp;&amp; &lt;tag&gt; ]]&gt;</span>"#
    ));
    assert!(html.contains("1 &lt;/ 2 &lt;? ?&gt;"));
    assert!(html.contains(r#"<span class="hl-tag">input</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">title</span>"#));
    assert!(html.contains(r#"<span class="hl-str">&quot;C:\&quot;</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">data-x</span>"#));
    assert!(!html.contains(r#"<span class="hl-attr">val</span>"#));
    assert!(html.contains(r#"<span class="hl-str">val</span>"#));
}

#[test]
fn dockerfile_tracks_instruction_position_and_hash_in_env() {
    let src = concat!(
        "FROM rust:1.96 AS builder\n",
        "ONBUILD COPY . .\n",
        "RUN echo FROM AS user && \\\n",
        "  echo add copy\n",
        "HEALTHCHECK --interval=30s CMD true || NONE\n",
        "ENV COLOR=#ff0000\n",
    );
    let html = highlight_code("dockerfile", src).unwrap();
    assert!(html.contains(r#"<span class="hl-kw">FROM</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">AS</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">ONBUILD</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">COPY</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">RUN</span> echo FROM AS user"#));
    assert!(html.contains("  echo add copy\n"));
    assert!(html.contains(r#"<span class="hl-kw">HEALTHCHECK</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">CMD</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">ENV</span>"#));
    assert!(!html.contains(r#"<span class="hl-cm">#ff0000"#));
}

#[test]
fn rust_lifetimes_char_escapes_and_attributes_with_brackets() {
    let src = "#[attr(']')]\nfn f<'static>(s: &'static str) -> char { '\\u{1F_600}' }\n";
    let html = highlight_code("rust", src).unwrap();
    assert!(html.contains(r#"<span class="hl-attr">#[attr(&#39;]&#39;)]</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">&#39;static</span>"#));
    assert!(!html.contains(r#"<span class="hl-kw">static</span>"#));
    assert!(html.contains(r#"<span class="hl-str">&#39;\u{1F_600}&#39;</span>"#));
}

#[test]
fn ruby_namespace_and_css_id_selector() {
    let rb = highlight_code("ruby", "Foo::Bar::Baz.call(:sym)\n").unwrap();
    assert!(rb.contains(r#"<span class="hl-ty">Foo</span>::<span class="hl-ty">Bar</span>::<span class="hl-ty">Baz</span>"#));
    assert!(!rb.contains(":Bar"));
    assert!(rb.contains(r#"<span class="hl-attr">:sym</span>"#));

    let css = highlight_code("css", "#abc-header { color: #1a2b3c; }").unwrap();
    assert!(css.contains("#abc-header"));
    assert!(!css.contains(r#"<span class="hl-num">#abc</span>"#));
    assert!(css.contains(r#"<span class="hl-num">#1a2b3c</span>"#));
}

#[test]
fn utf8_backslash_and_split_info_tokens_do_not_panic() {
    let rs = highlight_code("rust", "\"\\あ\"\n'\\あ'\n\"\\").unwrap();
    assert!(rs.contains("&quot;\\あ&quot;"));
    assert!(rs.contains("\\"));

    let block =
        render_code_block("rust", "title=\"abc\\あ\" linenos", "let x = 1;\n", false).unwrap();
    assert!(block.contains("abc\\あ"));

    let huge_lang = "rust".repeat(16);
    assert!(highlight_code(&huge_lang, "let x = 1;").is_none());
}

#[test]
fn shell_highlights_commands_flags_env_vars_and_avoids_flag_keyword_collisions() {
    let src = concat!(
        "# 1. Build and verify\n",
        "RUSTFLAGS=-Dwarnings cargo clippy --locked --all-targets -- -D warnings\n",
        "node scripts/release-pqc-sign.mjs verify \\\n",
        "  --in SHA384SUMS.txt \\\n",
        "  --pubkey-file \"$TRUSTED_SIGNER_JWK\"\n",
        "for f in a b; do sha384sum -c $f; done\n",
    );
    let html = highlight_code("sh", src).unwrap();
    assert!(html.contains(r#"<span class="hl-cm"># 1. Build and verify</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">RUSTFLAGS</span>=-Dwarnings"#));
    assert!(html.contains(r#"<span class="hl-fn">cargo</span> clippy"#));
    assert!(html.contains(r#"<span class="hl-attr">--locked</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">--all-targets</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">-D</span>"#));
    assert!(html.contains(r#"<span class="hl-fn">node</span> scripts/release-pqc-sign.mjs"#));
    assert!(html.contains(r#"<span class="hl-attr">--in</span>"#));
    assert!(!html.contains(r#"--<span class="hl-kw">in</span>"#));
    assert!(html.contains(r#"<span class="hl-attr">--pubkey-file</span>"#));
    assert!(html.contains(r#"<span class="hl-str">&quot;$TRUSTED_SIGNER_JWK&quot;</span>"#));
    assert!(html.contains(r#"<span class="hl-kw">for</span> f <span class="hl-kw">in</span>"#));
    assert!(html.contains(r#"<span class="hl-fn">sha384sum</span> <span class="hl-attr">-c</span> <span class="hl-attr">$f</span>"#));
}
