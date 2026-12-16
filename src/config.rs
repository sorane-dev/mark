// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure-Rust project configuration (`sorane-mark.toml`) parsing.

use std::{collections::BTreeMap, error::Error, fmt};

use serde::Deserialize;

use crate::{ChunkOptions, LintOptions, RenderOptions, StandaloneOptions};

/// Error returned when parsing or validating a [`ProjectConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(String);

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for ConfigError {}

/// Named profile overrides declared under `[profiles.<name>]` in `sorane-mark.toml`.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfileConfig {
    /// Overrides merged onto root `[options]`.
    pub options: Option<RenderOptions>,
    /// Overrides merged onto root `[lint]`.
    pub lint: Option<LintOptions>,
    /// Override `theme`.
    pub theme: Option<String>,
    /// Override `theme_tokens_css`.
    pub theme_tokens_css: Option<String>,
    /// Override `theme_tokens_json`.
    pub theme_tokens_json: Option<String>,
    /// Override `theme_light` (requires `theme = "auto"` or omitted `theme`).
    pub theme_light: Option<String>,
    /// Override `theme_dark` (requires `theme = "auto"` or omitted `theme`).
    pub theme_dark: Option<String>,
    /// Overrides merged onto root `[standalone]`.
    pub standalone: Option<StandaloneOptions>,
    /// Override `cache_dir`.
    pub cache_dir: Option<String>,
    /// Override `include_dir`.
    pub include_dir: Option<String>,
    /// Additional variable files loaded after root `vars_files`.
    pub vars_files: Vec<String>,
    /// Overrides merged onto root `[chunks]`.
    pub chunks: Option<ChunkOptions>,
}

/// Repository or workspace configuration loaded from `sorane-mark.toml`.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProjectConfig {
    /// Default Markdown rendering options (`[options]`).
    pub options: Option<RenderOptions>,
    /// Default lint configuration (`[lint]`).
    pub lint: Option<LintOptions>,
    /// Relative path to the default theme YAML file.
    pub theme: Option<String>,
    /// Relative path to CSS design tokens accompanying `theme`.
    pub theme_tokens_css: Option<String>,
    /// Relative path to DTCG JSON design tokens accompanying `theme`.
    pub theme_tokens_json: Option<String>,
    /// Optional light theme YAML path for dual-theme outputs.
    pub theme_light: Option<String>,
    /// Optional dark theme YAML path for dual-theme outputs.
    pub theme_dark: Option<String>,
    /// Default standalone HTML options (`[standalone]`).
    pub standalone: Option<StandaloneOptions>,
    /// Optional persistent fence cache directory path.
    pub cache_dir: Option<String>,
    /// Directory containing reusable Markdown include snippets (`::: include` / `{{include:...}}`).
    pub include_dir: Option<String>,
    /// Variable files (`.yaml`, `.yml`, `.json`, `.toml`) merged before CLI `--vars`.
    pub vars_files: Vec<String>,
    /// Default options for `--chunks-json` / `--chunks-jsonl`.
    pub chunks: Option<ChunkOptions>,
    /// Named edition/target profiles declared under `[profiles.<name>]`.
    pub profiles: BTreeMap<String, ProfileConfig>,
}

fn validate_theme_fields(
    theme: Option<&str>,
    theme_tokens_css: Option<&str>,
    theme_tokens_json: Option<&str>,
    theme_light: Option<&str>,
    theme_dark: Option<&str>,
    context: &str,
) -> Result<(), ConfigError> {
    if theme_tokens_css.is_some() && theme_tokens_json.is_some() {
        return Err(ConfigError(format!(
            "{context} cannot set both theme_tokens_css and theme_tokens_json"
        )));
    }
    if (theme_tokens_css.is_some() || theme_tokens_json.is_some()) && theme.is_none() {
        return Err(ConfigError(
            "theme_tokens_css / theme_tokens_json require theme to be set".into(),
        ));
    }
    if theme == Some("auto") && (theme_tokens_css.is_some() || theme_tokens_json.is_some()) {
        return Err(ConfigError(
            "theme = \"auto\" cannot be combined with theme_tokens_css or theme_tokens_json".into(),
        ));
    }
    if (theme_light.is_some() || theme_dark.is_some()) && theme.is_some_and(|t| t != "auto") {
        return Err(ConfigError(
            "theme_light and theme_dark require theme = \"auto\" or omitting theme".into(),
        ));
    }
    Ok(())
}

