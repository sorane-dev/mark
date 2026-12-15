// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure-Rust project configuration (`sorane-mark.toml`) parsing.

use std::{error::Error, fmt};

use serde::Deserialize;

use crate::{LintOptions, RenderOptions, StandaloneOptions};

/// Error returned when parsing or validating a [`ProjectConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(String);

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for ConfigError {}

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
        if config.theme_tokens_css.is_some() && config.theme_tokens_json.is_some() {
            return Err(ConfigError(
                "sorane-mark.toml cannot set both theme_tokens_css and theme_tokens_json".into(),
            ));
        }
        if (config.theme_tokens_css.is_some() || config.theme_tokens_json.is_some())
            && config.theme.is_none()
        {
            return Err(ConfigError(
                "theme_tokens_css / theme_tokens_json require theme to be set".into(),
            ));
        }
        if config.theme.as_deref() == Some("auto")
            && (config.theme_tokens_css.is_some() || config.theme_tokens_json.is_some())
        {
            return Err(ConfigError(
                "theme = \"auto\" cannot be combined with theme_tokens_css or theme_tokens_json"
                    .into(),
            ));
        }
        if (config.theme_light.is_some() || config.theme_dark.is_some())
            && config.theme.as_deref().is_some_and(|t| t != "auto")
        {
            return Err(ConfigError(
                "theme_light and theme_dark require theme = \"auto\" or omitting theme".into(),
            ));
        }
        Ok(config)
    }
}
