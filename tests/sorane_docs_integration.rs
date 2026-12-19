// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::json;
use sorane_mark::{
    AssetResolver, Audience, CriticChangeKind, EditionContainerMode, FenceBlock, FenceOutputKind,
    FsAssetResolver, LintOptions, LintProfile, Metadata, MetadataFormat, PublicationConfig,
    RenderOptions, ResolveOptions, RuleLevel, SourceBlockKind, StandaloneOptions, Theme,
    WritingMode, discover_project_config, extract_critic_markup, fence_capabilities,
    is_registered_fence_language, is_safe_relative_asset_path, lint, parse_metadata,
    render_fence_blocks, render_fence_blocks_with_theme, resolve_document_assets, resolve_markdown,
    source_map,
};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "sorane-docs-int-{prefix}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct MemoryResolver {
    files: BTreeMap<String, String>,
}

impl AssetResolver for MemoryResolver {
    fn read_utf8(&self, rel_path: &str) -> Result<Option<String>, String> {
        Ok(self.files.get(rel_path).cloned())
    }
}

#[test]
fn fence_capabilities_and_registration_match_registry() {
    assert!(is_registered_fence_language("prompt"));
    assert!(is_registered_fence_language("openapi"));
    assert!(is_registered_fence_language("arazzo"));
    assert!(!is_registered_fence_language("nonexistent-fence-lang"));

    let prompt = fence_capabilities("prompt").expect("prompt capabilities");
    assert_eq!(prompt.canonical, "prompt");
    assert_eq!(prompt.output_kind, FenceOutputKind::StructuredBlocks);
    assert!(!prompt.requires_preview);
    assert!(!prompt.produces_svg);

    assert!(fence_capabilities("oscal").is_none());
    let oscal_preview = fence_capabilities("oscal preview").expect("oscal preview capabilities");
    assert_eq!(oscal_preview.canonical, "oscal");
    assert!(oscal_preview.requires_preview);
    assert_eq!(oscal_preview.is_enabled, cfg!(feature = "specifications"));

    let openapi = fence_capabilities("openapi").expect("openapi renders directly");
    assert_eq!(openapi.canonical, "openapi");
    assert!(!openapi.requires_preview);
    assert_eq!(openapi.is_enabled, cfg!(feature = "specifications"));

    assert!(fence_capabilities("arazzo").is_none());
    let arazzo_preview = fence_capabilities("arazzo preview").expect("arazzo preview");
    assert!(arazzo_preview.requires_preview);
    assert!(arazzo_preview.supports_diagram);
    assert!(!arazzo_preview.produces_svg);
    assert_eq!(
        arazzo_preview.output_kind,
        FenceOutputKind::StructuredBlocks
    );
    let arazzo_diagram =
        fence_capabilities("arazzo preview layout=diagram").expect("arazzo diagram");
    assert_eq!(arazzo_diagram.output_kind, FenceOutputKind::Svg);
    assert!(arazzo_diagram.produces_svg);
    assert!(arazzo_diagram.is_visual);
    assert!(arazzo_diagram.is_theme_sensitive);
    assert_eq!(arazzo_diagram.is_enabled, cfg!(feature = "specifications"));

    assert!(fence_capabilities("rust").is_none());
    assert!(fence_capabilities("unknown").is_none());
}

#[test]
fn render_fence_blocks_returns_structured_blocks_without_html_scraping() {
    let prompt_doc = render_fence_blocks("Hello **soraneDocs**", "prompt title=\"Sample\"")
        .expect("prompt recognized")
        .expect("prompt renders");
    assert_eq!(prompt_doc.canonical, "prompt");
    assert_eq!(prompt_doc.output_kind, FenceOutputKind::StructuredBlocks);
    assert!(!prompt_doc.blocks.is_empty());

    let csv_doc = render_fence_blocks("name,role\nAlice,Editor\nBob,Reviewer\n", "csv preview")
        .expect("csv preview recognized")
        .expect("csv preview renders");
    assert_eq!(csv_doc.canonical, "csv");
    assert!(
        csv_doc.blocks.iter().any(|b| matches!(
            b,
            FenceBlock::Table { headers, rows, .. } if !headers.is_empty() && rows.len() == 2
        )),
        "expected structured Table block from csv preview, got: {:?}",
        csv_doc.blocks
    );

    let policy_doc = render_fence_blocks(
        "id: POL-001\ntitle: Data Retention\nstatus: active\nsummary: Keep logs for 90 days.\n",
        "policy",
    )
    .expect("policy recognized")
    .expect("policy renders");
    assert_eq!(policy_doc.canonical, "policy");
    assert!(!policy_doc.blocks.is_empty());

    assert!(render_fence_blocks("fn main() {}", "rust").is_none());

    if cfg!(feature = "diagrams") {
        let theme = Theme::dark();
        let svg_doc = render_fence_blocks_with_theme("graph TD\n  A-->B\n", "mermaid", &theme)
            .expect("mermaid recognized")
            .expect("mermaid renders");
        assert_eq!(svg_doc.canonical, "mermaid");
        assert_eq!(svg_doc.output_kind, FenceOutputKind::Svg);
        assert!(svg_doc.blocks.iter().any(|b| matches!(
            b,
            FenceBlock::Svg { svg, .. } if svg.contains("<svg")
        )));
    }
}

