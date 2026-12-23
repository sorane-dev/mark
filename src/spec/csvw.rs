// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::HashSet, fmt::Write as _};

use serde_json::Value;

use crate::disclosure::Layout;

use super::{
    AuditFinding, MAX_SPEC_ROWS, Rendered, Severity, SpecLayout, array_at, attribute, entries,
    findings_section, findings_summary_count, first_nonempty, is_unsafe_uri_scheme, items,
    lang_map_text, nonempty_attr, push_finding, push_section, repr, str_at, text_entry,
    value_with_lang,
};

struct CsvwColumn {
    table: String,
    name: String,
    titles: String,
    datatype: String,
    required: bool,
    null_vals: String,
    is_virtual: bool,
    mapping_uri: String,
    description: String,
}

struct CsvwKey {
    table: String,
    kind: &'static str,
    columns: String,
    ref_resource: String,
    ref_columns: String,
}

struct CsvwTableSummary {
    url: String,
    title: String,
    col_count: usize,
    key_count: usize,
    dialect: String,
}

struct ParsedCsvw {
    title: String,
    kind_label: &'static str,
    context_label: String,
    tables: Vec<CsvwTableSummary>,
    columns: Vec<CsvwColumn>,
    keys: Vec<CsvwKey>,
    provenance: Vec<(&'static str, String)>,
    findings: Vec<AuditFinding>,
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let (root, src_lang) = value_with_lang(source)?;
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
    let table_filter = attribute(attrs, "table").map(|s| s.trim().to_ascii_lowercase());
    let parsed = parse_csvw(
        &root,
        table_filter.as_deref().filter(|s| !s.is_empty()),
        nonempty_attr(attrs, "title").as_deref(),
    )?;

    let view = spec_layout.view(&parsed.title, source, src_lang, "csvw");
    if view.is_source() {
        return Ok(view.render_source());
    }

    let table_count = parsed.tables.len().to_string();
    let col_count = parsed.columns.len().to_string();
    let key_count = parsed.keys.len().to_string();
    let findings_count = findings_summary_count(parsed.findings.len());

    let overview = [
        ("Kind", parsed.kind_label),
        ("Context", parsed.context_label.as_str()),
        ("Tables", table_count.as_str()),
        ("Columns", col_count.as_str()),
        ("Keys", key_count.as_str()),
        ("Audit Findings", findings_count.as_str()),
    ];

    let mut sections = Vec::new();
    let table_entries: Vec<_> = parsed
        .tables
        .iter()
        .map(|t| {
            text_entry(
                &t.url,
                [
                    t.title.clone(),
                    t.col_count.to_string(),
                    t.key_count.to_string(),
                    t.dialect.clone(),
                ],
            )
        })
        .collect();
    push_section(
        &mut sections,
        "Tables",
        &["URL", "Title", "Columns", "Keys", "Dialect"],
        table_entries,
    );

    let col_entries: Vec<_> = parsed
        .columns
        .iter()
        .map(|c| {
            let label = first_nonempty(&[&c.name, &c.titles, "(unnamed)"]);
            let req = if c.required { "yes" } else { "no" };
            let virt = if c.is_virtual { "yes" } else { "no" };
            text_entry(
                label,
                [
                    c.table.clone(),
                    c.titles.clone(),
                    c.datatype.clone(),
                    req.into(),
                    c.null_vals.clone(),
                    virt.into(),
                    c.mapping_uri.clone(),
                    c.description.clone(),
                ],
            )
        })
        .collect();
    push_section(
        &mut sections,
        "Columns",
        &[
            "Column",
            "Table",
            "Titles",
            "Datatype",
            "Required",
            "Null",
            "Virtual",
            "Mapping URI",
            "Description",
        ],
        col_entries,
    );

    let key_entries: Vec<_> = parsed
        .keys
        .iter()
        .map(|k| {
            text_entry(
                k.kind,
                [
                    k.table.clone(),
                    k.columns.clone(),
                    k.ref_resource.clone(),
                    k.ref_columns.clone(),
                ],
            )
        })
        .collect();
    push_section(
        &mut sections,
        "Keys & Integrity",
        &[
            "Kind",
            "Table",
            "Columns",
            "Referenced Resource",
            "Referenced Columns",
        ],
        key_entries,
    );

    let prov_entries: Vec<_> = parsed
        .provenance
        .iter()
        .filter(|(_, v)| !v.trim().is_empty())
        .map(|(k, v)| text_entry(*k, [v.clone()]))
        .collect();
    push_section(
        &mut sections,
        "Dialect & Provenance",
        &["Property", "Value"],
        prov_entries,
    );

    for sec in &mut sections {
        if sec.title == "Tables" {
            super::attach_entry_ids(sec, "dataset-table");
        }
    }

    if let Some(sec) = findings_section("Audit Findings", "Target", &parsed.findings) {
        sections.push(sec);
    }

    Ok(view.render(&overview, &sections))
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    let (root, _) = value_with_lang(source).ok()?;
    let parsed = parse_csvw(&root, None, None).ok()?;
    let mut out = format!(
        "[CSVW {}] {} (tables: {}, columns: {})",
        parsed.kind_label,
        parsed.title,
        parsed.tables.len(),
        parsed.columns.len()
    );
    for col in parsed.columns.iter().take(40) {
        let label = first_nonempty(&[&col.name, &col.titles, "(unnamed)"]);
        let dt = if col.datatype.is_empty() {
            "string"
        } else {
            &col.datatype
        };
        let prefix = if col.table.is_empty() {
            String::new()
        } else {
            format!("{} :: ", col.table)
        };
        let _ = write!(out, "\n・ {prefix}{label} ({dt})");
        if !col.description.is_empty() {
            let _ = write!(
                out,
                ": {}",
                crate::util::truncate_single_line(&col.description, 100)
            );
        }
    }
    if !parsed.findings.is_empty() {
        let _ = write!(out, "\nFindings: {}", parsed.findings.len());
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    let (root, _) = match value_with_lang(source) {
        Ok(v) => v,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let parsed = match parse_csvw(&root, None, None) {
        Ok(p) => p,
        Err(err) => return crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    };
    let entities = parsed
        .tables
        .iter()
        .map(|t| crate::analysis::spec_extract::ExtractedEntity {
            kind: "dataset-table".into(),
            id: t.url.clone(),
            anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                "dataset-table",
                &t.url,
            )),
            label: (!t.title.trim().is_empty()).then(|| t.title.clone()),
            references: Vec::new(),
        })
        .collect();
    let findings = super::findings_to_extract(&parsed.findings);
    let data = serde_json::json!({
        "title": parsed.title,
        "kind": parsed.kind_label,
        "context": parsed.context_label,
        "tables": parsed.tables.iter().map(|t| serde_json::json!({
            "url": t.url,
            "title": t.title,
            "columns": t.col_count,
            "keys": t.key_count,
            "dialect": t.dialect,
        })).collect::<Vec<_>>(),
        "columns": parsed.columns.iter().map(|c| serde_json::json!({
            "table": c.table,
            "name": c.name,
            "titles": c.titles,
            "datatype": c.datatype,
            "required": c.required,
            "virtual": c.is_virtual,
            "mapping_uri": c.mapping_uri,
            "description": c.description,
        })).collect::<Vec<_>>(),
        "keys": parsed.keys.iter().map(|k| serde_json::json!({
            "table": k.table,
            "kind": k.kind,
            "columns": k.columns,
            "referenced_resource": k.ref_resource,
            "referenced_columns": k.ref_columns,
        })).collect::<Vec<_>>(),
    });
    crate::analysis::spec_extract::SpecBlockExtraction::ok(
        Some(parsed.title),
        entities,
        findings,
        data,
    )
}

fn parse_csvw(
    root: &Value,
    table_filter: Option<&str>,
    title_override: Option<&str>,
) -> Result<ParsedCsvw, String> {
    let obj = root
        .as_object()
        .ok_or("expected a CSVW JSON/YAML object mapping")?;
    let has_csvw_ctx = context_mentions_csvw(root.get("@context"));
    let has_tables = obj.get("tables").is_some_and(Value::is_array);
    let has_schema = obj.get("tableSchema").is_some_and(Value::is_object);

    if !has_csvw_ctx && !has_tables && !has_schema {
        return Err(
            "expected a CSVW metadata object with '@context', 'tables', or 'tableSchema'".into(),
        );
    }

    let mut findings = Vec::new();
    if !has_csvw_ctx {
        push_finding(
            &mut findings,
            Severity::Medium,
            "Missing CSVW @context",
            "@context",
            "Document omits a http://www.w3.org/ns/csvw @context declaration",
        );
    }

    let context_label = format_context(root.get("@context"));
    let group_title = extract_csvw_title(root);
    let title = title_override
        .map(str::to_owned)
        .filter(|s| !s.is_empty())
        .or_else(|| (!group_title.is_empty()).then_some(group_title.clone()))
        .unwrap_or_else(|| {
            if has_tables {
                "CSVW TableGroup".into()
            } else {
                "CSVW Table Metadata".into()
            }
        });

    let group_schema = root.get("tableSchema").filter(|v| v.is_object());
    let group_dialect = root.get("dialect").filter(|v| v.is_object());
    let group_null = format_null_value(root.get("null"));

    let group_url = str_at(root, &["url"]);
    let group_id = str_at(root, &["@id"]);
    audit_uri(&mut findings, group_url, "group.url");
    audit_uri(&mut findings, group_id, "group.@id");

    let mut table_urls: HashSet<String> = HashSet::new();
    let is_group = has_tables;
    let raw_tables: Vec<&Value> = if has_tables {
        let arr: Vec<_> = items(&root["tables"]).collect();
        for t in &arr {
            let u = str_at(t, &["url"]);
            if !u.is_empty() {
                table_urls.insert(u.to_owned());
            }
        }
        arr
    } else {
        vec![root]
    };

    if raw_tables.len() > MAX_SPEC_ROWS {
        return Err(format!("CSVW metadata exceeds {MAX_SPEC_ROWS} tables"));
    }

    let mut tables = Vec::new();
    let mut columns = Vec::new();
    let mut keys = Vec::new();
    let mut row_budget = 0usize;

    for (t_idx, table_val) in raw_tables.iter().enumerate() {
        let t_url = str_at(table_val, &["url"]);
        let t_id = str_at(table_val, &["@id"]);
        let t_title = extract_csvw_title(table_val);
        let display_url = first_nonempty(&[t_url, t_id, &t_title]).to_owned();
        let display_url = if display_url.is_empty() {
            format!("table-{}", t_idx + 1)
        } else {
            display_url
        };

        audit_uri(&mut findings, t_url, "table.url");
        audit_uri(&mut findings, t_id, "table.@id");

        if let Some(want) = table_filter {
            let matches_filter = t_url.to_ascii_lowercase().contains(want)
                || t_id.to_ascii_lowercase().contains(want)
                || t_title.to_ascii_lowercase().contains(want)
                || display_url.to_ascii_lowercase().contains(want);
            if !matches_filter {
                continue;
            }
        }

        let schema = table_val
            .get("tableSchema")
            .filter(|v| v.is_object())
            .or(group_schema);
        let dialect = table_val
            .get("dialect")
            .filter(|v| v.is_object())
            .or(group_dialect);
        let table_null = {
            let own = format_null_value(table_val.get("null"));
            if own.is_empty() {
                group_null.clone()
            } else {
                own
            }
        };

        let mut seen_cols = HashSet::new();
        let mut t_col_count = 0usize;
        let mut t_key_count = 0usize;

        if let Some(schema) = schema {
            let schema_null = {
                let s_null = format_null_value(schema.get("null"));
                if s_null.is_empty() {
                    table_null.clone()
                } else {
                    s_null
                }
            };
            for (c_idx, col) in array_at(schema, &["columns"]).iter().enumerate() {
                row_budget += 1;
                if row_budget > MAX_SPEC_ROWS {
                    return Err(format!("CSVW metadata exceeds {MAX_SPEC_ROWS} entries"));
                }
                let name = str_at(col, &["name"]).to_owned();
                let titles = lang_map_text(&col["titles"]);
                let is_virtual = col.get("virtual").and_then(Value::as_bool) == Some(true);
                let required = col.get("required").and_then(Value::as_bool) == Some(true);
                let col_null = {
                    let c_null = format_null_value(col.get("null"));
                    if c_null.is_empty() {
                        schema_null.clone()
                    } else {
                        c_null
                    }
                };

                if !name.is_empty() {
                    if !seen_cols.insert(name.clone()) {
                        push_finding(
                            &mut findings,
                            Severity::High,
                            "Duplicate column name",
                            format!("{display_url}.{name}"),
                            format!("Column name '{name}' is duplicated in {display_url}"),
                        );
                    }
                } else if titles.is_empty() && !is_virtual {
                    push_finding(
                        &mut findings,
                        Severity::Medium,
                        "Unnamed column",
                        format!("{display_url}#col-{}", c_idx + 1),
                        "Non-virtual column omits both 'name' and 'titles'",
                    );
                }

                let property_url = str_at(col, &["propertyUrl"]);
                let value_url = str_at(col, &["valueUrl"]);
                let about_url = str_at(col, &["aboutUrl"]);
                audit_uri(&mut findings, property_url, "column.propertyUrl");
                audit_uri(&mut findings, value_url, "column.valueUrl");
                audit_uri(&mut findings, about_url, "column.aboutUrl");

                let mapping_uri = first_nonempty(&[property_url, value_url, about_url]).to_owned();
                let description = extract_description(col);

                columns.push(CsvwColumn {
                    table: if is_group {
                        display_url.clone()
                    } else {
                        String::new()
                    },
                    name,
                    titles,
                    datatype: format_datatype(&col["datatype"]),
                    required,
                    null_vals: col_null,
                    is_virtual,
                    mapping_uri,
                    description,
                });
                t_col_count += 1;
            }

            if let Some(pk) = schema.get("primaryKey")
                && !pk.is_null()
            {
                let pk_cols = string_or_list(pk);
                if !pk_cols.is_empty() {
                    for col_ref in &pk_cols {
                        if !seen_cols.is_empty() && !seen_cols.contains(col_ref) {
                            push_finding(
                                &mut findings,
                                Severity::High,
                                "Unknown key column",
                                format!("{display_url}.primaryKey"),
                                format!("primaryKey references undefined column '{col_ref}'"),
                            );
                        }
                    }
                    row_budget += 1;
                    if row_budget > MAX_SPEC_ROWS {
                        return Err(format!("CSVW metadata exceeds {MAX_SPEC_ROWS} entries"));
                    }
                    keys.push(CsvwKey {
                        table: display_url.clone(),
                        kind: "Primary key",
                        columns: pk_cols.join(", "),
                        ref_resource: String::new(),
                        ref_columns: String::new(),
                    });
                    t_key_count += 1;
                }
            }

            for fk in array_at(schema, &["foreignKeys"]) {
                row_budget += 1;
                if row_budget > MAX_SPEC_ROWS {
                    return Err(format!("CSVW metadata exceeds {MAX_SPEC_ROWS} entries"));
                }
                let src_cols = fk
                    .get("columnReference")
                    .map(string_or_list)
                    .unwrap_or_default();
                for col_ref in &src_cols {
                    if !seen_cols.is_empty() && !seen_cols.contains(col_ref) {
                        push_finding(
                            &mut findings,
                            Severity::High,
                            "Unknown key column",
                            format!("{display_url}.foreignKeys"),
                            format!("foreignKeys references undefined column '{col_ref}'"),
                        );
                    }
                }
                let ref_obj = &fk["reference"];
                let resource = first_nonempty(&[
                    str_at(ref_obj, &["resource"]),
                    str_at(ref_obj, &["schemaReference"]),
                ])
                .to_owned();
                audit_uri(&mut findings, &resource, "foreignKey.reference");
                if is_group
                    && !resource.is_empty()
                    && !resource.starts_with("http://")
                    && !resource.starts_with("https://")
                    && !table_urls.contains(&resource)
                {
                    push_finding(
                        &mut findings,
                        Severity::Info,
                        "Unresolved foreign key resource",
                        display_url.clone(),
                        format!(
                            "Foreign key targets '{resource}', which is not listed in TableGroup 'tables'"
                        ),
                    );
                }
                let ref_cols = ref_obj
                    .get("columnReference")
                    .map(string_or_list)
                    .unwrap_or_default();

                keys.push(CsvwKey {
                    table: display_url.clone(),
                    kind: "Foreign key",
                    columns: src_cols.join(", "),
                    ref_resource: resource,
                    ref_columns: ref_cols.join(", "),
                });
                t_key_count += 1;
            }
        }

        tables.push(CsvwTableSummary {
            url: display_url,
            title: t_title,
            col_count: t_col_count,
            key_count: t_key_count,
            dialect: format_dialect_summary(dialect),
        });
    }

    let mut provenance = Vec::new();
    let desc = extract_description(root);
    if !desc.is_empty() {
        provenance.push(("Description", desc));
    }
    let license = first_nonempty(&[
        str_at(root, &["dc:license"]),
        str_at(root, &["dcterms:license"]),
        str_at(root, &["license"]),
    ]);
    if !license.is_empty() {
        provenance.push(("License", license.to_owned()));
    }
    let publisher = first_nonempty(&[
        str_at(root, &["dc:publisher", "schema:name"]),
        str_at(root, &["dcterms:publisher", "schema:name"]),
        str_at(root, &["dc:publisher", "name"]),
        str_at(root, &["dc:publisher"]),
        str_at(root, &["dcterms:publisher"]),
    ]);
    if !publisher.is_empty() {
        provenance.push(("Publisher", publisher.to_owned()));
    }
    if let Some(dialect) = group_dialect {
        let summary = format_dialect_summary(Some(dialect));
        if !summary.is_empty() {
            provenance.push(("Default Dialect", summary));
        }
    } else if !is_group
        && let Some(t) = tables.first()
        && !t.dialect.is_empty()
    {
        provenance.push(("Dialect", t.dialect.clone()));
    }

    Ok(ParsedCsvw {
        title,
        kind_label: if is_group { "TableGroup" } else { "Table" },
        context_label,
        tables,
        columns,
        keys,
        provenance,
        findings,
    })
}

fn context_mentions_csvw(val: Option<&Value>) -> bool {
    let Some(val) = val else {
        return false;
    };
    match val {
        Value::String(s) => s.to_ascii_lowercase().contains("csvw"),
        Value::Array(arr) => arr.iter().any(|v| context_mentions_csvw(Some(v))),
        Value::Object(map) => map.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("csvw")
                || v.as_str()
                    .is_some_and(|s| s.to_ascii_lowercase().contains("csvw"))
        }),
        _ => false,
    }
}

