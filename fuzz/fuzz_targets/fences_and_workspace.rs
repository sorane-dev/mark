// SPDX-License-Identifier: MIT OR Apache-2.0
#![no_main]

use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use sorane_mark::{
    LintOptions, PreviewFormat, RenderOptions, Theme, lint_workspace, preview, render_fence,
    render_fence_with_theme,
};

static DARK_THEME: OnceLock<Theme> = OnceLock::new();

const FENCE_INFOS: &[&str] = &[
    "mermaid",
    "chart",
    "bpmn",
    "structurizr",
    "protobuf",
    "dbml",
    "dot",
    "d2",
    "wavedrom",
    "c4",
    "ascii-art",
    "ditaa",
    "rfc-diagram",
    "svgbob",
    "tree",
    "filetree",
    "trace-waterfall",
    "cargo-metadata",
    "go-mod-graph",
    "package-lock",
    "markdown-outline",
    "json-mindmap",
    "packet",
    "bitfield",
    "otel-trace",
    "markdown",
    "graphql diagram",
    "sql-ddl diagram",
    "openapi diagram",
    "json-schema diagram",
    "json diagram",
    "plantuml",
    "geojson",
    "topojson",
    "gpx",
    "gpx view=profile",
    "icalendar",
    "jsoncanvas",
    "turtle",
    "ntriples",
    "ansi",
    "asciicast",
    "bibtex",
    "csl-json",
    "abnf",
    "regex",
    "browser",
    "amendment",
    "gherkin",
    "decision-table",
    "dmn",
    "traceability",
    "cyclonedx",
    "sarif",
    "spdx",
    "har",
    "prometheus",
    "openmetrics",
    "rss",
    "atom",
    "egov-law",
    "law-provision",
    "tfplan",
    "k8s",
    "dns",
    "nginx",
    "sitemap",
    "vex",
    "http-exchange",
    "table-schema",
    "jwt",
    "jwks",
    "cron",
    "dotenv",
    "ini",
    "properties",
    "json-patch",
    "json-merge-patch",
    "github-actions",
    "docker-compose",
    "csp",
    "dockerfile",
    "systemd",
    "robots",
    "ui-spec",
    "rev-history",
    "raci",
    "slo",
    "stride",
    "adr",
    "roadmap",
    "incident",
    "api",
    "arch",
    "state-table",
    "asyncapi",
    "test-vectors",
    "finding",
    "fw-rule",
    "iam-matrix",
    "terms",
    "references",
    "itu-header",
    "iana",
    "conformance",
    "graphql",
    "sql-ddl",
    "openapi",
    "json-schema",
    "csv",
    "tsv",
    "jsonl preview",
    "json preview",
    "yaml preview",
    "toml preview",
    "xml preview",
    "diff preview",
    "vtt preview",
    "srt preview",
    "typst preview",
    "link",
    "qr",
    "svg",
    "prompt",
    "policy",
    "policy-list",
    "policy-refs",
    "sheet",
    "era-timeline",
    "annotated-image",
    "ebnf preview",
    "cddl preview",
    "cddl preview layout=diagram",
    "x509 preview",
    "pem preview",
    "csr preview",
    "sd-jwt preview",
    "did preview",
    "vc preview",
    "security-txt preview",
    "osv preview",
    "sigma preview",
    "aws-iam preview",
    "gitlab-ci preview",
    "gitlab-ci preview layout=diagram",
    "wireguard preview",
    "wireguard preview layout=diagram",
    "ssh-config preview",
    "otel-collector preview",
    "otel-collector preview layout=diagram",
    "prom-rules preview",
    "openapi-overlay preview",
    "openrpc preview",
    "cose preview",
    "vpat",
    "github-actions preview layout=diagram",
    "docker-compose preview layout=diagram",
    "k8s preview layout=diagram",
    "arazzo preview layout=diagram",
    "slsa preview",
    "rego preview",
    "cedar preview",
    "stix preview",
    "bilingual",
];

const PREVIEW_FORMATS: &[PreviewFormat] = &[
    PreviewFormat::Json,
    PreviewFormat::Jsonl,
    PreviewFormat::Yaml,
    PreviewFormat::Toml,
    PreviewFormat::Csv,
    PreviewFormat::Tsv,
    PreviewFormat::Xml,
];

fn split_at_char_boundary(s: &str, mid: usize) -> (&str, &str) {
    let mut idx = mid.min(s.len());
    while idx > 0 && !s.is_char_boundary(idx) {
        idx -= 1;
    }
    s.split_at(idx)
}

fuzz_target!(|data: &[u8]| {
    let Some((&selector_byte, rest)) = data.split_first() else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };

    let selector = selector_byte as usize;
    let info = FENCE_INFOS[selector % FENCE_INFOS.len()];
    let format = PREVIEW_FORMATS[selector % PREVIEW_FORMATS.len()];
    let dark = DARK_THEME.get_or_init(Theme::dark);

    let _ = render_fence(text, info);
    let _ = render_fence_with_theme(text, info, dark);
    let _ = preview(text, format);

    let split_pos = if text.is_empty() {
        0
    } else {
        selector % (text.len() + 1)
    };
    let (left, right) = split_at_char_boundary(text, split_pos);
    let _ = lint_workspace(
        &[
            ("index.md", left),
            ("guides/detail.md", right),
            ("日本語/ノート.md", text),
        ],
        &RenderOptions::default(),
        &LintOptions::default(),
    );
});