#[test]
fn lint_profile_detect_handles_paths_yaml_and_toml() {
    assert_eq!(
        LintProfile::detect("# Skill\n", Some("skills/deploy/SKILL.md")),
        Some(LintProfile::AgentSkill)
    );
    assert_eq!(
        LintProfile::detect("# ADR\n", Some("docs/adr/0001-use-rust.md")),
        Some(LintProfile::Madr)
    );
    assert_eq!(
        LintProfile::detect(
            "---\nlint_profile: gov-accessible\n---\n\n# Doc\n",
            Some("guide.md")
        ),
        Some(LintProfile::GovAccessible)
    );
    assert_eq!(
        LintProfile::detect(
            "---\nname: my-skill\ndescription: Helps\nallowed-tools: Read\n---\n\n# Skill\n",
            None
        ),
        Some(LintProfile::AgentSkill)
    );
    assert_eq!(
        LintProfile::detect(
            "---\nstatus: accepted\ndecision-makers: Team\n---\n\n# Use Rust\n",
            None
        ),
        Some(LintProfile::Madr)
    );
    assert_eq!(
        LintProfile::detect(
            "---\nlang: ja\naudience: external\n---\n\n:::requirement{id=REQ-1}\n必須\n:::\n",
            None
        ),
        Some(LintProfile::GovAccessible)
    );
    assert_eq!(
        LintProfile::detect("+++\nlint_profile = \"madr\"\n+++\n\n# Decision\n", None),
        Some(LintProfile::Madr)
    );
    assert_eq!(LintProfile::detect("# Plain note\n", Some("note.md")), None);
}

#[test]
fn opt_in_unresolved_variable_and_clause_ref_lint_rules() {
    let source = "\
---
vars:
  ok: Ready
---

# 利用規約

## 第1条（目的）

Status is {{vars.ok}} and {{vars.missing}}.
Literal \\{{vars.missing}} and `{{vars.missing}}` are ignored.

第1条を参照。第99条に定める手続は未定義。

Article 1. Scope.

See Article 1 and Article 99.
";
    let default_report = lint(source, &RenderOptions::default(), &LintOptions::default()).unwrap();
    assert!(
        !default_report
            .issues
            .iter()
            .any(|i| i.rule == "unresolved-variable" || i.rule == "unresolved-clause-ref")
    );

    let mut opts = LintOptions::default();
    opts.rules
        .insert("unresolved-variable".into(), RuleLevel::Warning);
    opts.rules
        .insert("unresolved-clause-ref".into(), RuleLevel::Warning);
    let report = lint(source, &RenderOptions::default(), &opts).unwrap();

    let var_issues: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.rule == "unresolved-variable")
        .collect();
    assert_eq!(var_issues.len(), 1, "issues: {var_issues:?}");
    assert!(var_issues[0].message.contains("vars.missing"));

    let clause_issues: Vec<_> = report
        .issues
        .iter()
        .filter(|i| i.rule == "unresolved-clause-ref")
        .collect();
    assert_eq!(clause_issues.len(), 2, "issues: {clause_issues:?}");
    assert!(clause_issues.iter().any(|i| i.message.contains("第99条")));
    assert!(
        clause_issues
            .iter()
            .any(|i| i.message.contains("Article 99"))
    );

    // Paragraph-initial references like "第99条に定める..." must NOT be treated as definitions.
    let ref_only_source = "## 第1条（目的）\n\n第99条に定める。\n\n**第88条**に基づく。\n";
    let ref_only = lint(ref_only_source, &RenderOptions::default(), &opts).unwrap();
    let ref_only_issues: Vec<_> = ref_only
        .issues
        .iter()
        .filter(|i| i.rule == "unresolved-clause-ref")
        .collect();
    assert_eq!(ref_only_issues.len(), 2, "issues: {ref_only_issues:?}");

    // Documents without any clause definitions stay silent.
    let no_defs = lint(
        "# Notes\n\nMention Article 42 casually.\n",
        &RenderOptions::default(),
        &opts,
    )
    .unwrap();
    assert!(
        !no_defs
            .issues
            .iter()
            .any(|i| i.rule == "unresolved-clause-ref")
    );
}

