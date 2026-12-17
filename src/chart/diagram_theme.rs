// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::HashSet,
    sync::{LazyLock, Mutex, Once},
};

use charts_rs::{Color, DiagramLanguage, DiagramRenderOptions};

const MAX_CACHED_THEMES: usize = 64;
const DYNAMIC_THEME_NAME: &str = "sorane-mark-dynamic";

static REGISTERED_THEMES: LazyLock<Mutex<HashSet<u64>>> =
    LazyLock::new(|| Mutex::new(HashSet::new()));
static DYNAMIC_THEME_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

pub(crate) fn quote(label: &str) -> String {
    serde_json::to_string(label).expect("strings can be encoded")
}

pub(crate) fn render_diagram(
    language: DiagramLanguage,
    source: &str,
    theme: Option<&crate::Theme>,
) -> Result<String, String> {
    const BASE_THEME_NAME: &str = "sorane-mark-transparent";
    static REGISTER_THEME: Once = Once::new();
    REGISTER_THEME.call_once(|| {
        let mut theme = (*charts_rs::get_theme(charts_rs::THEME_LIGHT)).clone();
        theme.background_color.a = 0;
        charts_rs::add_theme(BASE_THEME_NAME, theme);
    });

    let custom_spec = match theme {
        Some(t)
            if !t.chart_colors().is_empty()
                || t.color("text").is_some()
                || t.color("primary").is_some()
                || t.color("surface_subtle").is_some()
                || t.is_dark() =>
        {
            let dark = t.is_dark();
            let mut hash = 0xcbf2_9ce4_8422_2325_u64;
            let mut mix = |tag: &str, value: &str| {
                for b in tag.bytes() {
                    hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
                }
                hash = (hash ^ u64::from(b':')).wrapping_mul(0x0100_0000_01b3);
                for b in value.bytes() {
                    hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
                }
                hash = (hash ^ u64::from(b';')).wrapping_mul(0x0100_0000_01b3);
            };
            if dark {
                mix("mode", "dark");
            }
            for c in t.chart_colors() {
                mix("chart", c);
            }
            for role in ["text", "primary", "surface_subtle"] {
                if let Some(v) = t.color(role) {
                    mix(role, v);
                }
            }
            Some((t, dark, hash))
        }
        _ => None,
    };

    let mut dynamic_guard = None;
    let theme_name = if let Some((t, dark, hash)) = custom_spec {
        let mut cache = REGISTERED_THEMES.lock().unwrap_or_else(|e| e.into_inner());
        let name = format!("sorane-mark-t-{hash:016x}");
        if cache.contains(&hash) {
            drop(cache);
            name
        } else {
            let build_custom = || {
                let base_theme = if dark {
                    charts_rs::THEME_DARK
                } else {
                    charts_rs::THEME_LIGHT
                };
                let mut custom = (*charts_rs::get_theme(base_theme)).clone();
                custom.background_color.a = 0;
                if !t.chart_colors().is_empty() {
                    custom.series.colors = t
                        .chart_colors()
                        .iter()
                        .map(|c| Color::from(c.as_str()))
                        .collect();
                } else if let Some(primary) = t.color("primary")
                    && !custom.series.colors.is_empty()
                {
                    custom.series.colors[0] = Color::from(primary);
                }
                if let Some(ink) = t.color("text") {
                    let c = Color::from(ink);
                    custom.title.font.color = c;
                    custom.sub_title.font.color = c;
                    custom.legend.font.color = c;
                    custom.x_axis.font.color = c;
                    custom.y_axis.font.color = c;
                }
                if let Some(primary) = t.color("primary") {
                    let c = Color::from(primary);
                    custom.x_axis.stroke_color = c;
                    custom.table_border_color = c;
                }
                if let Some(subtle) = t.color("surface_subtle") {
                    custom.table_header_color = Color::from(subtle);
                }
                custom
            };
            if cache.len() < MAX_CACHED_THEMES {
                charts_rs::add_theme(&name, build_custom());
                cache.insert(hash);
                drop(cache);
                name
            } else {
                drop(cache);
                let guard = DYNAMIC_THEME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                charts_rs::add_theme(DYNAMIC_THEME_NAME, build_custom());
                dynamic_guard = Some(guard);
                DYNAMIC_THEME_NAME.to_owned()
            }
        }
    } else {
        BASE_THEME_NAME.to_owned()
    };

    // A theme default lets declarations such as DOT's bgcolor take precedence.
    let mut options = DiagramRenderOptions::default();
    options.theme = Some(theme_name);
    let result =
        charts_rs::render_diagram(language, source, &options).map_err(|error| error.to_string());
    drop(dynamic_guard);
    result
}
