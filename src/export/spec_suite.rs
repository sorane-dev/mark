// SPDX-License-Identifier: MIT OR Apache-2.0

//! Multi-repository specification suite manifest (`[spec-suite]` / `[spec_suite]`).
//!
//! Aggregates ordered specification chapters, shared variables/glossaries, schemas, and PDF/A-3
//! attachment specifications across multiple component repositories into a single WebPub and
//! PDF/A-3 publication plan.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{ConfigError, PublicationConfig, WritingMode, util::default_true};

/// Maximum number of chapters permitted across a single specification suite.
pub const MAX_SPEC_SUITE_CHAPTERS: usize = 2048;

/// Schema version tag emitted by [`SpecSuiteManifest::to_typeset_plan_json`].
pub const SPEC_SUITE_SCHEMA_VERSION: &str = "sorane-mark/spec-suite/v1";

/// One component repository (or sub-specification) within a [`SpecSuiteManifest`].
#[non_exhaustive]
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SpecSuiteComponent {
    /// Short identifier for the component (e.g. `"mark"`, `"typeset"`, `"xml"`).
    pub id: String,
    /// Optional human-readable component title.
    pub title: Option<String>,
    /// Component root directory relative to the suite manifest (defaults to `"."`).
    pub root: Option<String>,
    /// Ordered Markdown chapter paths relative to `root`.
    pub chapters: Vec<String>,
    /// Optional schema/grammar files relative to `root` tracked for Single Source of Truth embedding.
    pub schemas: Vec<String>,
}

/// Flattened reading-order chapter specification computed from a [`SpecSuiteManifest`].
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SpecSuiteChapterSpec {
    /// Owning component identifier.
    pub component_id: String,
    /// Component root path relative to the manifest directory.
    pub component_root: String,
    /// Source Markdown path relative to `component_root`.
    pub source_path: String,
    /// Deterministic output HTML path relative to the publication output directory.
    pub output_url: String,
}

/// Staged PDF/A-3 associated-file artifact emitted in `spec-suite.json` for `sorane-typeset --attach`
/// and downstream `sorane-xml` / `sorane-pdf` `/EmbeddedFiles` verification.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct SpecSuiteAttachment {
    /// Relative path inside the generated publication output directory.
    pub path: String,
    /// MIME media type (e.g. `application/json`, `application/yaml`, `text/plain`).
    pub mime_type: String,
    /// PDF/A-3 `/AFRelationship` role (`Data`, `Source`, `Alternative`, or `Supplement`).
    pub relationship: String,
    /// Optional human-readable attachment description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Lowercase hex SHA-256 digest of the staged file bytes.
    pub sha256: String,
    /// Exact byte size of the staged file.
    pub size_bytes: usize,
    /// Ready-to-pass `sorane-typeset --attach` argument (`PATH:MIME[:DESC]`).
    pub typeset_attach_arg: String,
}

impl SpecSuiteAttachment {
    /// Construct a staged attachment record from its output-relative path and raw bytes.
    pub fn from_bytes(
        path: impl Into<String>,
        bytes: &[u8],
        explicit_mime: Option<&str>,
        explicit_relationship: Option<&str>,
        description: Option<String>,
    ) -> Self {
        let path = path.into();
        let mime_type = explicit_mime
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| infer_attachment_mime(&path).to_owned());
        let relationship = explicit_relationship
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| infer_attachment_relationship(&path).to_owned());
        let clean_desc = description
            .map(|d| d.trim().replace(['\r', '\n'], " "))
            .filter(|d| !d.is_empty());
        let typeset_attach_arg = match &clean_desc {
            Some(desc) => format!("{path}:{mime_type}:{desc}"),
            None => format!("{path}:{mime_type}"),
        };
        let mut hasher = crate::util::Sha256::new();
        hasher.update(bytes);
        let digest = hasher.finalize();
        let mut sha256 = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(sha256, "{b:02x}");
        }
        Self {
            path,
            mime_type,
            relationship,
            description: clean_desc,
            sha256,
            size_bytes: bytes.len(),
            typeset_attach_arg,
        }
    }
}

fn infer_attachment_mime(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".schema.json") {
        "application/schema+json"
    } else if lower.ends_with(".json") || lower.ends_with(".jsonld") {
        "application/json"
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        "application/yaml"
    } else if lower.ends_with(".toml") {
        "application/toml"
    } else if lower.ends_with(".xml") || lower.ends_with(".xsd") || lower.ends_with(".xsl") {
        "application/xml"
    } else if lower.ends_with(".csv") {
        "text/csv"
    } else if lower.ends_with(".md") || lower.ends_with(".markdown") {
        "text/markdown"
    } else if lower.ends_with(".abnf")
        || lower.ends_with(".ebnf")
        || lower.ends_with(".cddl")
        || lower.ends_with(".sql")
        || lower.ends_with(".graphql")
        || lower.ends_with(".gql")
        || lower.ends_with(".proto")
        || lower.ends_with(".txt")
    {
        "text/plain"
    } else {
        "application/octet-stream"
    }
}

