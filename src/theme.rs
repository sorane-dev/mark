// SPDX-License-Identifier: MIT OR Apache-2.0

use std::collections::BTreeMap;
use std::fmt::{self, Write};

use serde::{Deserialize, Serialize};
use serde_json::Value;

mod tokens;
pub use tokens::ThemeTokenSource;
use tokens::Tokens;
pub(crate) use tokens::color_literal;

const COLORS: &[(&str, &str)] = &[
    ("primary", "primary"),
    ("secondary", "secondary"),
    ("surface", "surface"),
    ("surface_subtle", "surface-subtle"),
    ("text", "text"),
    ("text_muted", "text-muted"),
    ("link", "link"),
    ("visited_link", "link-visited"),
    ("info", "info"),
    ("success", "success"),
    ("warning", "warning"),
    ("danger", "danger"),
    ("code_text", "code-text"),
    ("code_background", "code-background"),
];

/// A validated document theme compatible with the Web subset of Docs `tokens.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Theme {
    properties: BTreeMap<&'static str, String>,
    chart_colors: Vec<String>,
}

/// A scoped stylesheet to link or inline alongside a rendered HTML fragment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct ThemeStylesheet {
    pub class_name: String,
    pub css: String,
}

/// An unsupported value or unresolvable theme reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeError(String);

impl ThemeError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ThemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ThemeError {}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Input {
    colors: BTreeMap<String, Value>,
    typography: Typography,
    spacing: BTreeMap<String, Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Typography {
    font_family: Option<String>,
    east_asian_font: Option<String>,
    heading_font_family: Option<String>,
    mono_font_family: Option<String>,
    sizes: BTreeMap<String, Value>,
    line_height: Option<f64>,
}

impl Theme {
    /// Validate local YAML tokens. Size numbers have the same point-based interpretation as Docs.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use sorane_mark::Theme;
    ///
    /// let theme = Theme::from_yaml("colors:\n  surface: '#f8fafc'\n  text: '#0f172a'\n")
    ///     .expect("valid theme YAML");
    /// assert_eq!(theme.color("surface"), Some("#f8fafc"));
    /// assert!(!theme.is_dark());
    /// ```
    pub fn from_yaml(yaml: &str) -> Result<Self, ThemeError> {
        Self::from_yaml_with_tokens(yaml, None)
    }

    /// Resolve mapped colors from optional compiled CSS or DTCG JSON before generating styles.
    /// Neither the theme nor the external source may fetch resources.
    pub fn from_yaml_with_tokens(
        yaml: &str,
        source: Option<ThemeTokenSource<'_>>,
    ) -> Result<Self, ThemeError> {
        if yaml.len() > 64 * 1024 {
            return Err(ThemeError::new("theme YAML exceeds 64 KiB"));
        }
        let yaml = yaml.strip_prefix('\u{feff}').unwrap_or(yaml);
        let input: Input = crate::metadata::parse_yaml(yaml)
            .map_err(|error| ThemeError::new(format!("invalid theme YAML: {error}")))?;
        let tokens = source.map(Tokens::parse).transpose()?;
        let mut theme = Self::default();
        for &(key, property) in COLORS {
            if let Some(value) = input.colors.get(key) {
                theme
                    .properties
                    .insert(property, color(value, key, tokens.as_ref())?);
            }
        }
        for key in ["chart", "accents"] {
            if let Some(value) = input.colors.get(key) {
                let colors = value
                    .as_array()
                    .ok_or_else(|| ThemeError::new(format!("colors.{key} must be a list")))?;
                if colors.len() > 256 {
                    return Err(ThemeError::new(format!("colors.{key} exceeds 256 colors")));
                }
                let parsed = colors
                    .iter()
                    .map(|value| color(value, key, tokens.as_ref()))
                    .collect::<Result<Vec<_>, _>>()?;
                if theme.chart_colors.is_empty() {
                    theme.chart_colors = parsed;
                }
            }
        }
        theme.apply_typography(input.typography)?;
        for (key, property) in [
            ("paragraph_after", "paragraph-after"),
            ("heading_before", "heading-before"),
            ("heading_after", "heading-after"),
        ] {
            if let Some(value) = input.spacing.get(key) {
                theme.properties.insert(property, rem(value, key, true)?);
            }
        }
        Ok(theme)
    }