#[test]
fn preserve_authoring_and_front_matter_var_expansion() {
    let edition_src = "\
# Guide

Public text.

:::internal-only
Secret note.
:::
";
    let internal_preserve = RenderOptions {
        audience: Some(Audience::Internal),
        edition_containers: EditionContainerMode::PreserveAuthoring,
        ..RenderOptions::default()
    };
    let kept = resolve_markdown(edition_src, &internal_preserve, &ResolveOptions::default())
        .expect("internal preserve");
    assert!(kept.contains(":::internal-only"), "{kept}");
    assert!(kept.contains("Secret note."), "{kept}");

    let external_preserve = RenderOptions {
        audience: Some(Audience::External),
        edition_containers: EditionContainerMode::PreserveAuthoring,
        ..RenderOptions::default()
    };
    let hidden = resolve_markdown(edition_src, &external_preserve, &ResolveOptions::default())
        .expect("external preserve");
    assert!(!hidden.contains("Secret note."), "{hidden}");
    assert!(!hidden.contains(":::internal-only"), "{hidden}");

    let yaml_src = "\
---
title: \"{{vars.product}} Guide\"
vars:
  product: soraneDocs
  echo: \"{{vars.product}}\"
---

Welcome to {{vars.product}}.
";
    let expanded_yaml = resolve_markdown(
        yaml_src,
        &RenderOptions::default(),
        &ResolveOptions {
            include_front_matter: true,
            normalize_blank_lines: true,
            expand_front_matter_vars: true,
        },
    )
    .unwrap();
    assert!(
        expanded_yaml.contains("title: \"soraneDocs Guide\""),
        "{expanded_yaml}"
    );
    assert!(
        expanded_yaml.contains("echo: \"{{vars.product}}\""),
        "vars definition block must remain untouched: {expanded_yaml}"
    );
    assert!(
        expanded_yaml.contains("Welcome to soraneDocs."),
        "{expanded_yaml}"
    );

    let toml_src = "\
+++
title = \"{{vars.product}} Manual\"

[vars]
product = \"soraneMark\"
echo = \"{{vars.product}}\"
+++

Body {{vars.product}}.
";
    let expanded_toml = resolve_markdown(
        toml_src,
        &RenderOptions::default(),
        &ResolveOptions {
            include_front_matter: true,
            normalize_blank_lines: true,
            expand_front_matter_vars: true,
        },
    )
    .unwrap();
    assert!(
        expanded_toml.contains("title = \"soraneMark Manual\""),
        "{expanded_toml}"
    );
    assert!(
        expanded_toml.contains("echo = \"{{vars.product}}\""),
        "TOML [vars] block must remain untouched: {expanded_toml}"
    );
    assert!(
        expanded_toml.contains("Body soraneMark."),
        "{expanded_toml}"
    );

    // Default ResolveOptions preserves front matter verbatim.
    let raw_yaml = resolve_markdown(
        yaml_src,
        &RenderOptions::default(),
        &ResolveOptions {
            include_front_matter: true,
            normalize_blank_lines: true,
            ..ResolveOptions::default()
        },
    )
    .unwrap();
    assert!(
        raw_yaml.contains("title: \"{{vars.product}} Guide\""),
        "{raw_yaml}"
    );
}