fn infer_attachment_relationship(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".schema.json")
        || lower.ends_with(".abnf")
        || lower.ends_with(".ebnf")
        || lower.ends_with(".cddl")
        || lower.ends_with(".xsd")
        || lower.ends_with(".proto")
        || lower.ends_with(".graphql")
        || lower.ends_with(".gql")
        || lower.ends_with(".sql")
    {
        "Source"
    } else {
        "Data"
    }
}

/// Multi-repository specification suite manifest (`[spec-suite]` or `[spec_suite]`).
#[non_exhaustive]
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct SpecSuiteManifest {
    /// Stable specification suite identifier (e.g. `"SORANE-STACK-SPEC"`).
    pub id: String,
    /// Human-readable suite title.
    pub title: String,
    /// Optional suite version string (e.g. `"1.0.0-draft"`).
    pub version: Option<String>,
    /// Optional standards maturity status (e.g. `"draft"`, `"cr"`, `"stable"`).
    pub status: Option<String>,
    /// BCP 47 language tag (e.g. `"en"`, `"ja"`).
    pub lang: Option<String>,
    /// Author or issuing working group.
    pub author: Option<String>,
    /// CSS `@page` size (e.g. `"A4"`, `"B5"`).
    pub size: Option<String>,
    /// CSS `@page` margin (e.g. `"22mm 20mm"`).
    pub margin: Option<String>,
    /// Reading/writing direction (`"horizontal"` or `"vertical"`).
    pub writing_mode: WritingMode,
    /// Emit asymmetric `:left` / `:right` spread page margin boxes.
    pub spread: bool,
    /// Generate a unified `toc.html` navigation document.
    #[serde(default = "default_true")]
    pub toc: bool,
    /// Heading label for the generated `toc.html`.
    pub toc_title: Option<String>,
    /// Target PDF standard passed to `sorane-typeset` (e.g. `"pdf-a3b-ua1"`).
    pub pdf_standard: Option<String>,
    /// Shared variable files (`.yaml`, `.json`, `.toml`) relative to the manifest directory.
    pub shared_vars: Vec<String>,
    /// Shared glossary YAML/JSON files relative to the manifest directory.
    pub shared_glossary: Vec<String>,
    /// PDF/A-3 associated-file attachment specifications (`PATH[:MIME[:DESC]]`).
    pub attachments: Vec<String>,
    /// Optional diagonal page watermark text (e.g. `"DRAFT"`).
    pub watermark: Option<String>,
    /// Optional sensitivity or TLP classification label (e.g. `"TLP:CLEAR"`).
    pub classification: Option<String>,
    /// Optional running header text override.
    pub header: Option<String>,
    /// Optional running footer text or `{page}`/`{pages}` template override.
    pub footer: Option<String>,
    /// Enable dedicated `@page cover` rules for cover pages.
    pub cover_page: bool,
    /// Ordered component repositories contributing chapters to this suite.
    pub components: Vec<SpecSuiteComponent>,
}

impl Default for SpecSuiteManifest {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            version: None,
            status: None,
            lang: None,
            author: None,
            size: None,
            margin: None,
            writing_mode: WritingMode::Horizontal,
            spread: false,
            toc: true,
            toc_title: None,
            pdf_standard: None,
            shared_vars: Vec::new(),
            shared_glossary: Vec::new(),
            attachments: Vec::new(),
            watermark: None,
            classification: None,
            header: None,
            footer: None,
            cover_page: false,
            components: Vec::new(),
        }
    }
}

#[derive(Deserialize)]
struct SuiteEnvelope {
    #[serde(alias = "spec-suite")]
    spec_suite: Option<SpecSuiteManifest>,
}

fn is_valid_component_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn html_rel_path(component_id: &str, chapter_rel: &str) -> String {
    let normalized = chapter_rel.trim().replace('\\', "/");
    let stripped = normalized.strip_prefix("./").unwrap_or(&normalized);
    let lower = stripped.to_ascii_lowercase();
    let stem = if let Some(prefix) = lower.strip_suffix(".markdown") {
        &stripped[..prefix.len()]
    } else if let Some(prefix) = lower.strip_suffix(".md") {
        &stripped[..prefix.len()]
    } else {
        stripped
    };
    format!("{component_id}/{stem}.html")
}

impl SpecSuiteManifest {
    /// Parse a `[spec-suite]` or `[spec_suite]` TOML manifest (standalone or embedded inside a
    /// larger `sorane-mark.toml` document) and validate its structure.
    pub fn from_toml(toml_text: &str) -> Result<Self, ConfigError> {
        let envelope: SuiteEnvelope = toml::from_str(toml_text)
            .map_err(|err| ConfigError::new(format!("invalid spec-suite TOML: {err}")))?;
        let suite = match envelope.spec_suite {
            Some(suite) => suite,
            None => toml::from_str(toml_text)
                .map_err(|err| ConfigError::new(format!("invalid spec-suite TOML: {err}")))?,
        };
        suite.validate()?;
        Ok(suite)
    }

