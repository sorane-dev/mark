// SPDX-License-Identifier: MIT OR Apache-2.0

use serde::Deserialize;
use serde_json::Value;

use crate::fence::attribute;
use crate::inline::escape;
use crate::metadata::parse_yaml;

type Rendered = Result<String, String>;

pub(crate) fn dbml_table(source: &str, selected: &str) -> Rendered {
    let schema = dbml_rs::parse_dbml_unchecked(source).map_err(|error| error.to_string())?;
    let table = schema
        .tables()
        .into_iter()
        .find(|table| {
            let name = &table.ident.name.to_string;
            let full = table
                .ident
                .schema
                .as_ref()
                .map(|schema| format!("{}.{}", schema.to_string, name));
            selected == name || full.as_deref() == Some(selected)
        })
        .ok_or_else(|| format!("DBML table {selected} was not found"))?;
    let rows = table.cols.iter().map(|column| {
        let settings = column
            .settings
            .as_ref()
            .map(|settings| {
                source
                    .get(settings.span_range.start..settings.span_range.end)
                    .unwrap_or_default()
                    .to_owned()
            })
            .unwrap_or_default();
        vec![
            column.name.to_string.clone(),
            column.r#type.raw.clone(),
            settings,
        ]
    });
    Ok(self::table(selected, &["Column", "Type", "Settings"], rows))
}

pub(crate) fn supports(language: &str) -> bool {
    catalog_title(language).is_some()
        || matches!(
            language,
            "openapi"
                | "json-schema"
                | "gherkin"
                | "decision-table"
                | "dmn"
                | "traceability"
                | "sql-ddl"
        )
}

pub(crate) fn render(language: &str, source: &str, attrs: &str) -> Rendered {
    match language {
        "openapi" => openapi(source, attribute(attrs, "operation").as_deref()),
        "json-schema" => json_schema(source),
        "gherkin" => gherkin(source, attribute(attrs, "tag").as_deref()),
        "decision-table" => decision_table(source),
        "dmn" => dmn(source, attribute(attrs, "decision").as_deref()),
        "traceability" => traceability(source),
        "sql-ddl" => sql_ddl(source, attrs),
        _ => catalog(
            source,
            catalog_title(language).expect("supported specification"),
        ),
    }
}

pub(crate) fn value(source: &str) -> Result<Value, String> {
    if source.trim_start().starts_with('{') {
        serde_json::from_str(source).map_err(|error| error.to_string())
    } else {
        parse_yaml(source).map_err(|error| error.to_string())
    }
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn repr(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        _ => value.to_string(),
    }
}

fn entries(value: &Value) -> impl Iterator<Item = (&str, &Value)> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.as_str(), value))
}

