// SPDX-License-Identifier: MIT OR Apache-2.0

use serde::Deserialize;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
    parse_layout, render_source_only, render_tree, source_label_for_lang,
};
use crate::fence::{attribute, nonempty_attr, table};
use crate::metadata::parse_yaml;

use super::{MAX_SPEC_ROWS, Rendered, detect_source_lang, join_nonempty};

mod check;
pub use check::{ReferenceCheck, ReferenceStatus, RequirementCheck, check_traceability};

#[derive(Deserialize)]
struct Traceability {
    #[serde(default)]
    title: String,
    requirements: Vec<Requirement>,
}

#[derive(Deserialize)]
struct Requirement {
    id: String,
    title: String,
    #[serde(default)]
    decisions: Vec<String>,
    #[serde(default)]
    tests: Vec<String>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    owner: String,
    #[serde(default)]
    notes: String,
}

pub(super) fn traceability(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let title_attr = nonempty_attr(attrs, "title");
    let status_filter = nonempty_attr(attrs, "status");
    let status_want = status_filter.as_deref().map(str::trim);
    let trace = read_requirements(source)?;
    let filtered: Vec<Requirement> = trace
        .requirements
        .into_iter()
        .filter(|req| {
            status_want.is_none_or(|wanted| req.status.trim().eq_ignore_ascii_case(wanted))
        })
        .collect();
    if filtered.is_empty() {
        return Err("no matching requirements".into());
    }
    let title = title_attr.as_deref().unwrap_or_else(|| {
        if trace.title.is_empty() {
            "Traceability"
        } else {
            &trace.title
        }
    });
    let src_lang = if layout == Layout::Source || include_source {
        detect_source_lang(source)
    } else {
        ""
    };
    let config = RenderConfig {
        prefix: "spec",
        title,
        source,
        source_lang: src_lang,
        source_label: source_label_for_lang(src_lang),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut has_status = false;
            let mut has_owner = false;
            let mut has_notes = false;
            for req in &filtered {
                has_status |= !req.status.trim().is_empty();
                has_owner |= !req.owner.trim().is_empty();
                has_notes |= !req.notes.trim().is_empty();
                if has_status && has_owner && has_notes {
                    break;
                }
            }
            let mut headers = vec!["ID", "Requirement", "Decisions", "Tests"];
            if has_status {
                headers.push("Status");
            }
            if has_owner {
                headers.push("Owner");
            }
            if has_notes {
                headers.push("Notes");
            }
            let rows = filtered.into_iter().map(|requirement| {
                let mut row = vec![
                    requirement.id,
                    requirement.title,
                    requirement.decisions.join(", "),
                    requirement.tests.join(", "),
                ];
                if has_status {
                    row.push(requirement.status);
                }
                if has_owner {
                    row.push(requirement.owner);
                }
                if has_notes {
                    row.push(requirement.notes);
                }
                row
            });
            let mut html = table(title, &headers, rows);
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let total = filtered.len();
            let mut with_decisions = 0usize;
            let mut with_tests = 0usize;
            for req in &filtered {
                if !req.decisions.is_empty() {
                    with_decisions += 1;
                }
                if !req.tests.is_empty() {
                    with_tests += 1;
                }
            }
            let total_str = total.to_string();
            let dec_cov = format!("{with_decisions}/{total}");
            let test_cov = format!("{with_tests}/{total}");
            let filter_str = status_filter.unwrap_or_default();
            let overview = [
                ("Requirements", total_str.as_str()),
                ("With decisions", dec_cov.as_str()),
                ("With tests", test_cov.as_str()),
                ("Filter", filter_str.as_str()),
            ];
            let entries = filtered
                .into_iter()
                .map(|req| {
                    let name = if req.title.trim().is_empty() {
                        req.id.clone()
                    } else {
                        format!("{} — {}", req.id, req.title)
                    };
                    Entry {
                        name,
                        cells: vec![
                            Cell::Text(req.title),
                            Cell::Text(req.status),
                            Cell::Text(req.owner),
                            Cell::Text(req.decisions.join(", ")),
                            Cell::Text(req.tests.join(", ")),
                            Cell::Text(req.notes),
                        ],
                    }
                })
                .collect();
            let sections = [Section {
                title: "Requirements".into(),
                columns: vec![
                    "Requirement".into(),
                    "Title".into(),
                    "Status".into(),
                    "Owner".into(),
                    "Decisions".into(),
                    "Tests".into(),
                    "Notes".into(),
                ],
                entries,
            }];
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn read_requirements(source: &str) -> Result<Traceability, String> {
    let trace: Traceability = parse_yaml(source).map_err(|error| error.to_string())?;
    if trace.requirements.is_empty() {
        return Err("expected at least one requirement".into());
    }
    if trace.requirements.len() > MAX_SPEC_ROWS {
        return Err("traceability matrix exceeds 1024 requirements".into());
    }
    Ok(trace)
}

pub(super) fn sql_ddl(source: &str, attrs: &str) -> Rendered {
    use sqlparser::{
        ast::Statement,
        dialect::{Dialect, PostgreSqlDialect, SQLiteDialect},
        parser::Parser,
    };
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let (dialect, dialect_label): (&dyn Dialect, &str) =
        match attribute(attrs, "dialect").as_deref() {
            None | Some("postgres" | "postgresql") => (&PostgreSqlDialect {}, "PostgreSQL"),
            Some("sqlite") => (&SQLiteDialect {}, "SQLite"),
            Some(_) => return Err("choose PostgreSQL or SQLite".into()),
        };
    let statements = Parser::new(dialect)
        .with_recursion_limit(32)
        .try_with_sql(source)
        .and_then(|mut parser| parser.parse_statements())
        .map_err(|error| error.to_string())?;
    let selected = attribute(attrs, "table");
    let matches = |name: &str| selected.as_ref().is_none_or(|selected| selected == name);
    let mut output = String::new();
    let mut table_entries = Vec::new();
    let mut index_entries = Vec::new();
    let mut first_table_name = String::new();
    let mut table_count = 0usize;
    let mut index_count = 0usize;
    let mut total_rows = 0usize;
    for statement in statements {
        match statement {
            Statement::CreateTable(def) => {
                let table_name = def.name.to_string();
                if !matches(&table_name) {
                    continue;
                }
                total_rows += (def.columns.len() + def.constraints.len()).max(1);
                if total_rows > MAX_SPEC_ROWS {
                    return Err("SQL DDL preview exceeds 1024 entries".into());
                }
                if table_count == 0 && selected.is_some() {
                    first_table_name = table_name.clone();
                }
                table_count += 1;
                match layout {
                    Layout::Source => {}
                    Layout::Table => {
                        let col_rows = def.columns.iter().map(|column| {
                            let mut options = String::new();
                            for (idx, opt) in column.options.iter().enumerate() {
                                if idx > 0 {
                                    options.push(' ');
                                }
                                let _ =
                                    std::fmt::Write::write_fmt(&mut options, format_args!("{opt}"));
                            }
                            vec![
                                column.name.to_string(),
                                column.data_type.to_string(),
                                options,
                            ]
                        });
                        output.push_str(&table(
                            &table_name,
                            &["Column", "Type", "Options"],
                            col_rows,
                        ));
                        if !def.constraints.is_empty() {
                            output.push_str(&table(
                                "Table constraints",
                                &["Constraint"],
                                def.constraints.iter().map(|c| vec![c.to_string()]),
                            ));
                        }
                    }
                    Layout::Tree => {
                        let mut col_fields = Vec::with_capacity(def.columns.len());
                        for column in &def.columns {
                            let ty_raw = column.data_type.to_string();
                            let mut opts = String::new();
                            for (idx, opt) in column.options.iter().enumerate() {
                                if idx > 0 {
                                    opts.push(' ');
                                }
                                let _ =
                                    std::fmt::Write::write_fmt(&mut opts, format_args!("{opt}"));
                            }
                            let detail = join_nonempty(&[ty_raw.as_str(), opts.as_str()], " ");
                            let detail = if detail.is_empty() {
                                "(untyped)".to_owned()
                            } else {
                                detail
                            };
                            col_fields.push((column.name.to_string(), detail));
                        }
                        let constraint_fields = def
                            .constraints
                            .iter()
                            .enumerate()
                            .map(|(index, constraint)| {
                                (format!("Constraint {}", index + 1), constraint.to_string())
                            })
                            .collect();
                        table_entries.push(Entry {
                            name: table_name,
                            cells: vec![
                                Cell::Fields {
                                    values: col_fields,
                                    table_labels: false,
                                },
                                Cell::Fields {
                                    values: constraint_fields,
                                    table_labels: false,
                                },
                            ],
                        });
                    }
                }
            }
            Statement::CreateIndex(index) => {
                let table_name = index.table_name.to_string();
                if !matches(&table_name) {
                    continue;
                }
                total_rows += 1;
                index_count += 1;
                if total_rows > MAX_SPEC_ROWS {
                    return Err("SQL DDL preview exceeds 1024 entries".into());
                }
                match layout {
                    Layout::Source => {}
                    Layout::Table => {
                        let definition = index.to_string();
                        output.push_str(&table(
                            "Index",
                            &["Table", "Definition"],
                            [vec![table_name, definition]],
                        ));
                    }
                    Layout::Tree => {
                        let definition = index.to_string();
                        let index_name = index
                            .name
                            .as_ref()
                            .map(ToString::to_string)
                            .unwrap_or_else(|| {
                                format!("{table_name} index {}", index_entries.len() + 1)
                            });
                        index_entries.push(Entry {
                            name: index_name,
                            cells: vec![Cell::Text(table_name), Cell::Text(definition)],
                        });
                    }
                }
            }
            _ => return Err("only CREATE TABLE and CREATE INDEX are displayed".into()),
        }
    }
    if table_count == 0 && index_count == 0 {
        return Err("no matching table or index".into());
    }
    let title = if table_count == 1 && index_count == 0 && selected.is_some() {
        first_table_name.as_str()
    } else {
        "SQL DDL"
    };
    let config = RenderConfig {
        prefix: "spec",
        title,
        source,
        source_lang: "sql",
        source_label: source_label_for_lang("sql"),
        include_source,
    };
    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            if include_source {
                append_source_disclosure(&mut output, &config);
            }
            Ok(output)
        }
        Layout::Tree => {
            let tables_count = table_entries.len().to_string();
            let indexes_count = index_entries.len().to_string();
            let overview = [
                ("Dialect", dialect_label),
                ("Tables", tables_count.as_str()),
                ("Indexes", indexes_count.as_str()),
            ];
            let mut sections = Vec::new();
            if !table_entries.is_empty() {
                sections.push(Section {
                    title: "Tables".into(),
                    columns: vec!["Table".into(), "Columns".into(), "Constraints".into()],
                    entries: table_entries,
                });
            }
            if !index_entries.is_empty() {
                sections.push(Section {
                    title: "Indexes".into(),
                    columns: vec!["Index".into(), "Table".into(), "Definition".into()],
                    entries: index_entries,
                });
            }
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}
