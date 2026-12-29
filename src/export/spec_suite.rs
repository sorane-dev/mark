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
        }
    }

    /// Emit a machine-readable JSON handoff manifest (`spec-suite.json`) for downstream
    /// `sorane-typeset` PDF/A-3 assembly and `sorane-xml` verification gates.
    pub fn to_typeset_plan_json(&self) -> Value {
        let chapters = self.flatten_chapters();
        json!({
            "schema_version": SPEC_SUITE_SCHEMA_VERSION,
            "id": self.id,
            "title": self.title,
            "version": self.version,
            "status": self.status,
            "lang": self.lang,
            "author": self.author,
            "pdf_standard": self.pdf_standard.as_deref().unwrap_or("pdf-a3b-ua1"),
            "publication_manifest": "publication.json",
            "spec_ir": "spec-ir.json",
            "attachments": self.attachments,
            "components": self.components,
            "chapters": chapters,
        })
    }
}
