// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    fs,
    path::{Path, PathBuf},
};

use sorane_mark::{RenderOptions, Renderer, Theme, ThemeTokenSource};

use super::{CliResult, project_config::LoadedProjectConfig};

pub(crate) enum LoadedTheme {
    None,
    Single(Theme),
    Dual { light: Theme, dark: Theme },
}

#[derive(Clone, Copy)]
pub(crate) enum LoadedThemeRef<'a> {
    None,
    Single(&'a Theme),
    Dual { light: &'a Theme, dark: &'a Theme },
}

impl LoadedTheme {
    pub(crate) fn as_ref(&self) -> LoadedThemeRef<'_> {
        match self {
            Self::None => LoadedThemeRef::None,
            Self::Single(theme) => LoadedThemeRef::Single(theme),
            Self::Dual { light, dark } => LoadedThemeRef::Dual { light, dark },
        }
    }

    pub(crate) fn configure_renderer<'a>(&'a self, options: &'a RenderOptions) -> Renderer<'a> {
        let base = Renderer::with_options(options);
        match self {
            Self::None => base,
            Self::Single(theme) => base.theme(theme),
            Self::Dual { light, dark } => base.theme_pair(light, dark),
        }
    }

    pub(crate) fn is_dual(&self) -> bool {
        matches!(self, Self::Dual { .. })
    }

    pub(crate) fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub(crate) fn stylesheet_css(&self) -> Option<String> {
        match self {
            Self::None => None,
            Self::Single(t) => Some(t.stylesheet().css),
            Self::Dual { light, dark } => Some(Theme::dual_stylesheet(light, dark).css),
        }
    }
}

pub(crate) fn resolve_config_theme_spec(
    loaded: &LoadedProjectConfig,
    raw: &str,
) -> CliResult<PathBuf> {
    let resolved = loaded.resolve_confined_path(raw)?;
    if !resolved.exists() && matches!(raw, "light" | "dark" | "auto") {
        Ok(PathBuf::from(raw))
    } else {
        Ok(resolved)
    }
}

pub(crate) fn load_single_theme(
    spec: &Path,
    token_file: Option<&(bool, PathBuf)>,
) -> CliResult<Theme> {
    if !spec.exists() {
        match spec.to_str() {
            Some("light") => {
                if token_file.is_some() {
                    return Err(
                        "external theme tokens cannot be combined with built-in \"light\" preset"
                            .into(),
                    );
                }
                return Ok(Theme::light());
            }
            Some("dark") => {
                if token_file.is_some() {
                    return Err(
                        "external theme tokens cannot be combined with built-in \"dark\" preset"
                            .into(),
                    );
                }
                return Ok(Theme::dark());
            }
            _ => {}
        }
    }
    let yaml = fs::read_to_string(spec)?;
    let tokens = token_file
        .map(|(css, file)| fs::read_to_string(file).map(|text| (*css, text)))
        .transpose()?;
    let input = tokens.as_ref().map(|(css, text)| {
        if *css {
            ThemeTokenSource::Css(text)
        } else {
            ThemeTokenSource::Dtcg(text)
        }
    });
    Ok(Theme::from_yaml_with_tokens(&yaml, input)?)
}

pub(crate) fn resolve_loaded_theme(
    theme_file: Option<&Path>,
    theme_light_file: Option<&Path>,
    theme_dark_file: Option<&Path>,
    token_file: Option<&(bool, PathBuf)>,
    loaded_cfg: Option<&LoadedProjectConfig>,
    inherit_config_dual_on_auto: bool,
) -> CliResult<LoadedTheme> {
    let is_auto = theme_file.is_some_and(|p| p.to_str() == Some("auto") && !p.exists());
    if is_auto && theme_light_file.is_none() && theme_dark_file.is_none() {
        if token_file.is_some() {
            return Err("external theme tokens cannot be combined with --theme auto".into());
        }
        if !inherit_config_dual_on_auto {
            return Ok(LoadedTheme::Dual {
                light: Theme::light(),
                dark: Theme::dark(),
            });
        }
    }
    if is_auto || theme_light_file.is_some() || theme_dark_file.is_some() {
        if token_file.is_some() {
            return Err("external theme tokens cannot be combined with dual themes".into());
        }
        let cfg_light = loaded_cfg
            .and_then(|c| c.config.theme_light.as_deref().map(|r| (c, r)))
            .map(|(c, r)| resolve_config_theme_spec(c, r))
            .transpose()?;
        let cfg_dark = loaded_cfg
            .and_then(|c| c.config.theme_dark.as_deref().map(|r| (c, r)))
            .map(|(c, r)| resolve_config_theme_spec(c, r))
            .transpose()?;
        let light = match theme_light_file.map(Path::to_path_buf).or(cfg_light) {
            Some(spec) => load_single_theme(&spec, None)?,
            None => Theme::light(),
        };
        let dark = match theme_dark_file.map(Path::to_path_buf).or(cfg_dark) {
            Some(spec) => load_single_theme(&spec, None)?,
            None => Theme::dark(),
        };
        return Ok(LoadedTheme::Dual { light, dark });
    }
    if let Some(spec) = theme_file {
        return Ok(LoadedTheme::Single(load_single_theme(spec, token_file)?));
    }
    if token_file.is_some() {
        return Err("external theme tokens require --theme".into());
    }
    if let Some(loaded) = loaded_cfg {
        let cfg_theme_spec = loaded
            .config
            .theme
            .as_deref()
            .map(|raw| resolve_config_theme_spec(loaded, raw))
            .transpose()?;
        let cfg_is_auto = loaded.config.theme.as_deref() == Some("auto")
            && cfg_theme_spec.as_deref() == Some(Path::new("auto"));
        if cfg_is_auto || loaded.config.theme_light.is_some() || loaded.config.theme_dark.is_some()
        {
            if loaded.config.theme_tokens_css.is_some() || loaded.config.theme_tokens_json.is_some()
            {
                return Err("external theme tokens cannot be combined with dual themes".into());
            }
            let light = match loaded.config.theme_light.as_deref() {
                Some(raw) => load_single_theme(&resolve_config_theme_spec(loaded, raw)?, None)?,
                None => Theme::light(),
            };
            let dark = match loaded.config.theme_dark.as_deref() {
                Some(raw) => load_single_theme(&resolve_config_theme_spec(loaded, raw)?, None)?,
                None => Theme::dark(),
            };
            return Ok(LoadedTheme::Dual { light, dark });
        }
        if let Some(spec) = cfg_theme_spec {
            let tokens = if let Some(ref css) = loaded.config.theme_tokens_css {
                Some((true, loaded.resolve_confined_path(css)?))
            } else {
                loaded
                    .config
                    .theme_tokens_json
                    .as_deref()
                    .map(|json| {
                        Ok::<_, super::CliError>((false, loaded.resolve_confined_path(json)?))
                    })
                    .transpose()?
            };
            return Ok(LoadedTheme::Single(load_single_theme(
                &spec,
                tokens.as_ref(),
            )?));
        }
    }
    Ok(LoadedTheme::None)
}