fn merge_render_options(base: &RenderOptions, overlay: &RenderOptions) -> RenderOptions {
    let defaults = RenderOptions::default();
    let mut merged = base.clone();
    if overlay.heading_ids != defaults.heading_ids {
        merged.heading_ids = overlay.heading_ids;
    }
    if overlay.audience.is_some() {
        merged.audience = overlay.audience;
    }
    if overlay.manual_profile.is_some() {
        merged.manual_profile = overlay.manual_profile;
    }
    if overlay.critic_markup != defaults.critic_markup {
        merged.critic_markup = overlay.critic_markup;
    }
    merged.bibliographies.extend(
        overlay
            .bibliographies
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
    );
    merged
        .glossary
        .extend(overlay.glossary.iter().map(|(k, v)| (k.clone(), v.clone())));
    merged.note_links.extend(
        overlay
            .note_links
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
    );
    merged.image_links.extend(
        overlay
            .image_links
            .iter()
            .map(|(k, v)| (k.clone(), v.clone())),
    );
    merged.highlight_code |= overlay.highlight_code;
    if !overlay.targets.is_empty() {
        merged.targets = overlay.targets.clone();
    }
    merged.preserve_speaker_notes |= overlay.preserve_speaker_notes;
    merged
        .vars
        .extend(overlay.vars.iter().map(|(k, v)| (k.clone(), v.clone())));
    merged
        .includes
        .extend(overlay.includes.iter().map(|(k, v)| (k.clone(), v.clone())));
    merged
}

fn merge_lint_options(base: &LintOptions, overlay: &LintOptions) -> LintOptions {
    let mut merged = base.clone();
    merged
        .rules
        .extend(overlay.rules.iter().map(|(k, v)| (k.clone(), *v)));
    if !overlay.include_render_diagnostics {
        merged.include_render_diagnostics = false;
    }
    if !overlay.check_fences {
        merged.check_fences = false;
    }
    merged
        .custom_secret_patterns
        .extend(overlay.custom_secret_patterns.iter().cloned());
    merged
}

fn merge_standalone_options(
    base: &StandaloneOptions,
    overlay: &StandaloneOptions,
) -> StandaloneOptions {
    let mut merged = base.clone();
    if overlay.title.is_some() {
        merged.title = overlay.title.clone();
    }
    if overlay.lang.is_some() {
        merged.lang = overlay.lang.clone();
    }
    if !overlay.print_styles {
        merged.print_styles = false;
    }
    merged
}

fn merge_chunk_options(base: &ChunkOptions, overlay: &ChunkOptions) -> ChunkOptions {
    let defaults = ChunkOptions::default();
    let mut merged = base.clone();
    if overlay.max_chars.is_some() {
        merged.max_chars = overlay.max_chars;
    }
    if overlay.max_heading_level != defaults.max_heading_level {
        merged.max_heading_level = overlay.max_heading_level;
    }
    if !overlay.include_code_in_text {
        merged.include_code_in_text = false;
    }
    if overlay.overlap_chars != defaults.overlap_chars {
        merged.overlap_chars = overlay.overlap_chars;
    }
    merged.attach_referenced_footnotes |= overlay.attach_referenced_footnotes;
    merged.repeat_table_headers |= overlay.repeat_table_headers;
    merged.expand_structured_fences |= overlay.expand_structured_fences;
    if overlay.doc_id.is_some() {
        merged.doc_id = overlay.doc_id.clone();
    }
    merged
}

impl ProjectConfig {
    /// Parse and validate a `sorane-mark.toml` document without reading external files.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use sorane_mark::{HeadingIds, ProjectConfig};
    ///
    /// let toml = r#"
    /// theme = "assets/themes/dark.yaml"
    ///
    /// [options]
    /// heading_ids = "docs"
    /// "#;
    /// let cfg = ProjectConfig::from_toml(toml).expect("valid config");
    /// assert_eq!(cfg.theme.as_deref(), Some("assets/themes/dark.yaml"));
    /// assert_eq!(cfg.options.unwrap().heading_ids, HeadingIds::Docs);
    /// ```
    pub fn from_toml(source: &str) -> Result<Self, ConfigError> {
        let stripped = source.strip_prefix('\u{feff}').unwrap_or(source);
        let config: Self = toml::from_str(stripped)
            .map_err(|err| ConfigError(format!("invalid sorane-mark.toml: {err}")))?;
        validate_theme_fields(
            config.theme.as_deref(),
            config.theme_tokens_css.as_deref(),
            config.theme_tokens_json.as_deref(),
            config.theme_light.as_deref(),
            config.theme_dark.as_deref(),
            "sorane-mark.toml",
        )?;
        for name in config.profiles.keys() {
            config.resolve_profile(name)?;
        }
        Ok(config)
    }

