// SPDX-License-Identifier: MIT OR Apache-2.0

//! Pure-Rust project configuration (`sorane-mark.toml`) parsing.

use std::{collections::BTreeMap, error::Error, fmt};

use serde::Deserialize;

use crate::{
    AiMarkdownOptions, Audience, ChunkOptions, CriticMarkup, GlossaryTerm, HeadingIds, LintOptions,
    LintProfile, LlmsOptions, ManualProfile, NoteLink, PublicationConfig, RenderOptions, RuleLevel,
    StandaloneOptions, WritingMode,
};

/// Error returned when parsing or validating a [`ProjectConfig`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(String);

impl ConfigError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for ConfigError {}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct RenderOptionsPatch {
    heading_ids: Option<HeadingIds>,
    audience: Option<Audience>,
    manual_profile: Option<ManualProfile>,
    critic_markup: Option<CriticMarkup>,
    bibliographies: Option<BTreeMap<String, String>>,
    csl_styles: Option<BTreeMap<String, String>>,
    glossary: Option<BTreeMap<String, GlossaryTerm>>,
    note_links: Option<BTreeMap<String, NoteLink>>,
    image_links: Option<BTreeMap<String, String>>,
    highlight_code: Option<bool>,
    targets: Option<Vec<String>>,
    preserve_speaker_notes: Option<bool>,
    vars: Option<BTreeMap<String, serde_json::Value>>,
    includes: Option<BTreeMap<String, String>>,
    emit_source_lines: Option<bool>,
    footnotes: Option<crate::FootnoteMode>,
    sectionize: Option<bool>,
    allow_safe_html: Option<bool>,
    edition_containers: Option<crate::EditionContainerMode>,
    hard_line_breaks: Option<bool>,
    dialect: Option<crate::InputDialect>,
}