    #[cfg_attr(
        not(all(
            any(
                feature = "diagrams",
                feature = "plantuml",
                feature = "maps",
                feature = "spec-core",
                feature = "grammars",
                feature = "canvases",
                feature = "browser-mockups"
            ),
            target_arch = "wasm32"
        )),
        allow(dead_code)
    )]
    pub(crate) fn from_chart_tokens_json(json: &str) -> Result<Self, ThemeError> {
        if json.len() > 64 * 1024 {
            return Err(ThemeError::new("theme tokens exceed 64 KiB"));
        }
        #[derive(Deserialize)]
        struct FenceTokens {
            #[serde(default)]
            colors: FenceColors,
        }
        #[derive(Deserialize, Default)]
        struct FenceColors {
            #[serde(default)]
            chart: Vec<Value>,
            #[serde(default)]
            surface: Option<Value>,
            #[serde(default)]
            text: Option<Value>,
            #[serde(default)]
            primary: Option<Value>,
            #[serde(default)]
            surface_subtle: Option<Value>,
        }
        let tokens: FenceTokens = serde_json::from_str(json)
            .map_err(|error| ThemeError::new(format!("invalid chart tokens JSON: {error}")))?;
        if tokens.colors.chart.len() > 256 {
            return Err(ThemeError::new("colors.chart exceeds 256 colors"));
        }
        let chart_colors = tokens
            .colors
            .chart
            .iter()
            .map(|value| color(value, "chart", None))
            .collect::<Result<Vec<_>, _>>()?;
        let mut properties = BTreeMap::new();
        for (key, property, raw) in [
            ("surface", "surface", tokens.colors.surface.as_ref()),
            ("text", "text", tokens.colors.text.as_ref()),
            ("primary", "primary", tokens.colors.primary.as_ref()),
            (
                "surface_subtle",
                "surface-subtle",
                tokens.colors.surface_subtle.as_ref(),
            ),
        ] {
            if let Some(value) = raw {
                properties.insert(property, color(value, key, None)?);
            }
        }
        Ok(Self {
            properties,
            chart_colors,
        })
    }

    fn apply_typography(&mut self, typography: Typography) -> Result<(), ThemeError> {
        let fonts = [typography.font_family, typography.east_asian_font]
            .into_iter()
            .flatten()
            .map(|value| font(&value))
            .collect::<Result<Vec<_>, _>>()?;
        if !fonts.is_empty() {
            self.properties.insert(
                "font-body",
                format!("{}, system-ui, sans-serif", fonts.join(", ")),
            );
        }
        if let Some(value) = typography.heading_font_family {
            self.properties.insert(
                "font-heading",
                format!(
                    "{}, var(--sm-font-body, system-ui, sans-serif)",
                    font(&value)?
                ),
            );
        }
        if let Some(value) = typography.mono_font_family {
            self.properties
                .insert("font-mono", format!("{}, monospace", font(&value)?));
        }
        for (key, property) in [
            ("body", "size-body"),
            ("h1", "size-h1"),
            ("h2", "size-h2"),
            ("h3", "size-h3"),
            ("h4", "size-h4"),
            ("h5", "size-h5"),
            ("h6", "size-h6"),
        ] {
            if let Some(value) = typography.sizes.get(key) {
                self.properties.insert(property, rem(value, key, false)?);
            }
        }
        if let Some(height) = typography.line_height {
            if !height.is_finite() || height <= 0.0 {
                return Err(ThemeError::new(
                    "typography.line_height must be positive and finite",
                ));
            }
            self.properties.insert("line-height", height.to_string());
        }
        Ok(())
    }

    /// Ordered series colors. `colors.chart` takes precedence over `colors.accents`.
    pub fn chart_colors(&self) -> &[String] {
        &self.chart_colors
    }

    /// Return the selected document colors in canonical `#rrggbb` notation.
    pub fn color(&self, role: &str) -> Option<&str> {
        let (_, property) = COLORS.iter().find(|&&(key, _)| key == role)?;
        self.properties.get(property).map(String::as_str)
    }

    #[cfg(any(feature = "diagrams", feature = "plantuml"))]
    pub(crate) fn font_family(&self) -> Option<&str> {
        self.properties.get("font-body").map(String::as_str)
    }

    /// Returns `true` when the resolved theme colors describe a dark surface or light ink.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use sorane_mark::Theme;
    ///
    /// let dark = Theme::from_yaml("colors:\n  surface: '#0f172a'\n  text: '#f1f5f9'\n")
    ///     .expect("valid dark theme");
    /// assert!(dark.is_dark());
    /// ```
    pub fn is_dark(&self) -> bool {
        if let Some(luma) = self.color("surface").and_then(crate::util::hex_luma) {
            return luma < 128.0;
        }
        if let Some(luma) = self.color("surface_subtle").and_then(crate::util::hex_luma) {
            return luma < 128.0;
        }
        self.color("text")
            .and_then(crate::util::hex_luma)
            .is_some_and(|luma| luma >= 128.0)
    }

    #[cfg(any(feature = "diagrams", feature = "plantuml"))]
    pub(crate) fn has_diagram_roles(&self) -> bool {
        self.color("primary").is_some()
            || self.color("surface_subtle").is_some()
            || self.color("text").is_some()
    }

    /// Deterministic 64-bit fingerprint of the theme's resolved tokens and palette.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = crate::util::Fnv1a64::new();
        for (property, value) in &self.properties {
            hasher.update_len_prefixed(property.as_bytes());
            hasher.update_len_prefixed(value.as_bytes());
        }
        hasher.update_len_prefixed(b"chart");
        for color in &self.chart_colors {
            hasher.update_len_prefixed(color.as_bytes());
        }
        hasher.finish()
    }

    /// Generate a deterministic, document-scoped stylesheet.
    pub fn stylesheet(&self) -> ThemeStylesheet {
        let declarations = self.css_declarations();
        // Stable FNV-1a over the CSS variables. The identifier provides CSS scoping, not authentication.
        let mut hasher = crate::util::Fnv1a64::new();
        hasher.update(declarations.as_bytes());
        let id = hasher.finish();
        let class_name = format!("sorane-theme-{id:016x}");
        let scope = format!(":where(.{class_name})");
        let mut css = String::new();
        self.write_scoped_rules(&mut css, &declarations, &scope, "", None);
        ThemeStylesheet { class_name, css }
    }

    fn css_declarations(&self) -> String {
        let mut declarations = String::new();
        for (property, value) in &self.properties {
            writeln!(declarations, "  --sm-{property}: {value};").unwrap();
        }
        declarations
    }

    fn write_scoped_rules(
        &self,
        css: &mut String,
        declarations: &str,
        scope: &str,
        indent: &str,
        extra_vars: Option<&[(&str, &str)]>,
    ) {
        writeln!(css, "{indent}{scope} {{").unwrap();
        if indent.is_empty() {
            css.push_str(declarations);
        } else {
            for line in declarations.lines() {
                writeln!(css, "{indent}{line}").unwrap();
            }
        }
        if let Some(vars) = extra_vars {
            for (name, value) in vars {
                writeln!(css, "{indent}  {name}: {value};").unwrap();
            }
        }
        for (key, property) in [
            ("surface", "background-color"),
            ("text", "color"),
            ("font-body", "font-family"),
            ("size-body", "font-size"),
            ("line-height", "line-height"),
        ] {
            if self.properties.contains_key(key) {
                writeln!(css, "{indent}  {property}: var(--sm-{key});").unwrap();
            }
        }
        writeln!(css, "{indent}}}").unwrap();
        for (key, selector, property) in [
            ("link", "a", "color"),
            ("link-visited", "a:visited", "color"),
            ("primary", ":focus-visible", "outline-color"),
            ("font-heading", ":is(h1,h2,h3,h4,h5,h6)", "font-family"),
            ("font-mono", ":is(pre,code)", "font-family"),
            ("code-text", ":is(pre,code)", "color"),
            ("code-background", ":is(pre,code)", "background-color"),
            ("surface-subtle", "thead", "background-color"),
            ("text-muted", ":is(caption,figcaption)", "color"),
            ("paragraph-after", "p", "margin-block-end"),
            (
                "heading-before",
                ":is(h1,h2,h3,h4,h5,h6)",
                "margin-block-start",
            ),
            (
                "heading-after",
                ":is(h1,h2,h3,h4,h5,h6)",
                "margin-block-end",
            ),
            ("size-h1", "h1", "font-size"),
            ("size-h2", "h2", "font-size"),
            ("size-h3", "h3", "font-size"),
            ("size-h4", "h4", "font-size"),
            ("size-h5", "h5", "font-size"),
            ("size-h6", "h6", "font-size"),
        ] {
            if self.properties.contains_key(key) {
                writeln!(
                    css,
                    "{indent}{scope} {selector} {{ {property}: var(--sm-{key}); }}"
                )
                .unwrap();
            }
        }
        for (key, selector) in [
            ("info", ".callout-note"),
            ("success", ".callout-tip"),
            ("warning", ".callout-warning"),
            ("danger", ".callout-caution"),
            ("primary", ".callout-important"),
        ] {
            if self.properties.contains_key(key) {
                writeln!(
                    css,
                    "{indent}{scope} aside{selector}, {indent}{scope} details{selector} {{ border-inline-start-color: var(--sm-{key}); }}"
                )
                .unwrap();
            }
        }
        if self.properties.contains_key("success") {
            writeln!(
                css,
                "{indent}{scope} .patch-stat-added {{ color: var(--sm-success); }}"
            )
            .unwrap();
        }
        if self.properties.contains_key("danger") {
            writeln!(
                css,
                "{indent}{scope} .patch-stat-removed {{ color: var(--sm-danger); }}"
            )
            .unwrap();
        }
        if self.properties.contains_key("code-background")
            || self.properties.contains_key("code-text")
        {
            writeln!(
                css,
                "{indent}{scope} .terminal-preview pre {{ background-color: var(--term-17); color: var(--term-16); }}"
            )
            .unwrap();
            writeln!(
                css,
                "{indent}{scope} .terminal-preview pre code {{ background-color: transparent; color: inherit; }}"
            )
            .unwrap();
        }
    }

    const LIGHT_YAML: &str = include_str!("../assets/themes/light.yaml");
    const DARK_YAML: &str = include_str!("../assets/themes/dark.yaml");

    /// Return the embedded YAML source for a built-in theme preset (`"light"` or `"dark"`).
    ///
    /// Returns `None` for any unknown preset name.
    pub fn builtin_yaml(name: &str) -> Option<&'static str> {
        match name.trim().to_ascii_lowercase().as_str() {
            "light" => Some(Self::LIGHT_YAML),
            "dark" => Some(Self::DARK_YAML),
            _ => None,
        }
    }

    /// Built-in light document theme preset (`assets/themes/light.yaml`).
    ///
    /// # Examples
    ///
    /// ```rust
    /// use sorane_mark::Theme;
    ///
    /// let light = Theme::light();
    /// assert!(!light.is_dark());
    /// ```
    pub fn light() -> Self {
        Self::from_yaml(Self::LIGHT_YAML).expect("built-in light theme preset is valid")
    }

    /// Built-in dark document theme preset (`assets/themes/dark.yaml`).
    ///
    /// # Examples
    ///
    /// ```rust
    /// use sorane_mark::Theme;
    ///
    /// let dark = Theme::dark();
    /// assert!(dark.is_dark());
    /// ```
    pub fn dark() -> Self {
        Self::from_yaml(Self::DARK_YAML).expect("built-in dark theme preset is valid")
    }

    /// Build a dual light/dark stylesheet scoped to a deterministic wrapper class.
    ///
    /// The returned stylesheet applies `light` by default, switches to `dark` under
    /// `@media (prefers-color-scheme: dark)` unless `[data-theme="light"]` is present on
    /// the root or an ancestor, and switches to `dark` whenever `[data-theme="dark"]` is set.
    ///
    /// # Examples
    ///
    /// ```rust
    /// use sorane_mark::Theme;
    ///
    /// let sheet = Theme::dual_stylesheet(&Theme::light(), &Theme::dark());
    /// assert!(sheet.class_name.starts_with("sorane-theme-"));
    /// assert!(sheet.css.contains("prefers-color-scheme: dark"));
    /// assert!(sheet.css.contains("data-theme=\"dark\""));
    /// ```
    pub fn dual_stylesheet(light: &Theme, dark: &Theme) -> ThemeStylesheet {
        const DARK_HL_VARS: &[(&str, &str)] = &[
            ("--sm-hl-kw", "#c084fc"),
            ("--sm-hl-ty", "#38bdf8"),
            ("--sm-hl-str", "#86efac"),
            ("--sm-hl-num", "#fbbf24"),
            ("--sm-hl-cm", "#94a3b8"),
            ("--sm-hl-fn", "#93c5fd"),
            ("--sm-hl-attr", "#5eead4"),
            ("--sm-hl-tag", "#fda4af"),
            ("--sm-hl-add", "#86efac"),
            ("--sm-hl-add-bg", "rgba(74, 222, 128, .15)"),
            ("--sm-hl-del", "#fca5a5"),
            ("--sm-hl-del-bg", "rgba(248, 113, 113, .15)"),
            ("--sm-hl-hdr", "#7dd3fc"),
        ];

        let light_decls = light.css_declarations();
        let dark_decls = dark.css_declarations();
        let mut hasher = crate::util::Fnv1a64::new();
        hasher.update(light_decls.as_bytes());
        hasher.update_byte(0);
        hasher.update(dark_decls.as_bytes());
        let hash = hasher.finish();
        let class_name = format!("sorane-theme-{hash:016x}");
        let light_scope = format!(":where(.{class_name})");
        let auto_scope = format!(
            ":where(.{class_name}:not([data-theme=\"light\"], [data-theme=\"light\"] .{class_name}))"
        );
        let forced_scope = format!(
            ":where(.{class_name}[data-theme=\"dark\"], [data-theme=\"dark\"] .{class_name}:not([data-theme=\"light\"]))"
        );

        let mut css = String::with_capacity(light_decls.len() + dark_decls.len() * 2 + 1024);
        writeln!(css, "{light_scope} {{ color-scheme: light dark; }}").unwrap();
        light.write_scoped_rules(&mut css, &light_decls, &light_scope, "", None);
        css.push_str("@media (prefers-color-scheme: dark) {\n");
        dark.write_scoped_rules(&mut css, &dark_decls, &auto_scope, "  ", Some(DARK_HL_VARS));
        css.push_str("}\n");
        dark.write_scoped_rules(&mut css, &dark_decls, &forced_scope, "", Some(DARK_HL_VARS));
        ThemeStylesheet { class_name, css }
    }
}