    /// Resolve a named `[profiles.<name>]` entry on top of the root configuration.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use sorane_mark::{Audience, ConfigError, HeadingIds, ProjectConfig};
    ///
    /// let toml = r#"
    /// include_dir = "includes"
    ///
    /// [options]
    /// heading_ids = "docs"
    ///
    /// [profiles.partner.options]
    /// audience = "external"
    /// targets = ["partner"]
    /// "#;
    /// let cfg = ProjectConfig::from_toml(toml)?;
    /// let partner = cfg.resolve_profile("partner")?;
    /// let opts = partner.options.unwrap();
    /// assert_eq!(opts.heading_ids, HeadingIds::Docs);
    /// assert_eq!(opts.audience, Some(Audience::External));
    /// assert_eq!(opts.targets, vec!["partner"]);
    /// assert_eq!(partner.include_dir.as_deref(), Some("includes"));
    /// # Ok::<(), ConfigError>(())
    /// ```
    pub fn resolve_profile(&self, name: &str) -> Result<Self, ConfigError> {
        let profile = self.profiles.get(name).ok_or_else(|| {
            if self.profiles.is_empty() {
                ConfigError(format!(
                    "unknown profile '{name}' (no [profiles.<name>] entries defined in sorane-mark.toml)"
                ))
            } else {
                let available = self
                    .profiles
                    .keys()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(", ");
                ConfigError(format!(
                    "unknown profile '{name}' in sorane-mark.toml (available: {available})"
                ))
            }
        })?;

        if profile.theme_tokens_css.is_some() && profile.theme_tokens_json.is_some() {
            return Err(ConfigError(format!(
                "profile '{name}' cannot set both theme_tokens_css and theme_tokens_json"
            )));
        }
        if profile.theme.as_deref() == Some("auto")
            && (profile.theme_tokens_css.is_some() || profile.theme_tokens_json.is_some())
        {
            return Err(ConfigError(format!(
                "profile '{name}' cannot combine theme = \"auto\" with theme_tokens_css or theme_tokens_json"
            )));
        }
        if (profile.theme_light.is_some() || profile.theme_dark.is_some())
            && profile.theme.as_deref().is_some_and(|t| t != "auto")
        {
            return Err(ConfigError(format!(
                "profile '{name}' cannot combine theme_light/theme_dark with a non-auto theme"
            )));
        }

        let mut resolved = self.clone();
        if let Some(overlay) = &profile.options {
            let base = resolved.options.take().unwrap_or_default();
            resolved.options = Some(merge_render_options(&base, overlay));
        }
        if let Some(overlay) = &profile.lint {
            let base = resolved.lint.take().unwrap_or_default();
            resolved.lint = Some(merge_lint_options(&base, overlay));
        }
        if let Some(theme) = &profile.theme {
            resolved.theme = Some(theme.clone());
            if theme == "auto" {
                resolved.theme_tokens_css = None;
                resolved.theme_tokens_json = None;
            } else {
                resolved.theme_light = None;
                resolved.theme_dark = None;
            }
        }
        if let Some(css) = &profile.theme_tokens_css {
            resolved.theme_tokens_css = Some(css.clone());
            resolved.theme_tokens_json = None;
        }
        if let Some(json) = &profile.theme_tokens_json {
            resolved.theme_tokens_json = Some(json.clone());
            resolved.theme_tokens_css = None;
        }
        if let Some(light) = &profile.theme_light {
            resolved.theme_light = Some(light.clone());
        }
        if let Some(dark) = &profile.theme_dark {
            resolved.theme_dark = Some(dark.clone());
        }
        if let Some(overlay) = &profile.standalone {
            let base = resolved.standalone.take().unwrap_or_default();
            resolved.standalone = Some(merge_standalone_options(&base, overlay));
        }
        if let Some(cache_dir) = &profile.cache_dir {
            resolved.cache_dir = Some(cache_dir.clone());
        }
        if let Some(include_dir) = &profile.include_dir {
            resolved.include_dir = Some(include_dir.clone());
        }
        resolved
            .vars_files
            .extend(profile.vars_files.iter().cloned());
        if let Some(overlay) = &profile.chunks {
            let base = resolved.chunks.take().unwrap_or_default();
            resolved.chunks = Some(merge_chunk_options(&base, overlay));
        }

        validate_theme_fields(
            resolved.theme.as_deref(),
            resolved.theme_tokens_css.as_deref(),
            resolved.theme_tokens_json.as_deref(),
            resolved.theme_light.as_deref(),
            resolved.theme_dark.as_deref(),
            &format!("profile '{name}' in sorane-mark.toml"),
        )?;

        Ok(resolved)
    }
}
