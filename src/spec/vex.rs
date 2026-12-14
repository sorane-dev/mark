// SPDX-License-Identifier: MIT OR Apache-2.0

use serde_json::Value;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};

use super::{
    MAX_SPEC_ROWS, Rendered, attribute, items, join_nonempty, nonempty_attr, repr, table, text,
};

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let root: Value = serde_json::from_str(source).map_err(|error| error.to_string())?;
    let statements = root["statements"]
        .as_array()
        .ok_or("expected an OpenVEX JSON document with statements")?;
    if !text(&root["@context"]).contains("openvex") && root.get("author").is_none() {
        return Err("expected an OpenVEX JSON document".into());
    }
    if statements.len() > MAX_SPEC_ROWS {
        return Err("OpenVEX preview exceeds 1024 statements".into());
    }

    let status_filter = attribute(attrs, "status");
    if let Some(ref status) = status_filter
        && !matches!(
            status.as_str(),
            "affected" | "fixed" | "not_affected" | "under_investigation"
        )
    {
        return Err("expected status=affected, fixed, not_affected, or under_investigation".into());
    }
    let layout = parse_layout(attrs, Layout::Tree, true)?;
    let include_source = parse_include_source(attrs)?;
    let doc_id = text(&root["@id"]);
    let author = text(&root["author"]);
    let role = text(&root["role"]);
    let timestamp = text(&root["timestamp"]);
    let version = repr(&root["version"]);

    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "OpenVEX".into());
    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: "json",
        source_label: source_label_for_lang("json"),
        include_source,
    };
    if layout == Layout::Source {
        return Ok(render_source_only(&config));
    }

    let mut affected = 0usize;
    let mut fixed = 0usize;
    let mut not_affected = 0usize;
    let mut investigating = 0usize;
    let mut entries = Vec::new();

    for statement in statements {
        let status = text(&statement["status"]);
        if !matches!(
            status,
            "affected" | "fixed" | "not_affected" | "under_investigation"
        ) {
            return Err(format!("invalid OpenVEX statement status {status}"));
        }
        match status {
            "affected" => affected += 1,
            "fixed" => fixed += 1,
            "not_affected" => not_affected += 1,
            "under_investigation" => investigating += 1,
            _ => {}
        }

        let vuln = &statement["vulnerability"];
        let vuln_name = vuln["name"]
            .as_str()
            .or_else(|| vuln["@id"].as_str())
            .or_else(|| vuln.as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or("OpenVEX statements require a vulnerability identifier")?;

        if status_filter
            .as_deref()
            .is_some_and(|wanted| wanted != status)
        {
            continue;
        }

        let aliases = items(&vuln["aliases"])
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        let products = format_products(&statement["products"]);
        let justification = text(&statement["justification"]);
        let impact = join_nonempty(
            &[
                text(&statement["impact_statement"]),
                text(&statement["action_statement"]),
            ],
            " · ",
        );

        entries.push(Entry {
            name: vuln_name.to_owned(),
            cells: [
                status.to_owned(),
                products,
                justification.to_owned(),
                impact,
                aliases,
            ]
            .into_iter()
            .map(Cell::Text)
            .collect(),
        });
    }

    let sections = if entries.is_empty() {
        Vec::new()
    } else {
        vec![Section {
            title: "Statements".into(),
            columns: vec![
                "Vulnerability".into(),
                "Status".into(),
                "Products".into(),
                "Justification".into(),
                "Impact / Action".into(),
                "Aliases".into(),
            ],
            entries,
        }]
    };

    let total_str = statements.len().to_string();
    let affected_str = affected.to_string();
    let fixed_str = fixed.to_string();
    let not_affected_str = not_affected.to_string();
    let investigating_str = investigating.to_string();

    if layout == Layout::Table {
        let mut html = table(
            &title,
            &[
                "Document ID",
                "Author",
                "Statements",
                "Affected",
                "Fixed",
                "Not affected",
                "Under investigation",
            ],
            [vec![
                doc_id.to_owned(),
                author.to_owned(),
                total_str,
                affected_str,
                fixed_str,
                not_affected_str,
                investigating_str,
            ]],
        );
        for section in &sections {
            let columns: Vec<&str> = section.columns.iter().map(String::as_str).collect();
            let rows = section.entries.iter().map(|entry| {
                std::iter::once(entry.name.clone())
                    .chain(entry.cells.iter().map(Cell::table_text))
                    .collect()
            });
            html.push_str(&table(&section.title, &columns, rows));
        }
        if include_source {
            append_source_disclosure(&mut html, &config);
        }
        return Ok(html);
    }

    Ok(render_tree(
        &config,
        &[
            ("Document ID", doc_id),
            ("Author", author),
            ("Role", role),
            ("Timestamp", timestamp),
            ("Version", &version),
            ("Statements", &total_str),
            ("Affected", &affected_str),
            ("Fixed", &fixed_str),
            ("Not affected", &not_affected_str),
            ("Under investigation", &investigating_str),
        ],
        &sections,
    ))
}

fn format_products(value: &Value) -> String {
    let mut labels = Vec::new();
    for product in items(value) {
        let base = if let Some(raw) = product.as_str() {
            raw
        } else {
            product["@id"]
                .as_str()
                .or_else(|| product["identifiers"]["purl"].as_str())
                .or_else(|| product["identifiers"]["cpe23"].as_str())
                .unwrap_or_default()
        };
        let subs: Vec<&str> = items(&product["subcomponents"])
            .filter_map(|sub| {
                sub.as_str()
                    .or_else(|| sub["@id"].as_str())
                    .or_else(|| sub["identifiers"]["purl"].as_str())
            })
            .collect();
        let entry = match (base.trim().is_empty(), subs.is_empty()) {
            (false, false) => format!("{base} [{}]", subs.join(", ")),
            (false, true) => base.to_owned(),
            (true, false) => subs.join(", "),
            (true, true) => String::new(),
        };
        if !entry.is_empty() {
            labels.push(entry);
        }
    }
    labels.join(", ")
}