fn color(value: &Value, role: &str, tokens: Option<&Tokens>) -> Result<String, ThemeError> {
    let code = value
        .as_str()
        .ok_or_else(|| ThemeError::new(format!("colors.{role} must be a color string")))?
        .trim();
    color_literal(code)
        .or_else(|| tokens.and_then(|tokens| tokens.color(code)))
        .ok_or_else(|| {
            ThemeError::new(format!(
                "colors.{role} must be an opaque hex or named color or a resolvable color token"
            ))
        })
}

fn rem(value: &Value, field: &str, allow_zero: bool) -> Result<String, ThemeError> {
    let fail = || {
        ThemeError::new(format!(
            "{field} must be a valid length in points, px, rem, em or mm"
        ))
    };
    let normalized = if let Some(number) = value.as_f64() {
        number / 12.0
    } else {
        let text = value.as_str().ok_or_else(fail)?.trim();
        let split = text
            .trim_end_matches(|character: char| character.is_ascii_alphabetic())
            .len();
        let (number, unit) = text.split_at(split);
        let factor = match unit {
            "" | "pt" => 1.0 / 12.0,
            "px" => 1.0 / 16.0,
            "rem" | "em" => 1.0,
            "mm" => 6.0 / 25.4,
            _ => return Err(fail()),
        };
        number.trim().parse::<f64>().map_err(|_| fail())? * factor
    };
    if !normalized.is_finite() || normalized < 0.0 || (normalized == 0.0 && !allow_zero) {
        return Err(fail());
    }
    Ok(format!("{normalized}rem"))
}

