// SPDX-License-Identifier: MIT OR Apache-2.0

use serde::Deserialize;

use crate::disclosure::{Cell, Entry, Layout, Section};
use crate::fence::nonempty_attr;
#[cfg(feature = "spec-sql")]
use crate::fence::{attribute, table};
use crate::metadata::parse_yaml;

use super::{MAX_SPEC_ROWS, Rendered, SpecLayout, detect_source_lang};
#[cfg(feature = "spec-sql")]
use super::{join_nonempty, push_section};

mod check;
pub use check::{ReferenceCheck, ReferenceStatus, RequirementCheck, check_traceability};

#[derive(Deserialize, serde::Serialize)]
pub(super) struct Traceability {
    #[serde(default)]
    pub(super) title: String,
    pub(super) requirements: Vec<Requirement>,
}

#[derive(Deserialize, serde::Serialize)]
pub(super) struct Requirement {
    pub(super) id: String,
    pub(super) title: String,
    #[serde(default)]
    pub(super) decisions: Vec<String>,
    #[serde(default)]
    pub(super) tests: Vec<String>,
    #[serde(default)]
    pub(super) status: String,
    #[serde(default)]
    pub(super) owner: String,
    #[serde(default)]
    pub(super) notes: String,
}

pub(super) fn summarize_plain_text(source: &str) -> Option<String> {
    use std::fmt::Write as _;

    let trace = read_requirements(source).ok()?;
    let title = if trace.title.trim().is_empty() {
        "Traceability"
    } else {
        trace.title.trim()
    };
    let mut out = format!(
        "[Traceability] {title} ({} requirements)",
        trace.requirements.len()
    );
    for req in trace.requirements.iter().take(40) {
        let _ = write!(
            out,
            "\n・ {} ({}): {} [decisions: {}, tests: {}]",
            req.id,
            if req.status.trim().is_empty() {
                "unspecified"
            } else {
                req.status.trim()
            },
            crate::util::truncate_single_line(&req.title, 100),
            req.decisions.len(),
            req.tests.len()
        );
    }
    Some(out)
}

pub(super) fn extract(source: &str) -> crate::analysis::spec_extract::SpecBlockExtraction {
    match read_requirements(source) {
        Ok(trace) => {
            let title = (!trace.title.trim().is_empty()).then(|| trace.title.clone());
            let entities = trace
                .requirements
                .iter()
                .map(|req| {
                    let mut references = Vec::with_capacity(req.decisions.len() + req.tests.len());
                    references.extend(req.decisions.iter().cloned());
                    references.extend(req.tests.iter().cloned());
                    crate::analysis::spec_extract::ExtractedEntity {
                        kind: "requirement".into(),
                        id: req.id.clone(),
                        anchor: Some(crate::analysis::spec_extract::entity_anchor_id(
                            "requirement",
                            &req.id,
                        )),
                        label: (!req.title.trim().is_empty()).then(|| req.title.clone()),
                        references,
                    }
                })
                .collect();
            let data = serde_json::to_value(&trace).unwrap_or(serde_json::Value::Null);
            crate::analysis::spec_extract::SpecBlockExtraction::ok(
                title,
                entities,
                Vec::new(),
                data,
            )
        }
        Err(err) => crate::analysis::spec_extract::SpecBlockExtraction::from_error(err),
    }
}

pub(super) fn traceability(source: &str, attrs: &str) -> Rendered {
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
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
    let src_lang = if spec_layout.layout == Layout::Source || spec_layout.include_source {
        detect_source_lang(source)
    } else {
        ""
    };
    let view = spec_layout.view(title, source, src_lang, src_lang);
    view.render_with_table(
        |html| {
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
            let rows = filtered.iter().map(|requirement| {
                let mut row = vec![
                    requirement.id.clone(),
                    requirement.title.clone(),
                    requirement.decisions.join(", "),
                    requirement.tests.join(", "),
                ];
                if has_status {
                    row.push(requirement.status.clone());
                }
                if has_owner {
                    row.push(requirement.owner.clone());
                }
                if has_notes {
                    row.push(requirement.notes.clone());
                }
                row
            });
            let row_ids: Vec<Option<String>> = filtered
                .iter()
                .map(|req| {
                    (!req.id.trim().is_empty()).then(|| {
                        crate::analysis::spec_extract::entity_anchor_id("requirement", &req.id)
                    })
                })
                .collect();
            *html = super::table_with_ids(title, &headers, rows, None, &row_ids);
            Ok(())
        },
        || {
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
            let filter_str = status_filter.as_deref().unwrap_or_default();
            let overview = [
                ("Requirements", total_str.as_str()),
                ("With decisions", dec_cov.as_str()),
                ("With tests", test_cov.as_str()),
                ("Filter", filter_str),
            ];
            let entry_ids: Vec<Option<String>> = filtered
                .iter()
                .map(|req| {
                    (!req.id.trim().is_empty()).then(|| {
                        crate::analysis::spec_extract::entity_anchor_id("requirement", &req.id)
                    })
                })
                .collect();
            let entries = filtered
                .iter()
                .map(|req| {
                    let name = if req.title.trim().is_empty() {
                        req.id.clone()
                    } else {
                        format!("{} — {}", req.id, req.title)
                    };
                    Entry {
                        name,
                        cells: vec![
                            Cell::Text(req.title.clone()),
                            Cell::Text(req.status.clone()),
                            Cell::Text(req.owner.clone()),
                            Cell::Text(req.decisions.join(", ")),
                            Cell::Text(req.tests.join(", ")),
                            Cell::Text(req.notes.clone()),
                        ],
                    }
                })
                .collect();
            let sections = [Section::new(
                "Requirements",
                &[
                    "Requirement",
                    "Title",
                    "Status",
                    "Owner",
                    "Decisions",
                    "Tests",
                    "Notes",
                ],
                entries,
            )
            .with_entry_ids(entry_ids)];
            Ok(view.render_tree(&overview, &sections))
        },
    )
}

pub(super) fn read_requirements(source: &str) -> Result<Traceability, String> {
    let trace: Traceability = parse_yaml(source).map_err(|error| error.to_string())?;
    if trace.requirements.is_empty() {
        return Err("expected at least one requirement".into());
    }
    if trace.requirements.len() > MAX_SPEC_ROWS {
        return Err("traceability matrix exceeds 1024 requirements".into());
    }
    Ok(trace)
}

#[cfg(feature = "spec-sql")]
pub(super) fn sql_ddl(source: &str, attrs: &str) -> Rendered {
    use sqlparser::{
        ast::Statement,
        dialect::{Dialect, PostgreSqlDialect, SQLiteDialect},
        parser::Parser,
    };
    let spec_layout = SpecLayout::parse(attrs, Layout::Table, false)?;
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
                match spec_layout.layout {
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
                match spec_layout.layout {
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
    let view = spec_layout.view(title, source, "sql", "sql");
    view.render_with_table(
        |html| {
            *html = output;
            Ok(())
        },
        || {
            let tables_count = table_entries.len().to_string();
            let indexes_count = index_entries.len().to_string();
            let overview = [
                ("Dialect", dialect_label),
                ("Tables", tables_count.as_str()),
                ("Indexes", indexes_count.as_str()),
            ];
            let mut sections = Vec::new();
            push_section(
                &mut sections,
                "Tables",
                &["Table", "Columns", "Constraints"],
                table_entries,
            );
            push_section(
                &mut sections,
                "Indexes",
                &["Index", "Table", "Definition"],
                index_entries,
            );
            Ok(view.render_tree(&overview, &sections))
        },
    )
}