fn items(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

pub(crate) fn table(
    caption: &str,
    headers: &[&str],
    rows: impl IntoIterator<Item = Vec<String>>,
) -> String {
    let mut out = format!(
        "<table class=\"sorane-spec\"><caption>{}</caption><thead><tr>",
        escape(caption)
    );
    for header in headers {
        out.push_str(&format!("<th scope=\"col\">{}</th>", escape(header)));
    }
    out.push_str("</tr></thead><tbody>\n");
    for row in rows {
        out.push_str("<tr>");
        for cell in row {
            out.push_str(&format!("<td>{}</td>", escape(&cell)));
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody></table>\n");
    out
}

fn openapi(source: &str, selected: Option<&str>) -> Rendered {
    let root = value(source)?;
    if !text(&root["openapi"]).starts_with("3.") || !root["paths"].is_object() {
        return Err("expected an OpenAPI 3 document with paths".into());
    }
    let mut rows = Vec::new();
    let mut details = String::new();
    for (path, methods) in entries(&root["paths"]) {
        for (method, operation) in entries(methods) {
            if !matches!(
                method,
                "get" | "put" | "post" | "delete" | "options" | "head" | "patch" | "trace"
            ) {
                continue;
            }
            let id = text(&operation["operationId"]);
            if selected.is_some_and(|selected| selected != id) {
                continue;
            }
            rows.push(vec![
                method.to_ascii_uppercase(),
                path.into(),
                id.into(),
                repr(&operation["summary"]),
            ]);
            if selected.is_some() {
                let parameters =
                    items(&methods["parameters"]).chain(items(&operation["parameters"]));
                details.push_str(&table(
                    "Parameters",
                    &["Name", "In", "Required", "Type or reference"],
                    parameters.map(|param| {
                        vec![
                            repr(&param["name"]),
                            repr(&param["in"]),
                            repr(&param["required"]),
                            schema_type(&param["schema"], &root).or_ref(param),
                        ]
                    }),
                ));
                details.push_str(&table(
                    "Responses",
                    &["Status", "Description", "Reference"],
                    entries(&operation["responses"]).map(|(status, response)| {
                        vec![
                            status.into(),
                            repr(&response["description"]),
                            repr(&response["$ref"]),
                        ]
                    }),
                ));
                let security = operation.get("security").unwrap_or(&root["security"]);
                details.push_str(&table(
                    "Request",
                    &["Body", "Security"],
                    [vec![repr(&operation["requestBody"]), repr(security)]],
                ));
            }
        }
    }
    if rows.is_empty() {
        return Err(if selected.is_some() {
            "operation was not found"
        } else {
            "no HTTP operations"
        }
        .into());
    }
    let caption = text(&root["info"]["title"]);
    let mut out = table(
        if caption.is_empty() {
            "OpenAPI"
        } else {
            caption
        },
        &["Method", "Path", "Operation", "Summary"],
        rows,
    );
    out.push_str(&details);
    Ok(out)
}

trait ReferenceLabel {
    fn or_ref(self, object: &Value) -> String;
}

impl ReferenceLabel for String {
    fn or_ref(self, object: &Value) -> String {
        if self.is_empty() {
            repr(&object["$ref"])
        } else {
            self
        }
    }
}

fn schema_type(schema: &Value, root: &Value) -> String {
    let reference = text(&schema["$ref"]);
    if let Some(target) = reference
        .strip_prefix('#')
        .and_then(|path| root.pointer(path))
    {
        let kind = repr(&target["type"]);
        if !kind.is_empty() {
            return format!("{kind} ({reference})");
        }
    }
    if !reference.is_empty() {
        return reference.into();
    }
    repr(&schema["type"])
}

fn json_schema(source: &str) -> Rendered {
    let root = value(source)?;
    let properties = root["properties"]
        .as_object()
        .ok_or("expected a schema with properties")?;
    let rows = properties.iter().map(|(name, property)| {
        let required = items(&root["required"]).any(|field| field.as_str() == Some(name));
        vec![
            name.clone(),
            schema_type(property, &root),
            if required { "yes" } else { "" }.into(),
            repr(&property["enum"]),
            repr(&property["description"]),
        ]
    });
    let caption = text(&root["title"]);
    Ok(table(
        if caption.is_empty() {
            "JSON Schema"
        } else {
            caption
        },
        &["Property", "Type", "Required", "Enum", "Description"],
        rows,
    ))
}

#[derive(Deserialize)]
struct Decisions {
    #[serde(default)]
    title: String,
    #[serde(default)]
    hit_policy: String,
    inputs: Vec<String>,
    outputs: Vec<String>,
    rules: Vec<DecisionRule>,
}

#[derive(Deserialize)]
struct DecisionRule {
    when: Vec<Value>,
    then: Vec<Value>,
}

fn decision_table(source: &str) -> Rendered {
    let decision: Decisions = parse_yaml(source).map_err(|error| error.to_string())?;
    let headers = decision
        .inputs
        .iter()
        .chain(&decision.outputs)
        .map(String::as_str)
        .collect::<Vec<_>>();
    let rows = decision
        .rules
        .iter()
        .map(|rule| {
            if rule.when.len() != decision.inputs.len() || rule.then.len() != decision.outputs.len()
            {
                return Err("a rule width does not match its input and output columns");
            }
            Ok(rule.when.iter().chain(&rule.then).map(repr).collect())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if decision.inputs.is_empty() || decision.outputs.is_empty() || rows.is_empty() {
        return Err("expected inputs, outputs and at least one rule".into());
    }
    let title = if decision.title.is_empty() {
        "Decision table"
    } else {
        &decision.title
    };
    let title = caption(title, &decision.hit_policy);
    Ok(table(&title, &headers, rows))
}

fn caption(title: &str, policy: &str) -> String {
    if policy.is_empty() {
        title.into()
    } else {
        format!("{title} · {policy}")
    }
}

fn dmn(source: &str, selected: Option<&str>) -> Rendered {
    let xml = roxmltree::Document::parse(source).map_err(|error| error.to_string())?;
    let root = xml.root_element();
    let ns = root
        .tag_name()
        .namespace()
        .ok_or("expected a DMN namespace")?;
    if root.tag_name().name() != "definitions" || !ns.contains("/DMN/") {
        return Err("expected DMN definitions".into());
    }
    let mut html = String::new();
    for decision in root
        .children()
        .filter(|node| node.has_tag_name((ns, "decision")))
    {
        if selected.is_some_and(|id| decision.attribute("id") != Some(id)) {
            continue;
        }
        let Some(body) = decision
            .children()
            .find(|node| node.has_tag_name((ns, "decisionTable")))
        else {
            continue;
        };
        let headers = body
            .children()
            .filter_map(|column| match column.tag_name().name() {
                "input" | "output" if column.tag_name().namespace() == Some(ns) => Some(
                    column
                        .attribute("label")
                        .or_else(|| column.attribute("name"))
                        .or_else(|| {
                            column
                                .descendants()
                                .find(|node| node.has_tag_name((ns, "text")))
                                .and_then(|node| node.text())
                        })
                        .unwrap_or(column.tag_name().name()),
                ),
                _ => None,
            })
            .collect::<Vec<_>>();
        let rows = body
            .children()
            .filter(|node| node.has_tag_name((ns, "rule")))
            .map(|rule| {
                rule.children()
                    .filter(|entry| {
                        entry.has_tag_name((ns, "inputEntry"))
                            || entry.has_tag_name((ns, "outputEntry"))
                    })
                    .map(|entry| {
                        entry
                            .children()
                            .find(|node| node.has_tag_name((ns, "text")))
                            .and_then(|node| node.text())
                            .unwrap_or_default()
                            .to_owned()
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        if headers.is_empty() || rows.iter().any(|row| row.len() != headers.len()) {
            return Err("DMN rule width does not match the columns".into());
        }
        let label = decision
            .attribute("name")
            .or_else(|| decision.attribute("id"))
            .unwrap_or("DMN");
        html.push_str(&table(
            &caption(label, body.attribute("hitPolicy").unwrap_or("UNIQUE")),
            &headers,
            rows,
        ));
    }
    if html.is_empty() {
        Err("decision table was not found".into())
    } else {
        Ok(html)
    }
}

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
}

fn traceability(source: &str) -> Rendered {
    let trace: Traceability = parse_yaml(source).map_err(|error| error.to_string())?;
    if trace.requirements.is_empty() {
        return Err("expected at least one requirement".into());
    }
    let rows = trace.requirements.into_iter().map(|requirement| {
        vec![
            requirement.id,
            requirement.title,
            requirement.decisions.join(", "),
            requirement.tests.join(", "),
        ]
    });
    let title = if trace.title.is_empty() {
        "Traceability"
    } else {
        &trace.title
    };
    Ok(table(
        title,
        &["ID", "Requirement", "Decisions", "Tests"],
        rows,
    ))
}

fn gherkin(source: &str, tag: Option<&str>) -> Rendered {
    let feature =
        gherkin::Feature::parse(source, Default::default()).map_err(|error| error.to_string())?;
    let tag = tag.map(|tag| tag.trim_start_matches('@'));
    let select = |tags: &[String]| tag.is_none_or(|tag| tags.iter().any(|value| value == tag));
    let mut rows = Vec::new();
    for (rule, scenarios) in std::iter::once((None, &feature.scenarios)).chain(
        feature
            .rules
            .iter()
            .map(|rule| (Some(rule), &rule.scenarios)),
    ) {
        for scenario in scenarios {
            if !select(&feature.tags)
                && !rule.is_some_and(|rule| select(&rule.tags))
                && !select(&scenario.tags)
                && !scenario
                    .examples
                    .iter()
                    .any(|examples| select(&examples.tags))
            {
                continue;
            }
            let label = rule.map_or("", |rule| rule.name.as_str());
            let backgrounds = feature
                .background
                .iter()
                .chain(rule.and_then(|rule| rule.background.as_ref()));
            let steps = backgrounds
                .flat_map(|body| body.steps.iter())
                .chain(&scenario.steps);
            for step in steps {
                let mut content = step.to_string();
                if let Some(docstring) = &step.docstring {
                    content.push_str(&format!(" · {docstring}"));
                }
                if let Some(data) = &step.table {
                    append_gherkin_table(&mut content, data);
                }
                rows.push(vec![label.into(), scenario.name.clone(), content]);
            }
            for example in &scenario.examples {
                if let Some(table) = &example.table {
                    let mut content = example
                        .name
                        .as_deref()
                        .unwrap_or(&example.keyword)
                        .to_owned();
                    append_gherkin_table(&mut content, table);
                    rows.push(vec![label.into(), scenario.name.clone(), content]);
                }
            }
        }
    }
    if rows.is_empty() {
        return Err("no scenarios matched".into());
    }
    Ok(table(
        &feature.name,
        &["Rule", "Scenario", "Step or example"],
        rows,
    ))
}

fn append_gherkin_table(output: &mut String, table: &gherkin::Table) {
    for row in &table.rows {
        output.push_str(" · ");
        output.push_str(&row.join(" | "));
    }
}

fn sql_ddl(source: &str, attrs: &str) -> Rendered {
    use sqlparser::{
        ast::Statement,
        dialect::{Dialect, PostgreSqlDialect, SQLiteDialect},
        parser::Parser,
    };
    let dialect: &dyn Dialect = match attribute(attrs, "dialect").as_deref() {
        None | Some("postgres" | "postgresql") => &PostgreSqlDialect {},
        Some("sqlite") => &SQLiteDialect {},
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
    for statement in statements {
        match statement {
            Statement::CreateTable(def) if matches(&def.name.to_string()) => {
                output.push_str(&table(
                    &def.name.to_string(),
                    &["Column", "Type", "Options"],
                    def.columns.iter().map(|column| {
                        let options = column
                            .options
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join(" ");
                        vec![
                            column.name.to_string(),
                            column.data_type.to_string(),
                            options,
                        ]
                    }),
                ));
                if !def.constraints.is_empty() {
                    output.push_str(&table(
                        "Table constraints",
                        &["Constraint"],
                        def.constraints
                            .iter()
                            .map(|constraint| vec![constraint.to_string()]),
                    ));
                }
            }
            Statement::CreateIndex(index) if matches(&index.table_name.to_string()) => {
                output.push_str(&table(
                    "Index",
                    &["Table", "Definition"],
                    [vec![index.table_name.to_string(), index.to_string()]],
                ));
            }
            Statement::CreateTable(_) | Statement::CreateIndex(_) => continue,
            _ => return Err("only CREATE TABLE and CREATE INDEX are displayed".into()),
        }
    }
    if output.is_empty() {
        Err("no matching table or index".into())
    } else {
        Ok(output)
    }
}

fn catalog_title(language: &str) -> Option<&'static str> {
    Some(match language {
        "ui-spec" | "screen-spec" => "Screen specification",
        "rev-history" | "revision-history" => "Revision history",
        "raci" => "Responsibility matrix",
        "slo" | "sla" => "Service objectives",
        "stride" | "threat-model" => "Threat model",
        "adr" => "Architecture decision",
        "roadmap" | "gantt" => "Roadmap",
        "incident" | "postmortem" => "Incident report",
        "api" | "http" => "API specification",
        "arch" => "Architecture",
        "state-table" => "State transitions",
        "asyncapi" => "AsyncAPI",
        "test-vectors" => "Test vectors",
        "finding" | "vuln" => "Finding",
        "fw-rule" | "network-matrix" => "Network requirements",
        "iam-matrix" => "Access requirements",
        "terms" | "glossary" => "Terms",
        "references" | "normative-refs" => "References",
        "itu-header" => "ITU document information",
        "iana" => "IANA considerations",
        "conformance" | "ics" | "pics" => "Conformance",
        _ => return None,
    })
}

fn catalog(source: &str, caption: &str) -> Rendered {
    let data = value(source)?;
    let object = data.as_object().ok_or("expected a specification mapping")?;
    if object.is_empty() {
        return Err("expected at least one specification field".into());
    }
    let caption = data["title"].as_str().unwrap_or(caption);
    let mut summaries = Vec::new();
    let mut tables = String::new();
    for (name, field) in object {
        if name == "title" {
            continue;
        }
        if let Some(rows) = field
            .as_array()
            .filter(|rows| !rows.is_empty() && rows.iter().all(Value::is_object))
        {
            let mut headers = Vec::new();
            for row in rows {
                for key in row.as_object().expect("object row").keys() {
                    if !headers.contains(&key.as_str()) {
                        headers.push(key.as_str());
                    }
                }
            }
            if headers.is_empty() {
                continue;
            }
            if headers.len() * rows.len() > 1_000 {
                return Err(format!("too many table cells in {name}"));
            }
            let caption = format!("{caption} · {name}");
            tables.push_str(&table(
                &caption,
                &headers,
                rows.iter()
                    .map(|row| headers.iter().map(|key| repr(&row[key])).collect()),
            ));
        } else {
            summaries.push(vec![name.clone(), repr(field)]);
        }
    }
    let mut html = if summaries.is_empty() && !tables.is_empty() {
        String::new()
    } else {
        table(caption, &["Field", "Value"], summaries)
    };
    html.push_str(&tables);
    Ok(html)
}
