// SPDX-License-Identifier: MIT OR Apache-2.0

//! JSON Schema (Draft 2020-12) generation for `sorane-mark.toml`, `options.json`, `lint.json`, and `spec-suite.toml`.

use serde_json::{Value, json};

/// Configuration file format for which [`json_schema`] produces a JSON Schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SchemaTarget {
    /// `sorane-mark.toml` (`ProjectConfig`).
    ProjectConfig,
    /// Host rendering options JSON (`RenderOptions`).
    RenderOptions,
    /// Linter configuration JSON (`LintOptions`).
    LintOptions,
    /// Multi-repository specification suite manifest (`SpecSuiteManifest`, `spec-suite.toml`).
    SpecSuite,
}

impl SchemaTarget {
    /// Parse a CLI target name (`config`, `options`, `lint`, or `spec-suite`).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "config" | "project" | "sorane-mark.toml" => Some(Self::ProjectConfig),
            "options" | "render" | "render-options" => Some(Self::RenderOptions),
            "lint" | "lint-options" => Some(Self::LintOptions),
            "spec-suite" | "spec_suite" | "spec-suite.toml" | "suite" => Some(Self::SpecSuite),
            _ => None,
        }
    }
}

/// Generate a Draft 2020-12 JSON Schema for the given [`SchemaTarget`].
///
/// # Examples
///
/// ```rust
/// use sorane_mark::{SchemaTarget, json_schema};
///
/// let schema = json_schema(SchemaTarget::RenderOptions);
/// assert_eq!(schema["$schema"], "https://json-schema.org/draft/2020-12/schema");
/// assert!(schema["properties"]["emit_source_lines"].is_object());
/// ```
pub fn json_schema(target: SchemaTarget) -> Value {
    match target {
        SchemaTarget::ProjectConfig => project_config_schema(),
        SchemaTarget::RenderOptions => {
            let mut s = render_options_schema();
            s["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
            s["$id"] = json!("https://sorane.dev/schemas/options.schema.json");
            s["title"] = json!("soraneMark RenderOptions");
            s["description"] = json!(
                "Host rendering options passed to sorane-render --options, sorane-preview --options, sorane-lsp --options, or Wasm render_json."
            );
            s
        }
        SchemaTarget::LintOptions => {
            let mut s = lint_options_schema();
            s["$schema"] = json!("https://json-schema.org/draft/2020-12/schema");
            s["$id"] = json!("https://sorane.dev/schemas/lint.schema.json");
            s["title"] = json!("soraneMark LintOptions");
            s["description"] = json!(
                "Publication linter configuration passed to sorane-render --lint-config or sorane-lsp --lint-config."
            );
            s
        }
        SchemaTarget::SpecSuite => spec_suite_schema(),
    }
}

fn render_options_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "heading_ids": {
                "type": "string",
                "enum": ["sites", "docs"],
                "default": "sites",
                "description": "Policy for automatically generated heading IDs."
            },
            "audience": {
                "type": ["string", "null"],
                "enum": ["external", "internal", null],
                "description": "Force the audience for restricted content, overriding front matter."
            },
            "manual_profile": {
                "type": ["string", "null"],
                "enum": ["student", "instructor", null],
                "description": "Force the training edition, overriding front matter."
            },
            "critic_markup": {
                "type": "string",
                "enum": ["accept", "reject", "review", "preserve"],
                "default": "accept",
                "description": "How to handle CriticMarkup tracked changes and comments."
            },
            "bibliographies": {
                "type": "object",
                "additionalProperties": { "type": "string" },
                "description": "Host-supplied BibTeX or CSL-JSON contents keyed by bibliography path."
            },
            "csl_styles": {
                "type": "object",
                "additionalProperties": { "type": "string" },
                "description": "Host-supplied CSL XML stylesheets keyed by front matter csl: or citation_style: key."
            },
            "glossary": {
                "type": "object",
                "additionalProperties": {
                    "type": "object",
                    "required": ["title", "href"],
                    "properties": {
                        "title": { "type": "string" },
                        "href": { "type": "string" },
                        "description": { "type": ["string", "null"] }
                    }
                },
                "description": "Site-wide glossary entries keyed by [[term:id]] identifier."
            },
            "note_links": {
                "type": "object",
                "additionalProperties": {
                    "type": "object",
                    "required": ["href"],
                    "additionalProperties": false,
                    "properties": {
                        "href": { "type": "string" },
                        "headings": {
                            "type": "object",
                            "additionalProperties": { "type": "string" }
                        }
                    }
                },
                "description": "Published paths and heading anchors for Obsidian wiki note links."
            },
            "image_links": {
                "type": "object",
                "additionalProperties": { "type": "string" },
                "description": "Published image URLs keyed by source-relative attachment path."
            },
            "highlight_code": {
                "type": "boolean",
                "default": false,
                "description": "Apply built-in syntax highlighting to plain fenced code blocks."
            },
            "targets": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Active publication targets (e.g. doc, slides, summary, full, rag)."
            },
            "preserve_speaker_notes": {
                "type": "boolean",
                "default": false,
                "description": "Preserve :::notes / :::speaker-notes containers instead of omitting them."
            },
            "vars": {
                "type": "object",
                "description": "Host-supplied template variables merged under front matter vars:."
            },
            "includes": {
                "type": "object",
                "additionalProperties": { "type": "string" },
                "description": "Host-supplied Markdown snippets keyed by path for :::include / {{include:...}}."
            },
            "emit_source_lines": {
                "type": "boolean",
                "default": false,
                "description": "Emit data-source-line attributes on block HTML elements mapped to 1-based source line numbers."
            },
            "footnotes": {
                "type": "string",
                "enum": ["endnotes", "inline-paged", "paged", "inline"],
                "default": "endnotes",
                "description": "How footnotes are emitted (endnotes by default, or inline-paged for CSS Paged Media)."
            },
            "sectionize": {
                "type": "boolean",
                "default": false,
                "description": "Wrap headings in nested <section> elements and emit DPUB-ARIA roles and .sorane-xref classes."
            },
            "allow_safe_html": {
                "type": "boolean",
                "default": false,
                "description": "Allow a strict, XSS-safe subset of raw HTML tags and attributes instead of escaping them as text."
            },
            "edition_containers": {
                "type": "string",
                "enum": ["unwrap", "preserve-authoring"],
                "default": "unwrap",
                "description": "Whether visible edition containers (:::internal-only, :::answer, etc.) are unwrapped or preserved for authoring pipelines."
            },
            "hard_line_breaks": {
                "type": "boolean",
                "default": false,
                "description": "Render Markdown soft line breaks as hard <br /> breaks inside paragraphs."
            },
            "dialect": {
                "type": "string",
                "enum": [
                    "canonical",
                    "auto",
                    "legacy-v1",
                    "vfm",
                    "zenn",
                    "myst",
                    "obsidian",
                    "aozora",
                    "gfm-alerts"
                ],
                "default": "canonical",
                "description": "Optional transitional input dialect pre-translator applied before canonical soraneMark v2 parsing."
            }
        }
    })
}