#[test]
fn extract_critic_markup_filters_hidden_editions_and_preserves_structure() {
    let source = "\
# Spec

{++Alice: added text++} {--removed--} {~~old~>new~~} {>>Bob: check<<} {==focus {++nested++}==}

:::internal-only
{++Secret: hidden revision++}
:::
";
    let external = RenderOptions {
        audience: Some(Audience::External),
        ..RenderOptions::default()
    };
    let ext_changes = extract_critic_markup(source, &external).unwrap();
    assert_eq!(ext_changes.len(), 5, "changes: {ext_changes:?}");

    assert_eq!(ext_changes[0].kind, CriticChangeKind::Insertion);
    assert_eq!(ext_changes[0].author.as_deref(), Some("Alice"));
    assert_eq!(ext_changes[0].new_text.as_deref(), Some("added text"));
    assert_eq!(ext_changes[0].span.line, 3);

    assert_eq!(ext_changes[1].kind, CriticChangeKind::Deletion);
    assert_eq!(ext_changes[1].old_text.as_deref(), Some("removed"));

    assert_eq!(ext_changes[2].kind, CriticChangeKind::Substitution);
    assert_eq!(ext_changes[2].old_text.as_deref(), Some("old"));
    assert_eq!(ext_changes[2].new_text.as_deref(), Some("new"));

    assert_eq!(ext_changes[3].kind, CriticChangeKind::Comment);
    assert_eq!(ext_changes[3].author.as_deref(), Some("Bob"));
    assert_eq!(ext_changes[3].new_text.as_deref(), Some("check"));

    assert_eq!(ext_changes[4].kind, CriticChangeKind::Highlight);
    assert_eq!(ext_changes[4].children.len(), 1);
    assert_eq!(ext_changes[4].children[0].kind, CriticChangeKind::Insertion);

    let internal = RenderOptions {
        audience: Some(Audience::Internal),
        ..RenderOptions::default()
    };
    let int_changes = extract_critic_markup(source, &internal).unwrap();
    assert_eq!(int_changes.len(), 6);
    assert_eq!(int_changes[5].author.as_deref(), Some("Secret"));
}

#[test]
fn asset_resolver_fs_confinement_and_project_config_discovery() {
    assert_eq!(
        is_safe_relative_asset_path("./sub/file.md").as_deref(),
        Some("sub/file.md")
    );
    for bad in ["", "../secret", "/etc/passwd", "a\\b", "C:foo", "bad\0name"] {
        assert!(
            is_safe_relative_asset_path(bad).is_none(),
            "should reject unsafe path {bad:?}"
        );
    }

    let mut files = BTreeMap::new();
    files.insert("vars/common.yaml".into(), "product: soraneDocs\n".into());
    files.insert("vars/extra.toml".into(), "edition = \"public\"\n".into());
    files.insert("inc/a.md".into(), "From A.\n{{include:inc/b.md}}\n".into());
    files.insert("inc/b.md".into(), "From B.\n:::include inc/a.md\n".into());
    let mem = MemoryResolver { files };

    let doc = "\
---
vars_file: vars/common.yaml
vars_files:
  - ./vars/extra.toml
---

:::include inc/a.md
";
    let loaded = resolve_document_assets(doc, &mem).unwrap();
    assert_eq!(loaded.vars.get("product"), Some(&json!("soraneDocs")));
    assert_eq!(loaded.vars.get("edition"), Some(&json!("public")));
    assert!(loaded.includes.contains_key("inc/a.md"));
    assert!(loaded.includes.contains_key("inc/b.md"));

    // Filesystem resolver and upward config discovery.
    let tmp = TempDir::new("assets");
    let root = &tmp.path;
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::create_dir_all(root.join("docs/sub")).unwrap();
    fs::write(
        root.join("sorane-mark.toml"),
        "[options]\nheading_ids = \"docs\"\n",
    )
    .unwrap();
    fs::write(root.join("docs/sub/note.md"), "Included from disk.").unwrap();

    let fs_resolver = FsAssetResolver::new(root);
    let from_disk = resolve_document_assets(":::include docs/sub/note.md\n", &fs_resolver).unwrap();
    assert_eq!(
        from_disk
            .includes
            .get("docs/sub/note.md")
            .map(String::as_str),
        Some("Included from disk.")
    );

    #[cfg(unix)]
    {
        let outside = TempDir::new("outside");
        let secret = outside.path.join("secret.md");
        fs::write(&secret, "TOP SECRET").unwrap();
        let link = root.join("escape.md");
        std::os::unix::fs::symlink(&secret, &link).unwrap();
        let err = resolve_document_assets(":::include escape.md\n", &fs_resolver)
            .expect_err("symlink escape must be rejected");
        assert!(err.to_string().contains("escapes base directory"), "{err}");
    }

    let discovered = discover_project_config(&root.join("docs/sub"))
        .unwrap()
        .expect("should find sorane-mark.toml");
    assert_eq!(discovered.0, root.join("sorane-mark.toml"));
    assert_eq!(
        discovered.1.options.expect("options present").heading_ids,
        sorane_mark::HeadingIds::Docs
    );

    // Must stop at inner `.git` boundary and not discover parent config.
    let inner = root.join("nested-repo/sub");
    fs::create_dir_all(root.join("nested-repo/.git")).unwrap();
    fs::create_dir_all(&inner).unwrap();
    assert!(discover_project_config(&inner).unwrap().is_none());
}