impl RenderOptionsPatch {
    fn apply_onto(&self, base: &RenderOptions) -> RenderOptions {
        let mut merged = base.clone();
        if let Some(v) = self.heading_ids {
            merged.heading_ids = v;
        }
        if let Some(v) = self.audience {
            merged.audience = Some(v);
        }
        if let Some(v) = self.manual_profile {
            merged.manual_profile = Some(v);
        }
        if let Some(v) = self.critic_markup {
            merged.critic_markup = v;
        }
        if let Some(map) = &self.bibliographies {
            merged
                .bibliographies
                .extend(map.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        if let Some(map) = &self.csl_styles {
            merged
                .csl_styles
                .extend(map.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        if let Some(map) = &self.glossary {
            merged
                .glossary
                .extend(map.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        if let Some(map) = &self.note_links {
            merged
                .note_links
                .extend(map.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        if let Some(map) = &self.image_links {
            merged
                .image_links
                .extend(map.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        if let Some(v) = self.highlight_code {
            merged.highlight_code = v;
        }
        if let Some(v) = &self.targets {
            merged.targets = v.clone();
        }
        if let Some(v) = self.preserve_speaker_notes {
            merged.preserve_speaker_notes = v;
        }
        if let Some(map) = &self.vars {
            merged
                .vars
                .extend(map.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        if let Some(map) = &self.includes {
            merged
                .includes
                .extend(map.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        if let Some(v) = self.emit_source_lines {
            merged.emit_source_lines = v;
        }
        if let Some(v) = self.footnotes {
            merged.footnotes = v;
        }
        if let Some(v) = self.sectionize {
            merged.sectionize = v;
        }
        if let Some(v) = self.allow_safe_html {
            merged.allow_safe_html = v;
        }
        if let Some(v) = self.edition_containers {
            merged.edition_containers = v;
        }
        if let Some(v) = self.hard_line_breaks {
            merged.hard_line_breaks = v;
        }
        if let Some(v) = self.dialect {
            merged.dialect = v;
        }
        merged
    }

    fn to_options(&self) -> RenderOptions {
        self.apply_onto(&RenderOptions::default())
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LintOptionsPatch {
    profile: Option<LintProfile>,
    rules: Option<BTreeMap<String, RuleLevel>>,
    include_render_diagnostics: Option<bool>,
    check_fences: Option<bool>,
    custom_secret_patterns: Option<Vec<String>>,
}

impl LintOptionsPatch {
    fn apply_onto(&self, base: &LintOptions) -> LintOptions {
        let mut merged = base.clone();
        if self.profile.is_some() {
            merged.profile = self.profile;
        }
        if let Some(rules) = &self.rules {
            merged
                .rules
                .extend(rules.iter().map(|(k, v)| (k.clone(), *v)));
        }
        if let Some(v) = self.include_render_diagnostics {
            merged.include_render_diagnostics = v;
        }
        if let Some(v) = self.check_fences {
            merged.check_fences = v;
        }
        if let Some(patterns) = &self.custom_secret_patterns {
            merged
                .custom_secret_patterns
                .extend(patterns.iter().cloned());
        }
        merged
    }

    fn to_options(&self) -> LintOptions {
        self.apply_onto(&LintOptions::default())
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct StandaloneOptionsPatch {
    title: Option<String>,
    lang: Option<String>,
    print_styles: Option<bool>,
    embed_json_ld: Option<bool>,
    page_size: Option<String>,
    page_margin: Option<String>,
    writing_mode: Option<crate::WritingMode>,
    spread: Option<bool>,
    print_link_urls: Option<bool>,
    target_counter_pages: Option<bool>,
    layout_styles: Option<bool>,
    embed_base_css: Option<bool>,
    css_layer: Option<bool>,
    stylesheets: Option<Vec<String>>,
    include_title_page: Option<bool>,
    paged_footnotes_css: Option<bool>,
    columns: Option<u8>,
    column_separator: Option<bool>,
    header: Option<String>,
    footer: Option<String>,
    watermark: Option<String>,
    classification: Option<String>,
    font_family: Option<String>,
    east_asian_font: Option<String>,
    font_size: Option<String>,
    line_height: Option<String>,
    page_grid: Option<String>,
    typesetting: Option<crate::typesetting::Settings>,
    indent_paragraphs: Option<String>,
    hanging_indent: Option<String>,
    cover_page: Option<bool>,
    design_system: Option<String>,
    prepress: Option<crate::PrepressConfig>,
}

impl StandaloneOptionsPatch {
    fn apply_onto(&self, base: &StandaloneOptions) -> StandaloneOptions {
        let mut merged = base.clone();
        if let Some(v) = &self.title {
            merged.title = Some(v.clone());
        }
        if let Some(v) = &self.lang {
            merged.lang = Some(v.clone());
        }
        if let Some(v) = self.print_styles {
            merged.print_styles = v;
        }
        if let Some(v) = self.embed_json_ld {
            merged.embed_json_ld = v;
        }
        if let Some(v) = &self.page_size {
            merged.page_size = Some(v.clone());
        }
        if let Some(v) = &self.page_margin {
            merged.page_margin = Some(v.clone());
        }
        if let Some(v) = self.writing_mode {
            merged.writing_mode = v;
        }
        if let Some(v) = self.spread {
            merged.spread = v;
        }
        if let Some(v) = self.print_link_urls {
            merged.print_link_urls = v;
        }
        if let Some(v) = self.target_counter_pages {
            merged.target_counter_pages = v;
        }
        if let Some(v) = self.layout_styles {
            merged.layout_styles = v;
        }
        if let Some(v) = self.embed_base_css {
            merged.embed_base_css = v;
        }
        if let Some(v) = self.css_layer {
            merged.css_layer = v;
        }
        if let Some(v) = &self.stylesheets {
            merged.stylesheets = v.clone();
        }
        if let Some(v) = self.include_title_page {
            merged.include_title_page = v;
        }
        if let Some(v) = self.paged_footnotes_css {
            merged.paged_footnotes_css = v;
        }
        if let Some(v) = self.columns {
            merged.columns = Some(v);
        }
        if let Some(v) = self.column_separator {
            merged.column_separator = v;
        }
        if let Some(v) = &self.header {
            merged.header = Some(v.clone());
        }
        if let Some(v) = &self.footer {
            merged.footer = Some(v.clone());
        }
        if let Some(v) = &self.watermark {
            merged.watermark = Some(v.clone());
        }
        if let Some(v) = &self.classification {
            merged.classification = Some(v.clone());
        }
        if let Some(v) = &self.font_family {
            merged.font_family = Some(v.clone());
        }
        if let Some(v) = &self.east_asian_font {
            merged.east_asian_font = Some(v.clone());
        }
        if let Some(v) = &self.font_size {
            merged.font_size = Some(v.clone());
        }
        if let Some(v) = &self.line_height {
            merged.line_height = Some(v.clone());
        }
        if self.typesetting.is_some() {
            merged.typesetting = self.typesetting;
        }
        if let Some(v) = &self.page_grid {
            merged.page_grid = Some(v.clone());
        }
        if let Some(v) = &self.indent_paragraphs {
            merged.indent_paragraphs = Some(v.clone());
        }
        if let Some(v) = &self.hanging_indent {
            merged.hanging_indent = Some(v.clone());
        }
        if let Some(v) = self.cover_page {
            merged.cover_page = v;
        }
        if let Some(v) = &self.design_system {
            merged.design_system = Some(v.clone());
        }
        if self.prepress.is_some() {
            merged.prepress = self.prepress.clone();
        }
        merged
    }

    fn to_options(&self) -> StandaloneOptions {
        self.apply_onto(&StandaloneOptions::default())
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ChunkOptionsPatch {
    max_chars: Option<usize>,
    max_heading_level: Option<u8>,
    include_code_in_text: Option<bool>,
    overlap_chars: Option<usize>,
    attach_referenced_footnotes: Option<bool>,
    repeat_table_headers: Option<bool>,
    expand_structured_fences: Option<bool>,
    doc_id: Option<String>,
}

impl ChunkOptionsPatch {
    fn apply_onto(&self, base: &ChunkOptions) -> ChunkOptions {
        let mut merged = base.clone();
        if let Some(v) = self.max_chars {
            merged.max_chars = Some(v);
        }
        if let Some(v) = self.max_heading_level {
            merged.max_heading_level = v;
        }
        if let Some(v) = self.include_code_in_text {
            merged.include_code_in_text = v;
        }
        if let Some(v) = self.overlap_chars {
            merged.overlap_chars = v;
        }
        if let Some(v) = self.attach_referenced_footnotes {
            merged.attach_referenced_footnotes = v;
        }
        if let Some(v) = self.repeat_table_headers {
            merged.repeat_table_headers = v;
        }
        if let Some(v) = self.expand_structured_fences {
            merged.expand_structured_fences = v;
        }
        if let Some(v) = &self.doc_id {
            merged.doc_id = Some(v.clone());
        }
        merged
    }

    fn to_options(&self) -> ChunkOptions {
        self.apply_onto(&ChunkOptions::default())
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct AiMarkdownOptionsPatch {
    include_front_matter: Option<bool>,
    expand_structured_fences: Option<bool>,
    strip_layout_containers: Option<bool>,
    normalize_blank_lines: Option<bool>,
}

impl AiMarkdownOptionsPatch {
    fn apply_onto(&self, base: &AiMarkdownOptions) -> AiMarkdownOptions {
        let mut merged = base.clone();
        if let Some(v) = self.include_front_matter {
            merged.include_front_matter = v;
        }
        if let Some(v) = self.expand_structured_fences {
            merged.expand_structured_fences = v;
        }
        if let Some(v) = self.strip_layout_containers {
            merged.strip_layout_containers = v;
        }
        if let Some(v) = self.normalize_blank_lines {
            merged.normalize_blank_lines = v;
        }
        merged
    }
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct LlmsOptionsPatch {
    title: Option<String>,
    summary: Option<String>,
    notes: Option<String>,
    base_url: Option<String>,
    default_section: Option<String>,
    ai_markdown: Option<AiMarkdownOptionsPatch>,
}

impl LlmsOptionsPatch {
    fn apply_onto(&self, base: &LlmsOptions) -> LlmsOptions {
        let mut merged = base.clone();
        if let Some(v) = &self.title {
            merged.title = v.clone();
        }
        if let Some(v) = &self.summary {
            merged.summary = Some(v.clone());
        }
        if let Some(v) = &self.notes {
            merged.notes = Some(v.clone());
        }
        if let Some(v) = &self.base_url {
            merged.base_url = Some(v.clone());
        }
        if let Some(v) = &self.default_section {
            merged.default_section = v.clone();
        }
        if let Some(patch) = &self.ai_markdown {
            merged.ai_markdown = patch.apply_onto(&merged.ai_markdown);
        }
        merged
    }

    fn to_options(&self) -> LlmsOptions {
        self.apply_onto(&LlmsOptions::default())
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct ProfileConfigRaw {
    options: Option<RenderOptionsPatch>,
    lint: Option<LintOptionsPatch>,
    theme: Option<String>,
    theme_tokens_css: Option<String>,
    theme_tokens_json: Option<String>,
    theme_light: Option<String>,
    theme_dark: Option<String>,
    standalone: Option<StandaloneOptionsPatch>,
    cache_dir: Option<String>,
    include_dir: Option<String>,
    vars_files: Vec<String>,
    chunks: Option<ChunkOptionsPatch>,
    llms: Option<LlmsOptionsPatch>,
}

/// Named profile overrides declared under `[profiles.<name>]` in `sorane-mark.toml`.
#[derive(Debug, Default, Clone)]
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
    /// Overrides merged onto root `[llms]`.
    pub llms: Option<LlmsOptions>,
    options_patch: Option<RenderOptionsPatch>,
    lint_patch: Option<LintOptionsPatch>,
    standalone_patch: Option<StandaloneOptionsPatch>,
    chunks_patch: Option<ChunkOptionsPatch>,
    llms_patch: Option<LlmsOptionsPatch>,
}

impl<'de> Deserialize<'de> for ProfileConfig {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = ProfileConfigRaw::deserialize(deserializer)?;
        Ok(Self {
            options: raw.options.as_ref().map(RenderOptionsPatch::to_options),
            lint: raw.lint.as_ref().map(LintOptionsPatch::to_options),
            theme: raw.theme,
            theme_tokens_css: raw.theme_tokens_css,
            theme_tokens_json: raw.theme_tokens_json,
            theme_light: raw.theme_light,
            theme_dark: raw.theme_dark,
            standalone: raw
                .standalone
                .as_ref()
                .map(StandaloneOptionsPatch::to_options),
            cache_dir: raw.cache_dir,
            include_dir: raw.include_dir,
            vars_files: raw.vars_files,
            chunks: raw.chunks.as_ref().map(ChunkOptionsPatch::to_options),
            llms: raw.llms.as_ref().map(LlmsOptionsPatch::to_options),
            options_patch: raw.options,
            lint_patch: raw.lint,
            standalone_patch: raw.standalone,
            chunks_patch: raw.chunks,
            llms_patch: raw.llms,
        })
    }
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
    /// Default AI-ready export and `llms.txt` / `llms-full.txt` options (`[llms]`).
    pub llms: Option<LlmsOptions>,
    /// Optional publication / Vivliostyle export configuration (`[publication]`).
    pub publication: Option<PublicationConfig>,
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

struct ResolvedThemeFields {
    theme: Option<String>,
    theme_tokens_css: Option<String>,
    theme_tokens_json: Option<String>,
    theme_light: Option<String>,
    theme_dark: Option<String>,
}

fn validate_profile_theme(
    base: &ProjectConfig,
    name: &str,
    profile: &ProfileConfig,
) -> Result<ResolvedThemeFields, ConfigError> {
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

    let mut theme = base.theme.clone();
    let mut theme_tokens_css = base.theme_tokens_css.clone();
    let mut theme_tokens_json = base.theme_tokens_json.clone();
    let mut theme_light = base.theme_light.clone();
    let mut theme_dark = base.theme_dark.clone();

    if let Some(t) = &profile.theme {
        theme = Some(t.clone());
        if t == "auto" {
            theme_tokens_css = None;
            theme_tokens_json = None;
        } else {
            theme_light = None;
            theme_dark = None;
        }
    }
    if let Some(css) = &profile.theme_tokens_css {
        theme_tokens_css = Some(css.clone());
        theme_tokens_json = None;
    }
    if let Some(json) = &profile.theme_tokens_json {
        theme_tokens_json = Some(json.clone());
        theme_tokens_css = None;
    }
    if let Some(light) = &profile.theme_light {
        theme_light = Some(light.clone());
    }
    if let Some(dark) = &profile.theme_dark {
        theme_dark = Some(dark.clone());
    }

    validate_theme_fields(
        theme.as_deref(),
        theme_tokens_css.as_deref(),
        theme_tokens_json.as_deref(),
        theme_light.as_deref(),
        theme_dark.as_deref(),
        &format!("profile '{name}' in sorane-mark.toml"),
    )?;
    Ok(ResolvedThemeFields {
        theme,
        theme_tokens_css,
        theme_tokens_json,
        theme_light,
        theme_dark,
    })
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
    merged.csl_styles.extend(
        overlay
            .csl_styles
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
    merged.emit_source_lines |= overlay.emit_source_lines;
    if overlay.footnotes != defaults.footnotes {
        merged.footnotes = overlay.footnotes;
    }
    merged.sectionize |= overlay.sectionize;
    merged.allow_safe_html |= overlay.allow_safe_html;
    if overlay.edition_containers != defaults.edition_containers {
        merged.edition_containers = overlay.edition_containers;
    }
    merged.hard_line_breaks |= overlay.hard_line_breaks;
    if overlay.dialect != defaults.dialect {
        merged.dialect = overlay.dialect;
    }
    merged
}

fn merge_lint_options(base: &LintOptions, overlay: &LintOptions) -> LintOptions {
    let mut merged = base.clone();
    if overlay.profile.is_some() {
        merged.profile = overlay.profile;
    }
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
    if !overlay.embed_json_ld {
        merged.embed_json_ld = false;
    }
    if overlay.page_size.is_some() {
        merged.page_size = overlay.page_size.clone();
    }
    if overlay.page_margin.is_some() {
        merged.page_margin = overlay.page_margin.clone();
    }
    if overlay.writing_mode != WritingMode::default() {
        merged.writing_mode = overlay.writing_mode;
    }
    merged.spread |= overlay.spread;
    if !overlay.print_link_urls {
        merged.print_link_urls = false;
    }
    merged.target_counter_pages |= overlay.target_counter_pages;
    if !overlay.layout_styles {
        merged.layout_styles = false;
    }
    if !overlay.embed_base_css {
        merged.embed_base_css = false;
    }
    merged.css_layer |= overlay.css_layer;
    if !overlay.stylesheets.is_empty() {
        merged.stylesheets = overlay.stylesheets.clone();
    }
    merged.include_title_page |= overlay.include_title_page;
    merged.paged_footnotes_css |= overlay.paged_footnotes_css;
    if overlay.columns.is_some() {
        merged.columns = overlay.columns;
    }
    merged.column_separator |= overlay.column_separator;
    if overlay.header.is_some() {
        merged.header = overlay.header.clone();
    }
    if overlay.footer.is_some() {
        merged.footer = overlay.footer.clone();
    }
    if overlay.watermark.is_some() {
        merged.watermark = overlay.watermark.clone();
    }
    if overlay.classification.is_some() {
        merged.classification = overlay.classification.clone();
    }
    if overlay.font_family.is_some() {
        merged.font_family = overlay.font_family.clone();
    }
    if overlay.east_asian_font.is_some() {
        merged.east_asian_font = overlay.east_asian_font.clone();
    }
    if overlay.font_size.is_some() {
        merged.font_size = overlay.font_size.clone();
    }
    if overlay.line_height.is_some() {
        merged.line_height = overlay.line_height.clone();
    }
    if overlay.typesetting.is_some() {
        merged.typesetting = overlay.typesetting;
    }
    if overlay.page_grid.is_some() {
        merged.page_grid = overlay.page_grid.clone();
    }
    if overlay.indent_paragraphs.is_some() {
        merged.indent_paragraphs = overlay.indent_paragraphs.clone();
    }
    if overlay.hanging_indent.is_some() {
        merged.hanging_indent = overlay.hanging_indent.clone();
    }
    merged.cover_page |= overlay.cover_page;
    if overlay.design_system.is_some() {
        merged.design_system = overlay.design_system.clone();
    }
    if overlay.prepress.is_some() {
        merged.prepress = overlay.prepress.clone();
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

fn merge_llms_options(base: &LlmsOptions, overlay: &LlmsOptions) -> LlmsOptions {
    let defaults = LlmsOptions::default();
    let mut merged = base.clone();
    if overlay.title != defaults.title {
        merged.title = overlay.title.clone();
    }
    if overlay.summary.is_some() {
        merged.summary = overlay.summary.clone();
    }
    if overlay.notes.is_some() {
        merged.notes = overlay.notes.clone();
    }
    if overlay.base_url.is_some() {
        merged.base_url = overlay.base_url.clone();
    }
    if overlay.default_section != defaults.default_section {
        merged.default_section = overlay.default_section.clone();
    }
    if overlay.ai_markdown.include_front_matter {
        merged.ai_markdown.include_front_matter = true;
    }
    if !overlay.ai_markdown.expand_structured_fences {
        merged.ai_markdown.expand_structured_fences = false;
    }
    if !overlay.ai_markdown.strip_layout_containers {
        merged.ai_markdown.strip_layout_containers = false;
    }
    if !overlay.ai_markdown.normalize_blank_lines {
        merged.ai_markdown.normalize_blank_lines = false;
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
        for (name, profile) in &config.profiles {
            validate_profile_theme(&config, name, profile)?;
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

        let ResolvedThemeFields {
            theme,
            theme_tokens_css,
            theme_tokens_json,
            theme_light,
            theme_dark,
        } = validate_profile_theme(self, name, profile)?;

        let mut resolved = self.clone();
        if let Some(patch) = &profile.options_patch {
            let base = resolved.options.take().unwrap_or_default();
            resolved.options = Some(patch.apply_onto(&base));
        } else if let Some(overlay) = &profile.options {
            let base = resolved.options.take().unwrap_or_default();
            resolved.options = Some(merge_render_options(&base, overlay));
        }
        if let Some(patch) = &profile.lint_patch {
            let base = resolved.lint.take().unwrap_or_default();
            resolved.lint = Some(patch.apply_onto(&base));
        } else if let Some(overlay) = &profile.lint {
            let base = resolved.lint.take().unwrap_or_default();
            resolved.lint = Some(merge_lint_options(&base, overlay));
        }
        resolved.theme = theme;
        resolved.theme_tokens_css = theme_tokens_css;
        resolved.theme_tokens_json = theme_tokens_json;
        resolved.theme_light = theme_light;
        resolved.theme_dark = theme_dark;
        if let Some(patch) = &profile.standalone_patch {
            let base = resolved.standalone.take().unwrap_or_default();
            resolved.standalone = Some(patch.apply_onto(&base));
        } else if let Some(overlay) = &profile.standalone {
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
        if let Some(patch) = &profile.chunks_patch {
            let base = resolved.chunks.take().unwrap_or_default();
            resolved.chunks = Some(patch.apply_onto(&base));
        } else if let Some(overlay) = &profile.chunks {
            let base = resolved.chunks.take().unwrap_or_default();
            resolved.chunks = Some(merge_chunk_options(&base, overlay));
        }
        if let Some(patch) = &profile.llms_patch {
            let base = resolved.llms.take().unwrap_or_default();
            resolved.llms = Some(patch.apply_onto(&base));
        } else if let Some(overlay) = &profile.llms {
            let base = resolved.llms.take().unwrap_or_default();
            resolved.llms = Some(merge_llms_options(&base, overlay));
        }

        Ok(resolved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn llms_config_parses_merges_profiles_and_rejects_unknown_fields() {
        let toml = r#"
[llms]
title = "Agency Portal"
summary = "Public technical standards."
base_url = "https://standards.example.gov"
default_section = "Core"

[llms.ai_markdown]
include_front_matter = true
expand_structured_fences = true

[profiles.partner.llms]
title = "Partner Portal"
notes = "Partner distribution only."

[profiles.partner.llms.ai_markdown]
strip_layout_containers = false
"#;
        let cfg = ProjectConfig::from_toml(toml).expect("valid llms config");
        let root_llms = cfg.llms.as_ref().expect("root llms");
        assert_eq!(root_llms.title, "Agency Portal");
        assert_eq!(
            root_llms.summary.as_deref(),
            Some("Public technical standards.")
        );
        assert_eq!(
            root_llms.base_url.as_deref(),
            Some("https://standards.example.gov")
        );
        assert_eq!(root_llms.default_section, "Core");
        assert!(root_llms.ai_markdown.include_front_matter);
        assert!(root_llms.ai_markdown.strip_layout_containers);

        let partner = cfg.resolve_profile("partner").expect("partner profile");
        let partner_llms = partner.llms.expect("merged partner llms");
        assert_eq!(partner_llms.title, "Partner Portal");
        assert_eq!(
            partner_llms.summary.as_deref(),
            Some("Public technical standards.")
        );
        assert_eq!(
            partner_llms.notes.as_deref(),
            Some("Partner distribution only.")
        );
        assert!(partner_llms.ai_markdown.include_front_matter);
        assert!(partner_llms.ai_markdown.expand_structured_fences);
        assert!(!partner_llms.ai_markdown.strip_layout_containers);

        let invalid = ProjectConfig::from_toml("[llms]\nunknown_key = 1\n");
        assert!(invalid.is_err());
        let invalid_profile =
            ProjectConfig::from_toml("[profiles.bad.llms.ai_markdown]\nextra_field = true\n");
        assert!(invalid_profile.is_err());
    }
}