fn lint_rule_names() -> &'static [&'static str] {
    &[
        "invalid-typesetting",
        "heading-level-skip",
        "duplicate-heading",
        "broken-fragment-link",
        "broken-relative-link",
        "unused-footnote",
        "render-diagnostic",
        "missing-image-alt",
        "missing-diagram-alt",
        "empty-link-text",
        "generic-link-text",
        "empty-table-header",
        "missing-h1",
        "multiple-h1",
        "missing-document-lang",
        "bare-url-link",
        "unlabeled-code-block",
        "redundant-image-alt",
        "non-descriptive-heading",
        "missing-table-caption",
        "normative-ambiguity",
        "draft-marker",
        "potential-secret",
        "duplicate-policy-id",
        "unresolved-policy-ref",
        "unresolved-entity-ref",
        "unresolved-include",
        "circular-include",
        "unresolved-variable",
        "unresolved-clause-ref",
        "ui-spec-crossref",
        "skill-missing-front-matter",
        "skill-missing-name",
        "skill-missing-description",
        "skill-excessive-length",
        "skill-missing-heading",
        "madr-missing-h1",
        "madr-missing-status",
        "madr-invalid-status",
        "madr-missing-context",
        "madr-missing-decision",
        "madr-missing-consequences",
        "rfc2119-boilerplate",
        "rfc8174-lowercase",
        "iso-directives-verb",
        "iso10241-missing-definition",
        "iso10241-circular-term",
        "abnf-undefined-rule",
        "cddl-undefined-rule",
        "informative-normative-keyword",
        "open-spec-issue",
    ]
}