fn font(value: &str) -> Result<String, ThemeError> {
    let value = value.trim();
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(ThemeError::new(
            "font family must be a nonempty name without control characters",
        ));
    }
    let mut result = String::from("\"");
    for character in value.chars() {
        if matches!(character, '"' | '\\' | '<' | '>') {
            write!(result, "\\{:x} ", u32::from(character)).unwrap();
        } else {
            result.push(character);
        }
    }
    result.push('"');
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::Theme;

    #[test]
    fn from_chart_tokens_json_parses_valid_and_rejects_invalid() {
        let theme = Theme::from_chart_tokens_json(
            r##"{"colors":{"chart":["#123456","#abcdef"],"surface":"#0f172a","text":"#f8fafc","primary":"#2563eb","surface_subtle":"#1e293b"}}"##,
        )
        .unwrap();
        assert_eq!(theme.chart_colors(), ["#123456", "#abcdef"]);
        assert_eq!(theme.color("surface"), Some("#0f172a"));
        assert_eq!(theme.color("text"), Some("#f8fafc"));
        assert_eq!(theme.color("primary"), Some("#2563eb"));
        assert_eq!(theme.color("surface_subtle"), Some("#1e293b"));
        assert!(theme.is_dark());
        assert!(
            Theme::from_chart_tokens_json(r##"{"colors":{"chart":["not-a-color"]}}"##).is_err()
        );
        let many = vec![r##""#123456""##; 257].join(",");
        assert!(
            Theme::from_chart_tokens_json(&format!(r#"{{"colors":{{"chart":[{many}]}}}}"#))
                .is_err()
        );
        assert!(Theme::from_chart_tokens_json("{not json").is_err());
        let oversized = format!(
            r##"{{"colors":{{"chart":["#123456"]}},"pad":"{}"}}"##,
            "x".repeat(65 * 1024)
        );
        assert!(Theme::from_chart_tokens_json(&oversized).is_err());
    }

    #[test]
    fn built_in_presets_and_dual_stylesheet_work() {
        assert_eq!(
            Theme::builtin_yaml("light"),
            Some(include_str!("../assets/themes/light.yaml"))
        );
        assert_eq!(
            Theme::builtin_yaml(" DARK "),
            Some(include_str!("../assets/themes/dark.yaml"))
        );
        assert_eq!(Theme::builtin_yaml("sepia"), None);
        let light = Theme::light();
        let dark = Theme::dark();
        assert!(!light.is_dark());
        assert!(dark.is_dark());
        let dual = Theme::dual_stylesheet(&light, &dark);
        assert!(dual.class_name.starts_with("sorane-theme-"));
        assert!(dual.css.contains("color-scheme: light dark;"));
        let (_, dark_section) = dual
            .css
            .split_once("@media (prefers-color-scheme: dark)")
            .expect("contains dark media query");
        let (auto_section, forced_section) = dark_section
            .split_once("[data-theme=\"dark\"]")
            .expect("contains forced data-theme=dark block");
        assert!(auto_section.contains("--sm-surface: #0f172a;"));
        assert!(auto_section.contains("[data-theme=\"light\"]"));
        assert!(auto_section.contains(":is(pre,code)"));
        assert!(forced_section.contains("--sm-surface: #0f172a;"));
        assert!(forced_section.contains(":is(pre,code)"));
        assert!(dual.css.contains("#ffffff"));

        let custom_dark = Theme::from_yaml(
            "colors:\n  surface: '#111827'\n  text: '#f9fafb'\ntypography:\n  heading_font_family: Noto Sans JP\n",
        )
        .unwrap();
        let custom_dual = Theme::dual_stylesheet(&light, &custom_dark);
        let (_, custom_dark_section) = custom_dual
            .css
            .split_once("@media (prefers-color-scheme: dark)")
            .expect("contains dark media query");
        let (custom_auto, custom_forced) = custom_dark_section
            .split_once("[data-theme=\"dark\"]")
            .expect("contains forced data-theme=dark block");
        assert!(custom_auto.contains(":is(h1,h2,h3,h4,h5,h6)"));
        assert!(custom_forced.contains(":is(h1,h2,h3,h4,h5,h6)"));
    }
}