fn format_context(val: Option<&Value>) -> String {
    let Some(val) = val else {
        return String::new();
    };
    match val {
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(|v| match v {
                Value::String(s) => Some(s.clone()),
                Value::Object(m) => m
                    .get("@language")
                    .and_then(Value::as_str)
                    .map(|l| format!("@language={l}")),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(m) => m
            .get("@base")
            .or_else(|| m.get("@vocab"))
            .and_then(Value::as_str)
            .unwrap_or("inline @context")
            .to_owned(),
        _ => String::new(),
    }
}

fn extract_csvw_title(val: &Value) -> String {
    for key in ["dc:title", "dcterms:title", "title"] {
        if let Some(v) = val.get(key) {
            let s = lang_map_text(v);
            if !s.is_empty() {
                return s;
            }
        }
    }
    String::new()
}

fn extract_description(val: &Value) -> String {
    for key in [
        "dc:description",
        "dcterms:description",
        "description",
        "rdfs:comment",
    ] {
        if let Some(v) = val.get(key) {
            let s = lang_map_text(v);
            if !s.is_empty() {
                return s;
            }
        }
    }
    String::new()
}

fn format_null_value(val: Option<&Value>) -> String {
    let Some(val) = val else {
        return String::new();
    };
    if val.is_null() {
        return String::new();
    }
    repr(val)
}

fn format_datatype(val: &Value) -> String {
    match val {
        Value::Null => String::new(),
        Value::String(s) => s.trim().to_owned(),
        Value::Object(_) => {
            let base = first_nonempty(&[str_at(val, &["base"]), str_at(val, &["@id"]), "string"]);
            let mut constraints = Vec::new();
            for key in [
                "format",
                "minimum",
                "maximum",
                "minInclusive",
                "maxInclusive",
                "minLength",
                "maxLength",
                "length",
            ] {
                if let Some(v) = val.get(key)
                    && !v.is_null()
                {
                    constraints.push(format!("{key}: {}", repr(v)));
                }
            }
            if constraints.is_empty() {
                base.to_owned()
            } else {
                format!("{base} ({})", constraints.join(", "))
            }
        }
        _ => repr(val),
    }
}

fn format_dialect_summary(dialect: Option<&Value>) -> String {
    let Some(d) = dialect else {
        return String::new();
    };
    let mut parts = Vec::new();
    for (k, v) in entries(d) {
        if matches!(
            k,
            "delimiter"
                | "encoding"
                | "header"
                | "headerRowCount"
                | "quoteChar"
                | "lineTerminators"
                | "skipRows"
                | "commentPrefix"
                | "trim"
        ) {
            let val_s = match v {
                Value::String(s) if s == "\t" => "\\t".into(),
                Value::String(s) if s == "\n" => "\\n".into(),
                Value::String(s) if s == "\r\n" => "\\r\\n".into(),
                _ => repr(v),
            };
            parts.push(format!("{k}={val_s}"));
        }
    }
    parts.join(", ")
}

fn string_or_list(val: &Value) -> Vec<String> {
    match val {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                Vec::new()
            } else {
                vec![t.to_owned()]
            }
        }
        Value::Array(arr) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect(),
        _ => Vec::new(),
    }
}

fn audit_uri(findings: &mut Vec<AuditFinding>, uri: &str, subject: &str) {
    if !uri.is_empty() && is_unsafe_uri_scheme(uri) {
        push_finding(
            findings,
            Severity::High,
            "Unsafe URI",
            subject,
            format!("Disallowed URI scheme in '{subject}'"),
        );
    }
}