fn lint_options_schema() -> Value {
    let mut rule_props = serde_json::Map::new();
    let severity_schema = json!({
        "type": "string",
        "enum": ["off", "info", "warning", "error"]
    });
    for &rule in lint_rule_names() {
        rule_props.insert(rule.to_owned(), severity_schema.clone());
    }
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "profile": {
                "type": ["string", "null"],
                "enum": ["gov-accessible", "gov", "agent-skill", "skill", "madr", "adr", "standards", null],
                "description": "Built-in domain lint profile preset."
            },
            "rules": {
                "type": "object",
                "properties": rule_props,
                "additionalProperties": severity_schema,
                "description": "Per-rule severity overrides (off, info, warning, or error)."
            },
            "include_render_diagnostics": {
                "type": "boolean",
                "default": true,
                "description": "Include renderer diagnostics as lint issues."
            },
            "check_fences": {
                "type": "boolean",
                "default": true,
                "description": "Validate fenced diagram and specification blocks during lint."
            },
            "custom_secret_patterns": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Additional regex patterns flagged by potential-secret."
            }
        }
    })
}

fn standalone_options_schema() -> Value {
    let mut schema = json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "title": { "type": ["string", "null"], "description": "Override HTML <title>." },
            "lang": { "type": ["string", "null"], "description": "Override HTML <html lang=\"...\">." },
            "print_styles": { "type": "boolean", "default": true, "description": "Include @media print pagination rules." },
            "embed_json_ld": { "type": "boolean", "default": true, "description": "Embed Schema.org JSON-LD scripts in <head>." },
            "page_size": { "type": ["string", "null"], "description": "CSS @page size declaration (e.g. A4, B5, A5)." },
            "page_margin": { "type": ["string", "null"], "description": "CSS @page margin declaration (e.g. 18mm 16mm)." },
            "writing_mode": {
                "type": "string",
                "enum": ["horizontal", "vertical"],
                "default": "horizontal",
                "description": "Document writing mode (horizontal-tb or vertical-rl)."
            },
            "spread": { "type": "boolean", "default": false, "description": "Emit asymmetric @page :left and :right spread rules." },
            "print_link_urls": { "type": "boolean", "default": true, "description": "Print external HTTP(S) link URLs after anchor text in print media." },
            "target_counter_pages": { "type": "boolean", "default": false, "description": "Emit CSS target-counter() page numbers for TOC and cross-references." },
            "layout_styles": { "type": "boolean", "default": true, "description": "Include default standalone screen layout CSS." },
            "embed_base_css": { "type": "boolean", "default": true, "description": "Embed BASE_CSS inside the generated <style> element." },
            "css_layer": { "type": "boolean", "default": false, "description": "Wrap embedded BASE_CSS inside @layer sorane-base." },
            "stylesheets": {
                "type": "array",
                "items": { "type": "string" },
                "description": "External stylesheet URLs linked in <head>."
            },
            "include_title_page": { "type": "boolean", "default": false, "description": "Emit a <section class=\"sorane-titlepage\" role=\"doc-titlepage\"> cover block." },
            "paged_footnotes_css": { "type": "boolean", "default": false, "description": "Include CSS Paged Media @footnote and float: footnote rules." },
            "columns": { "type": ["integer", "null"], "minimum": 1, "maximum": 6, "description": "Multi-column count for @media print." },
            "column_separator": { "type": "boolean", "default": false, "description": "Emit column-rule when columns >= 2." },
            "header": { "type": ["string", "null"], "description": "Custom running header text." },
            "footer": { "type": ["string", "null"], "description": "Custom running footer text ({page}/{pages} supported)." },
            "watermark": { "type": ["string", "null"], "description": "Diagonal watermark text rendered as SVG data URI on @page." },
            "classification": { "type": ["string", "null"], "description": "Sensitivity or classification label (TLP, 機密区分, etc.)." },
            "font_family": { "type": ["string", "null"], "description": "Primary print body font family." },
            "east_asian_font": { "type": ["string", "null"], "description": "East Asian / CJK print font family." },
            "font_size": { "type": ["string", "null"], "description": "Base print body font size (e.g. 10.5pt)." },
            "line_height": { "type": ["string", "null"], "description": "Print line height or line pitch (e.g. 1.65 or 18pt)." },
            "page_grid": { "type": ["string", "null"], "description": "Page grid preset/label emitted as sorane.page-grid metadata." },
            "indent_paragraphs": { "type": ["string", "null"], "description": "Paragraph first-line indentation (e.g. 1em)." },
            "hanging_indent": { "type": ["string", "null"], "description": "Paragraph hanging indentation (e.g. 1.5em)." },
            "cover_page": { "type": "boolean", "default": false, "description": "Place .sorane-titlepage on a dedicated @page cover with TLP markings when configured." },
            "design_system": { "type": ["string", "null"], "description": "Design system preset identifier (gov, academic, book, common)." }
        }
    });
    schema["properties"]["typesetting"] = json!({
        "type":"object","additionalProperties":false,"required":["profile"],
        "properties":{
            "profile":{"enum":["jp-general","jp-government","jp-diet-bill","jp-amendment","jp-gazette","jp-book","jp-report"]},
            "writing_mode":{"enum":["horizontal","vertical","vertical-rl","horizontal-tb"]},
            "font":{"enum":["mincho","gothic"]},
            "grid":{"type":"object","additionalProperties":false,"required":["characters","lines"],
                "properties":{"characters":{"type":"integer","minimum":1,"maximum":200},"lines":{"type":"integer","minimum":1,"maximum":200}}}
        }
    });
    schema["properties"]["prepress"] = json!({
        "anyOf": [prepress_config_schema(), { "type": "null" }],
        "description": "Prepress, bleed/marks, PDF/X, and imposition settings aligned with sorane-typeset."
    });
    schema
}

