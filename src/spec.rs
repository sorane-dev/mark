// SPDX-License-Identifier: MIT OR Apache-2.0

use std::borrow::Cow;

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
        let methods = local_target(methods, &root).unwrap_or(methods);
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
                details.push_str(&table(
                    "Parameters",
                    &["Name", "In", "Required", "Type", "Reference"],
                    parameters(methods, operation, &root),
                ));
                let mut responses = Vec::new();
                for (status, response) in entries(&operation["responses"]) {
                    let target = local_target(response, &root).unwrap_or(response);
                    for (media, schema) in media_types(target, &root) {
                        responses.push(vec![
                            status.into(),
                            repr(&target["description"]),
                            media,
                            schema,
                            repr(&response["$ref"]),
                        ]);
                    }
                }
                details.push_str(&table(
                    "Responses",
                    &["Status", "Description", "Media type", "Schema", "Reference"],
                    responses,
                ));
                let body = &operation["requestBody"];
                let target = local_target(body, &root).unwrap_or(body);
                let security = operation.get("security").unwrap_or(&root["security"]);
                details.push_str(&table(
                    "Request",
                    &[
                        "Description",
                        "Required",
                        "Media type",
                        "Schema",
                        "Reference",
                        "Security",
                    ],
                    media_types(target, &root).map(|(media, schema)| {
                        vec![
                            repr(&target["description"]),
                            repr(&target["required"]),
                            media,
                            schema,
                            repr(&body["$ref"]),
                            repr(security),
                        ]
                    }),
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

fn parameters(methods: &Value, operation: &Value, root: &Value) -> Vec<Vec<String>> {
    let mut rows = Vec::<Vec<String>>::new();
    for param in items(&methods["parameters"]).chain(items(&operation["parameters"])) {
        let target = local_target(param, root).unwrap_or(param);
        let row = vec![
            repr(&target["name"]),
            repr(&target["in"]),
            repr(&target["required"]),
            schema_type(&target["schema"], root),
            repr(&param["$ref"]),
        ];
        if !row[0].is_empty()
            && !row[1].is_empty()
            && let Some(previous) = rows.iter_mut().find(|previous| previous[..2] == row[..2])
        {
            *previous = row;
        } else {
            rows.push(row);
        }
    }
    rows
}

fn media_types<'a>(
    object: &'a Value,
    root: &'a Value,
) -> impl Iterator<Item = (String, String)> + 'a {
    let content = &object["content"];
    let placeholder = content.as_object().is_none_or(|object| object.is_empty());
    entries(content)
        .map(|(media, value)| (media.into(), schema_type(&value["schema"], root)))
        .chain(placeholder.then(|| (String::new(), String::new())))
}

fn local_target<'a>(mut current: &'a Value, root: &'a Value) -> Option<&'a Value> {
    let mut visited = Vec::new();
    while let Some(reference) = current.get("$ref") {
        let reference = reference.as_str()?;
        if visited.len() == 16 || visited.contains(&reference) {
            return None;
        }
        visited.push(reference);
        let pointer = decode_fragment(reference.strip_prefix('#')?)?;
        current = root.pointer(&pointer)?;
    }
    Some(current)
}

fn decode_fragment(fragment: &str) -> Option<Cow<'_, str>> {
    if !fragment.contains('%') {
        return Some(Cow::Borrowed(fragment));
    }
    let mut output = Vec::with_capacity(fragment.len());
    let mut input = fragment.bytes();
    while let Some(byte) = input.next() {
        let byte = if byte == b'%' {
            let high = char::from(input.next()?).to_digit(16)?;
            let low = char::from(input.next()?).to_digit(16)?;
            (high * 16 + low) as u8
        } else {
            byte
        };
        output.push(byte);
    }
    String::from_utf8(output).ok().map(Cow::Owned)
}

fn schema_type(schema: &Value, root: &Value) -> String {
    let reference = text(&schema["$ref"]);
    if reference.is_empty() {
        return repr(&schema["type"]);
    }
    if let Some(target) = local_target(schema, root) {
        let kind = repr(schema.get("type").unwrap_or(&target["type"]));
        if !kind.is_empty() {
            return format!("{kind} ({reference})");
        }
    }
    reference.into()
}

fn json_schema(source: &str) -> Rendered {
    let root = value(source)?;
    let schema = local_target(&root, &root).unwrap_or(&root);
    let properties = schema["properties"]
        .as_object()
        .ok_or("expected a schema with properties")?;
    let rows = properties.iter().map(|(name, property)| {
        let required = items(&schema["required"]).any(|field| field.as_str() == Some(name));
        let target = local_target(property, &root).unwrap_or(property);
        vec![
            name.clone(),
            schema_type(property, &root),
            if required { "yes" } else { "" }.into(),
            repr(property.get("enum").unwrap_or(&target["enum"])),
            repr(
                property
                    .get("description")
                    .unwrap_or(&target["description"]),
            ),
        ]
    });
    let caption = text(root.get("title").unwrap_or(&schema["title"]));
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