    /// Validate identifiers, paths, and chapter bounds.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.id.trim().is_empty() {
            return Err(ConfigError::new("spec-suite requires a non-empty `id`"));
        }
        if self.title.trim().is_empty() {
            return Err(ConfigError::new("spec-suite requires a non-empty `title`"));
        }
        if self.components.is_empty() {
            return Err(ConfigError::new(
                "spec-suite requires at least one `[[spec_suite.components]]` entry",
            ));
        }
        let mut seen_ids = BTreeSet::new();
        let mut total_chapters = 0usize;
        for comp in &self.components {
            if !is_valid_component_id(&comp.id) {
                return Err(ConfigError::new(format!(
                    "invalid component id {:?} (use ASCII alphanumeric, '-', or '_')",
                    comp.id
                )));
            }
            if !seen_ids.insert(comp.id.clone()) {
                return Err(ConfigError::new(format!(
                    "duplicate component id {:?} in spec-suite",
                    comp.id
                )));
            }
            if comp.chapters.is_empty() {
                return Err(ConfigError::new(format!(
                    "component {:?} has no chapters declared",
                    comp.id
                )));
            }
            for ch in &comp.chapters {
                if crate::assets::is_safe_relative_asset_path(ch).is_none() {
                    return Err(ConfigError::new(format!(
                        "component {:?} chapter path {:?} must be a safe relative path",
                        comp.id, ch
                    )));
                }
                total_chapters += 1;
                if total_chapters > MAX_SPEC_SUITE_CHAPTERS {
                    return Err(ConfigError::new(format!(
                        "spec-suite exceeds {MAX_SPEC_SUITE_CHAPTERS} chapters"
                    )));
                }
            }
            for schema in &comp.schemas {
                if crate::assets::is_safe_relative_asset_path(schema).is_none() {
                    return Err(ConfigError::new(format!(
                        "component {:?} schema path {:?} must be a safe relative path",
                        comp.id, schema
                    )));
                }
            }
        }
        Ok(())
    }

    /// Return all chapters across all components in deterministic reading order.
    pub fn flatten_chapters(&self) -> Vec<SpecSuiteChapterSpec> {
        let mut out = Vec::new();
        for comp in &self.components {
            let root = comp
                .root
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(".")
                .to_owned();
            for ch in &comp.chapters {
                out.push(SpecSuiteChapterSpec {
                    component_id: comp.id.clone(),
                    component_root: root.clone(),
                    source_path: ch.clone(),
                    output_url: html_rel_path(&comp.id, ch),
                });
            }
        }
        out
    }

    /// Convert this specification suite into a [`PublicationConfig`] suitable for WebPub /
    /// Vivliostyle / `sorane-typeset` builds.
    pub fn to_publication_config(&self) -> PublicationConfig {
        let entries = self
            .flatten_chapters()
            .into_iter()
            .map(|c| c.output_url)
            .collect();
        PublicationConfig {
            title: Some(self.title.clone()),
            author: self.author.clone(),
            lang: self.lang.clone(),
            size: self.size.clone(),
            margin: self.margin.clone(),
            writing_mode: self.writing_mode,
            theme: None,
            entries,
            toc: self.toc,
            toc_title: self.toc_title.clone(),
            output: Some(format!("{}.pdf", self.id.to_ascii_lowercase())),
            spread: self.spread,
            inline_footnotes: true,
            sectionize: true,
            allow_safe_html: false,
            target_counter_pages: true,
            ..PublicationConfig::default()
        }
    }

    /// Emit a machine-readable JSON handoff manifest (`spec-suite.json`) for downstream
    /// `sorane-typeset` PDF/A-3 assembly and `sorane-xml` verification gates.
    pub fn to_typeset_plan_json(&self) -> Value {
        self.to_typeset_plan_json_with_attachments(&[])
    }

    /// Emit a machine-readable JSON handoff manifest (`spec-suite.json`) enriched with staged
    /// PDF/A-3 attachment records (SHA-256, MIME type, `/AFRelationship`) and ready-to-pass
    /// `sorane-typeset` CLI arguments.
    pub fn to_typeset_plan_json_with_attachments(&self, staged: &[SpecSuiteAttachment]) -> Value {
        let chapters = self.flatten_chapters();
        let pdf_standard = self.pdf_standard.as_deref().unwrap_or("pdf-a3b-ua1");
        let mut typeset_args = vec![
            "--from".to_owned(),
            "webpub".to_owned(),
            "publication.json".to_owned(),
            "--pdf-standard".to_owned(),
            pdf_standard.to_owned(),
        ];
        for att in staged {
            typeset_args.push("--attach".to_owned());
            typeset_args.push(att.typeset_attach_arg.clone());
        }
        json!({
            "schema_version": SPEC_SUITE_SCHEMA_VERSION,
            "id": self.id,
            "title": self.title,
            "version": self.version,
            "status": self.status,
            "lang": self.lang,
            "author": self.author,
            "pdf_standard": pdf_standard,
            "publication_manifest": "publication.json",
            "spec_ir": "spec-ir.json",
            "attachments": self.attachments,
            "staged_attachments": staged,
            "typeset_args": typeset_args,
            "components": self.components,
            "chapters": chapters,
        })
    }
}