fn prepress_config_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "bleed": { "type": ["string", "null"], "description": "CSS @page bleed width (e.g. 3mm, 8.5pt)." },
            "marks": { "type": ["string", "null"], "description": "CSS @page printer marks (none, crop, cross, crop cross)." },
            "marks_style": { "type": ["string", "null"], "enum": ["western", "japanese", null], "description": "Print mark convention." },
            "imposition": { "type": ["string", "null"], "enum": ["none", "spread", "booklet", null], "description": "Sheetfed imposition mode." },
            "binding": { "type": ["string", "null"], "enum": ["left", "right", null], "description": "Physical binding edge (left or right)." },
            "signature_pages": { "type": ["integer", "null"], "minimum": 4, "maximum": 128, "description": "Pages per signature for booklet imposition." },
            "collation_marks": { "type": "boolean", "default": false, "description": "Emit stepped spine collation marks." },
            "color_bars": { "type": "boolean", "default": false, "description": "Emit print color bars." },
            "page_info": { "type": "boolean", "default": false, "description": "Emit page slug/info lines outside trim box." },
            "pdf_standard": { "type": ["string", "null"], "description": "Target PDF standard (pdfa-2b, pdfa-3b, pdfa-4, pdfx-4, pdfx-6, pdfua-1)." },
            "cmyk_profile": { "type": ["string", "null"], "description": "Path or identifier of CMYK ICC OutputIntent profile." },
            "output_intent_name": { "type": ["string", "null"], "description": "Human-readable OutputIntent condition name." },
            "convert_rgb_to_cmyk": { "type": "boolean", "default": false, "description": "Convert RGB paints to CMYK during prepress export." },
            "overprint_black_text": { "type": "boolean", "default": false, "description": "Overprint black body text in PDF/X workflows." }
        }
    })
}