#[test]
fn metadata_maps_onto_standalone_and_publication_options() {
    let meta = parse_metadata(
        "\
title: Annual Report
author: Digital Agency
lang: ja
paper: JIS-B5
orientation: landscape
margins:
  top: 20mm
  right: 15mm
  bottom: 22mm
  left: 15mm
writing_mode: tategaki
",
        MetadataFormat::Yaml,
    )
    .unwrap();

    let standalone = StandaloneOptions::from_metadata(&meta);
    assert_eq!(standalone.title.as_deref(), Some("Annual Report"));
    assert_eq!(standalone.lang.as_deref(), Some("ja"));
    assert_eq!(standalone.page_size.as_deref(), Some("JIS-B5 landscape"));
    assert_eq!(
        standalone.page_margin.as_deref(),
        Some("20mm 15mm 22mm 15mm")
    );
    assert_eq!(standalone.writing_mode, WritingMode::Vertical);

    let mut explicit = StandaloneOptions {
        title: Some("Override Title".into()),
        page_size: Some("A4".into()),
        ..StandaloneOptions::default()
    };
    explicit.apply_metadata(&meta);
    assert_eq!(explicit.title.as_deref(), Some("Override Title"));
    assert_eq!(explicit.page_size.as_deref(), Some("A4"));
    assert_eq!(explicit.lang.as_deref(), Some("ja"));

    let mut pub_cfg = PublicationConfig::default();
    pub_cfg.apply_metadata(&meta);
    assert_eq!(pub_cfg.title.as_deref(), Some("Annual Report"));
    assert_eq!(pub_cfg.author.as_deref(), Some("Digital Agency"));
    assert_eq!(pub_cfg.lang.as_deref(), Some("ja"));
    assert_eq!(pub_cfg.size.as_deref(), Some("JIS-B5 landscape"));
    assert_eq!(pub_cfg.margin.as_deref(), Some("20mm 15mm 22mm 15mm"));
    assert_eq!(pub_cfg.writing_mode, WritingMode::Vertical);

    // Reject CSS injection payloads.
    let mut bad_vals = BTreeMap::new();
    bad_vals.insert(
        "size".into(),
        json!("A4; background:url(javascript:alert(1))"),
    );
    bad_vals.insert("margin".into(), json!("10mm; color:red"));
    let bad_meta = Metadata {
        format: MetadataFormat::Yaml,
        values: bad_vals,
    };
    let bad_opts = StandaloneOptions::from_metadata(&bad_meta);
    assert!(bad_opts.page_size.is_none());
    assert!(bad_opts.page_margin.is_none());
}

#[test]
fn source_map_reports_top_level_blocks_and_lines() {
    let source = "\
---
title: Map Test
---

# Title

Intro paragraph.

- Item 1
- Item 2

| A | B |
| --- | --- |
| 1 | 2 |

```rust
fn main() {}
```

```prompt
hello
```

---

:::pagebreak
";
    let map = source_map(source, &RenderOptions::default()).unwrap();
    let kinds: Vec<_> = map.blocks.iter().map(|b| b.kind).collect();
    assert_eq!(
        kinds,
        vec![
            SourceBlockKind::Heading,
            SourceBlockKind::Paragraph,
            SourceBlockKind::List,
            SourceBlockKind::Table,
            SourceBlockKind::CodeBlock,
            SourceBlockKind::Fence,
            SourceBlockKind::Rule,
            SourceBlockKind::PageBreak,
        ],
        "blocks: {:?}",
        map.blocks
    );
    assert_eq!(map.blocks[0].label.as_deref(), Some("Title"));
    assert_eq!(map.blocks[0].span.line, 5);
    assert_eq!(map.blocks[4].label.as_deref(), Some("rust"));
    assert_eq!(map.blocks[5].label.as_deref(), Some("prompt"));
    for pair in map.blocks.windows(2) {
        assert!(pair[0].span.line <= pair[1].span.line);
    }
    assert!(!map.body_spans.is_empty());
}
