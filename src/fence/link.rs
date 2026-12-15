// SPDX-License-Identifier: MIT OR Apache-2.0

use serde::Deserialize;

use crate::inline::{escape, safe_url};

use super::{DiagramImage, nonempty_attr, qr::qr, render_image};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LinkCard {
    #[serde(alias = "href", alias = "link")]
    url: String,
    #[serde(alias = "name")]
    title: Option<String>,
    #[serde(alias = "desc", alias = "summary")]
    description: Option<String>,
}

pub(super) fn render_link(source: &str, attrs: &str) -> Result<String, String> {
    let body = source.trim();
    let card = if body.contains(char::is_whitespace) || body.starts_with('{') {
        Some(crate::metadata::parse_yaml::<LinkCard>(body).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let url = card.as_ref().map_or(body, |card| card.url.trim());
    if url.is_empty() || url.chars().any(char::is_whitespace) || !safe_url(url, false) {
        return Err("expected one safe URL".into());
    }
    let override_title = nonempty_attr(attrs, "title");
    let title = override_title
        .as_deref()
        .or_else(|| {
            card.as_ref()?
                .title
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        })
        .unwrap_or(url);
    let destination = escape(url);
    let mut link = format!(
        "<p class=\"sorane-link\"><a href=\"{destination}\">{}</a>",
        escape(title)
    );
    let Some(card) = &card else {
        return Ok(format!("{link}</p>\n"));
    };
    if title != url {
        link.push_str(&format!("<br><small>{destination}</small>"));
    }
    if let Some(text) = card
        .description
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        link.push_str(&format!("<br>{}", escape(text)));
    }
    // A QR code is useful on paper only when the destination stands alone.
    // Keep the readable link even when the URL exceeds the QR capacity.
    let mut html = format!("<div class=\"sorane-link-card\">{link}</p>");
    if let Some((scheme, rest)) = url.split_once("://")
        && (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !rest.is_empty()
        && !rest.starts_with(['/', '?', '#'])
        && let Ok(svg) = qr(url, "")
    {
        html.push_str(&render_image(url, "qr", "", DiagramImage::Svg(svg))?);
    }
    html.push_str("</div>\n");
    Ok(html)
}