fn publication_config_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "title": { "type": ["string", "null"], "description": "Publication title." },
            "author": { "type": ["string", "null"], "description": "Author or issuing organization." },
            "lang": { "type": ["string", "null"], "description": "BCP 47 language tag (e.g. ja, en)." },
            "size": { "type": ["string", "null"], "description": "CSS @page size (e.g. A4, B5)." },
            "margin": { "type": ["string", "null"], "description": "CSS @page margin (e.g. 18mm 16mm)." },
            "writing_mode": {
                "type": "string",
                "enum": ["horizontal", "vertical"],
                "default": "horizontal",
                "description": "Publication writing direction (ltr or rtl vertical)."
            },
            "theme": { "type": ["string", "null"], "description": "Optional theme YAML path or Vivliostyle theme name." },
            "entries": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Ordered chapter source paths relative to the project root."
            },
            "toc": { "type": "boolean", "default": true, "description": "Generate toc.html navigation document for multi-entry publications." },
            "toc_title": { "type": ["string", "null"], "description": "Heading label for generated toc.html." },
            "toc_depth": { "type": "integer", "minimum": 1, "maximum": 6, "default": 2, "description": "Maximum heading level included in generated toc.html." },
            "heading_numbers": { "type": "boolean", "default": false, "description": "Emit automatic CSS Counters heading numbering rules." },
            "heading_number_depth": { "type": "integer", "minimum": 0, "maximum": 6, "default": 3, "description": "Maximum heading level to number when heading_numbers is enabled." },
            "heading_number_style": {
                "type": ["string", "null"],
                "enum": ["auto", "chapter-ja", "chapter-ja-kanji", "chapter-en", "decimal", "decimal-dot", null],
                "description": "Preset format for automatic heading numbering."
            },
            "chapter_counter_style": { "type": ["string", "null"], "description": "CSS Counter Style name for chapter numbers (e.g. decimal, japanese-informal)." },
            "appendix_counter_style": { "type": ["string", "null"], "description": "CSS Counter Style name for appendix numbers (default upper-alpha)." },
            "frontmatter_roman_pages": { "type": "boolean", "default": false, "description": "Use lower-roman page numbers in front matter and reset page counter to 1 at main matter." },
            "output": { "type": ["string", "null"], "description": "Output filename written to vivliostyle.config.js (e.g. book.pdf)." },
            "spread": { "type": "boolean", "default": false, "description": "Emit asymmetric :left/:right spread page margin boxes." },
            "inline_footnotes": { "type": "boolean", "default": true, "description": "Render footnotes inline for CSS Paged Media." },
            "sectionize": { "type": "boolean", "default": true, "description": "Wrap headings in nested <section> elements with DPUB-ARIA roles." },
            "allow_safe_html": { "type": "boolean", "default": false, "description": "Allow a strict, XSS-safe subset of raw HTML tags and attributes in chapter Markdown." },
            "target_counter_pages": { "type": "boolean", "default": true, "description": "Emit target-counter() page number rules for TOC and cross-references." },
            "prepress": {
                "anyOf": [prepress_config_schema(), { "type": "null" }],
                "description": "Prepress, bleed/marks, PDF/X, and imposition settings aligned with sorane-typeset."
            }
        }
    })
}

fn chunk_options_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "max_chars": { "type": ["integer", "null"], "minimum": 1, "description": "Maximum characters per chunk." },
            "max_heading_level": { "type": "integer", "minimum": 1, "maximum": 6, "default": 6 },
            "include_code_in_text": { "type": "boolean", "default": true },
            "overlap_chars": { "type": "integer", "minimum": 0, "default": 0 },
            "attach_referenced_footnotes": { "type": "boolean", "default": false },
            "repeat_table_headers": { "type": "boolean", "default": false },
            "expand_structured_fences": { "type": "boolean", "default": false },
            "doc_id": { "type": ["string", "null"] }
        }
    })
}

fn ai_markdown_options_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "include_front_matter": { "type": "boolean", "default": false },
            "expand_structured_fences": { "type": "boolean", "default": true },
            "strip_layout_containers": { "type": "boolean", "default": true },
            "normalize_blank_lines": { "type": "boolean", "default": true }
        }
    })
}

fn llms_options_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "title": { "type": "string", "default": "Documentation" },
            "summary": { "type": ["string", "null"] },
            "notes": { "type": ["string", "null"] },
            "base_url": { "type": ["string", "null"] },
            "default_section": { "type": "string", "default": "Docs" },
            "ai_markdown": ai_markdown_options_schema()
        }
    })
}

fn profile_config_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "options": render_options_schema(),
            "lint": lint_options_schema(),
            "theme": { "type": "string" },
            "theme_tokens_css": { "type": "string" },
            "theme_tokens_json": { "type": "string" },
            "theme_light": { "type": "string" },
            "theme_dark": { "type": "string" },
            "standalone": standalone_options_schema(),
            "cache_dir": { "type": "string" },
            "include_dir": { "type": "string" },
            "vars_files": { "type": "array", "items": { "type": "string" } },
            "chunks": chunk_options_schema(),
            "llms": llms_options_schema()
        }
    })
}

fn project_config_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://sorane.dev/schemas/sorane-mark.toml.schema.json",
        "title": "soraneMark Project Configuration (sorane-mark.toml)",
        "description": "Repository or workspace defaults loaded by sorane-render, sorane-preview, and sorane-lsp.",
        "type": "object",
        "additionalProperties": false,
        "properties": {
            "options": render_options_schema(),
            "lint": lint_options_schema(),
            "theme": { "type": "string", "description": "Default theme preset name (auto, light, dark) or relative YAML path." },
            "theme_tokens_css": { "type": "string", "description": "Relative path to CSS design tokens accompanying theme." },
            "theme_tokens_json": { "type": "string", "description": "Relative path to DTCG JSON design tokens accompanying theme." },
            "theme_light": { "type": "string", "description": "Relative path to light theme YAML for dual-theme outputs." },
            "theme_dark": { "type": "string", "description": "Relative path to dark theme YAML for dual-theme outputs." },
            "standalone": standalone_options_schema(),
            "cache_dir": { "type": "string", "description": "Persistent fence cache directory path." },
            "include_dir": { "type": "string", "description": "Directory containing reusable Markdown include snippets." },
            "vars_files": {
                "type": "array",
                "items": { "type": "string" },
                "description": "Variable files (.yaml, .yml, .json, .toml) merged before CLI --vars."
            },
            "chunks": chunk_options_schema(),
            "llms": llms_options_schema(),
            "publication": publication_config_schema(),
            "profiles": {
                "type": "object",
                "additionalProperties": profile_config_schema(),
                "description": "Named edition/target profile overrides under [profiles.<name>]."
            }
        }
    })
}

fn spec_suite_component_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["id", "chapters"],
        "properties": {
            "id": {
                "type": "string",
                "minLength": 1,
                "maxLength": 64,
                "pattern": "^[A-Za-z0-9_-]+$",
                "description": "Short ASCII identifier for the component (e.g. mark, typeset, xml)."
            },
            "title": {
                "type": ["string", "null"],
                "description": "Optional human-readable component title."
            },
            "root": {
                "type": ["string", "null"],
                "description": "Component root directory relative to the suite manifest (defaults to '.')."
            },
            "chapters": {
                "type": "array",
                "minItems": 1,
                "items": { "type": "string", "minLength": 1 },
                "description": "Ordered Markdown chapter paths relative to root."
            },
            "schemas": {
                "type": "array",
                "items": { "type": "string", "minLength": 1 },
                "description": "Optional schema/grammar files relative to root tracked for Single Source of Truth embedding."
            }
        }
    })
}

fn spec_suite_manifest_object_schema() -> Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["id", "title", "components"],
        "properties": {
            "id": {
                "type": "string",
                "minLength": 1,
                "description": "Stable specification suite identifier (e.g. SORANE-STACK-SPEC)."
            },
            "title": {
                "type": "string",
                "minLength": 1,
                "description": "Human-readable suite title."
            },
            "version": {
                "type": ["string", "null"],
                "description": "Optional suite version string (e.g. 1.0.0-draft)."
            },
            "status": {
                "type": ["string", "null"],
                "description": "Optional standards maturity status (e.g. draft, cr, stable)."
            },
            "lang": {
                "type": ["string", "null"],
                "description": "BCP 47 language tag (e.g. en, ja)."
            },
            "author": {
                "type": ["string", "null"],
                "description": "Author or issuing working group."
            },
            "size": {
                "type": ["string", "null"],
                "description": "CSS @page size (e.g. A4, B5)."
            },
            "margin": {
                "type": ["string", "null"],
                "description": "CSS @page margin (e.g. 22mm 20mm)."
            },
            "writing_mode": {
                "type": "string",
                "enum": ["horizontal", "vertical"],
                "default": "horizontal",
                "description": "Reading/writing direction (horizontal or vertical)."
            },
            "spread": {
                "type": "boolean",
                "default": false,
                "description": "Emit asymmetric :left/:right spread page margin boxes."
            },
            "toc": {
                "type": "boolean",
                "default": true,
                "description": "Generate a unified toc.html navigation document."
            },
            "toc_title": {
                "type": ["string", "null"],
                "description": "Heading label for the generated toc.html."
            },
            "pdf_standard": {
                "type": ["string", "null"],
                "enum": ["default", "pdf-a2b", "pdf-a3b", "pdf-a3b-ua1", "pdf-a2b-ua1", "pdf-a4", "pdf-ua1", "pdf-x4", null],
                "description": "Target PDF standard passed to sorane-typeset (defaults to pdf-a3b-ua1)."
            },
            "shared_vars": {
                "type": "array",
                "items": { "type": "string", "minLength": 1 },
                "description": "Shared variable files (.yaml, .json, .toml) relative to the manifest directory."
            },
            "shared_glossary": {
                "type": "array",
                "items": { "type": "string", "minLength": 1 },
                "description": "Shared glossary YAML/JSON files relative to the manifest directory."
            },
            "attachments": {
                "type": "array",
                "items": { "type": "string", "minLength": 1 },
                "description": "PDF/A-3 associated-file attachment specifications (PATH[:MIME[:DESC]])."
            },
            "watermark": {
                "type": ["string", "null"],
                "description": "Optional diagonal page watermark text (e.g. DRAFT)."
            },
            "classification": {
                "type": ["string", "null"],
                "description": "Optional sensitivity or TLP classification label (e.g. TLP:CLEAR)."
            },
            "header": {
                "type": ["string", "null"],
                "description": "Optional running header text override."
            },
            "footer": {
                "type": ["string", "null"],
                "description": "Optional running footer text or {page}/{pages} template override."
            },
            "cover_page": {
                "type": "boolean",
                "default": false,
                "description": "Enable dedicated @page cover rules for cover pages."
            },
            "components": {
                "type": "array",
                "minItems": 1,
                "items": { "$ref": "#/$defs/component" },
                "description": "Ordered component repositories contributing chapters to this suite."
            }
        }
    })
}

fn spec_suite_schema() -> Value {
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "$id": "https://sorane.dev/schemas/spec-suite.toml.schema.json",
        "title": "soraneMark Specification Suite Manifest (spec-suite.toml)",
        "description": "Multi-repository specification suite manifest passed to sorane-render --spec-suite (either top-level fields or nested under [spec-suite] / [spec_suite]).",
        "$defs": {
            "component": spec_suite_component_schema(),
            "manifest": spec_suite_manifest_object_schema()
        },
        "oneOf": [
            { "$ref": "#/$defs/manifest" },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["spec-suite"],
                "properties": {
                    "spec-suite": { "$ref": "#/$defs/manifest" }
                }
            },
            {
                "type": "object",
                "additionalProperties": false,
                "required": ["spec_suite"],
                "properties": {
                    "spec_suite": { "$ref": "#/$defs/manifest" }
                }
            }
        ]
    })
}
