// SPDX-License-Identifier: MIT OR Apache-2.0

use serde::Deserialize;

use crate::disclosure::{
    Cell, Entry, Layout, RenderConfig, Section, parse_include_source, parse_layout,
    source_label_for_lang,
};
use crate::metadata::parse_yaml;

use super::{
    MAX_SPEC_ROWS, Rendered, attribute, days_from_civil, format_utc_epoch, nonempty_attr,
    render_disclosure_view,
};

#[derive(Deserialize)]
struct CronDocument {
    #[serde(default)]
    timezone: Option<String>,
    #[serde(default)]
    jobs: Vec<CronJobSpec>,
}

#[derive(Deserialize)]
struct CronJobSpec {
    #[serde(default)]
    name: Option<String>,
    schedule: String,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default = "default_enabled")]
    enabled: bool,
}

fn default_enabled() -> bool {
    true
}

#[derive(Clone)]
struct ParsedCron {
    label: String,
    schedule: String,
    command: String,
    description: String,
    enabled: bool,
    matcher: Option<CronMatcher>,
}

#[derive(Clone)]
struct CronMatcher {
    seconds: Option<FieldSet>,
    minutes: FieldSet,
    hours: FieldSet,
    dom: FieldSet,
    months: FieldSet,
    dow: FieldSet,
}

#[derive(Clone)]
struct FieldSet {
    wildcard: bool,
    bits: [bool; 60],
}

impl FieldSet {
    fn contains(&self, val: usize) -> bool {
        self.bits.get(val).copied().unwrap_or(false)
    }

    fn values(&self, max: usize) -> Vec<usize> {
        (0..=max).filter(|&v| self.contains(v)).collect()
    }
}

pub(super) fn render(source: &str, attrs: &str) -> Rendered {
    let layout = parse_layout(attrs, Layout::Tree, false)?;
    let include_source = parse_include_source(attrs)?;
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Cron schedule".into());
    let has_seconds = match attribute(attrs, "seconds").as_deref() {
        None => false,
        Some("true") => true,
        Some("false") => false,
        Some(_) => return Err("expected seconds=true or false".into()),
    };
    let count = match attribute(attrs, "count") {
        Some(raw) => {
            let n: usize = raw
                .trim()
                .parse()
                .map_err(|_| format!("invalid count value {raw}"))?;
            if !(1..=10).contains(&n) {
                return Err("expected count between 1 and 10".into());
            }
            n
        }
        None => 5,
    };
    let from_epoch = match attribute(attrs, "from") {
        Some(raw) => Some(parse_from_timestamp(&raw)?),
        None => None,
    };

    let (timezone, env_vars, jobs, src_lang) = if looks_like_structured_cron(source) {
        parse_structured_cron(source, has_seconds)?
    } else {
        parse_crontab_text(source, has_seconds)?
    };

    if jobs.is_empty() {
        return Err("expected at least one cron job entry".into());
    }
    if jobs.len() > MAX_SPEC_ROWS {
        return Err("crontab exceeds 1024 entries".into());
    }

    let mut job_entries = Vec::with_capacity(jobs.len());
    let mut next_run_entries = Vec::new();

    for job in &jobs {
        let mut next_runs = String::new();
        if let Some(start) = from_epoch {
            if !job.enabled {
                next_runs = "Disabled".into();
            } else if let Some(ref matcher) = job.matcher {
                let runs = compute_next_runs(matcher, start, count);
                if runs.is_empty() {
                    next_runs = "No matching UTC occurrences within 4 years".into();
                } else {
                    next_runs = runs.join(", ");
                    for (idx, ts) in runs.iter().enumerate() {
                        if next_run_entries.len() >= MAX_SPEC_ROWS {
                            break;
                        }
                        next_run_entries.push(Entry {
                            name: format!("{} #{}", job.label, idx + 1),
                            cells: vec![Cell::Text(ts.clone())],
                        });
                    }
                }
            } else {
                next_runs = "Triggered at boot (@reboot)".into();
            }
        }

        let summary = if !job.enabled {
            format!("{} (disabled)", job.description)
        } else {
            job.description.clone()
        };

        let mut cells = vec![
            Cell::Text(job.schedule.clone()),
            Cell::Text(summary),
            Cell::Text(job.command.clone()),
        ];
        if from_epoch.is_some() {
            cells.push(Cell::Text(next_runs));
        }
        job_entries.push(Entry {
            name: job.label.clone(),
            cells,
        });
    }

    let mut columns = vec![
        "Job".into(),
        "Expression".into(),
        "Description".into(),
        "Command".into(),
    ];
    if from_epoch.is_some() {
        columns.push("Next runs (UTC)".into());
    }

    let mut sections = vec![Section {
        title: "Scheduled jobs".into(),
        columns,
        entries: job_entries,
    }];

    if !env_vars.is_empty() {
        sections.push(Section {
            title: "Environment".into(),
            columns: vec!["Variable".into(), "Value".into()],
            entries: env_vars
                .into_iter()
                .map(|(k, v)| Entry {
                    name: k,
                    cells: vec![Cell::Text(v)],
                })
                .collect(),
        });
    }

    if !next_run_entries.is_empty() {
        sections.push(Section {
            title: "Upcoming UTC runs".into(),
            columns: vec!["Occurrence".into(), "UTC timestamp".into()],
            entries: next_run_entries,
        });
    }

    let job_count = jobs.len().to_string();
    let tz = timezone.unwrap_or_else(|| "System / UTC".into());
    let anchor = from_epoch.map(format_utc_epoch).unwrap_or_default();

    let config = RenderConfig {
        prefix: "spec",
        title: &title,
        source,
        source_lang: src_lang,
        source_label: source_label_for_lang("cron"),
        include_source,
    };

    let overview = [
        ("Jobs", job_count.as_str()),
        ("Timezone", tz.as_str()),
        ("Anchor (UTC)", anchor.as_str()),
    ];

    Ok(render_disclosure_view(
        layout, &config, &overview, &sections,
    ))
}

fn looks_like_structured_cron(source: &str) -> bool {
    let trimmed = source.trim_start();
    if trimmed.starts_with('{') {
        return true;
    }
    source
        .lines()
        .any(|line| line.trim_start().starts_with("jobs:"))
}

type CronParsedTuple = (
    Option<String>,
    Vec<(String, String)>,
    Vec<ParsedCron>,
    &'static str,
);

fn parse_structured_cron(source: &str, has_seconds: bool) -> Result<CronParsedTuple, String> {
    let src_lang = if source.trim_start().starts_with('{') {
        "json"
    } else {
        "yaml"
    };
    let doc: CronDocument = parse_yaml(source).map_err(|error| error.to_string())?;
    let mut jobs = Vec::with_capacity(doc.jobs.len());
    for (idx, item) in doc.jobs.into_iter().enumerate() {
        let label = item
            .name
            .map(|n| n.trim().to_owned())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Job #{}", idx + 1));
        let (canonical, matcher, auto_desc) =
            parse_schedule_expression(item.schedule.trim(), has_seconds, true)?;
        let description = item
            .description
            .map(|d| d.trim().to_owned())
            .filter(|d| !d.is_empty())
            .unwrap_or(auto_desc);
        jobs.push(ParsedCron {
            label,
            schedule: canonical,
            command: item.command.unwrap_or_default().trim().to_owned(),
            description,
            enabled: item.enabled,
            matcher,
        });
    }
    Ok((doc.timezone, Vec::new(), jobs, src_lang))
}

fn parse_crontab_text(source: &str, has_seconds: bool) -> Result<CronParsedTuple, String> {
    let mut env_vars = Vec::new();
    let mut timezone = None;
    let mut jobs = Vec::new();

    for raw in source.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with('@')
            && !line.starts_with('*')
            && let Some((key, val)) = line.split_once('=')
            && !key.trim().is_empty()
            && key
                .trim()
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            && !key
                .trim()
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_digit())
        {
            let k = key.trim().to_owned();
            let v = unquote_env(val.trim());
            if k == "CRON_TZ" || k == "TZ" {
                timezone = Some(v.clone());
            }
            env_vars.push((k, v));
            continue;
        }

        let (schedule, command, matcher, desc) = if line.starts_with('@') {
            let mut parts = line.splitn(2, char::is_whitespace);
            let macro_tok = parts.next().unwrap_or("");
            let cmd = parts.next().unwrap_or("").trim().to_owned();
            let (canonical, matcher, desc) = parse_schedule_expression(macro_tok, false, true)?;
            (canonical, cmd, matcher, desc)
        } else {
            let field_count = if has_seconds { 6 } else { 5 };
            let mut tokens = [""; 6];
            let mut rest = line;
            for slot in &mut tokens[..field_count] {
                let trimmed = rest.trim_start();
                let split = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
                let token = &trimmed[..split];
                if token.is_empty() {
                    return Err(format!(
                        "crontab line lacks {field_count} schedule fields: {line}"
                    ));
                }
                *slot = token;
                rest = &trimmed[split..];
            }
            let (canonical, matcher, desc) =
                parse_schedule_parts(&tokens[..field_count], has_seconds, None)?;
            (canonical, rest.trim().to_owned(), matcher, desc)
        };

        jobs.push(ParsedCron {
            label: format!("Job #{}", jobs.len() + 1),
            schedule,
            command,
            description: desc,
            enabled: true,
            matcher,
        });
    }

    Ok((timezone, env_vars, jobs, "cron"))
}

fn unquote_env(val: &str) -> String {
    if val.len() >= 2
        && ((val.starts_with('"') && val.ends_with('"'))
            || (val.starts_with('\'') && val.ends_with('\'')))
    {
        val[1..val.len() - 1].to_owned()
    } else {
        val.to_owned()
    }
}

fn parse_schedule_expression(
    expr: &str,
    allow_seconds: bool,
    allow_macros: bool,
) -> Result<(String, Option<CronMatcher>, String), String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err("empty cron schedule".into());
    }
    if allow_macros && trimmed.starts_with('@') {
        if trimmed.eq_ignore_ascii_case("@reboot") {
            return Ok(("@reboot".into(), None, "Run once at startup".into()));
        }
        let expanded = if trimmed.eq_ignore_ascii_case("@yearly")
            || trimmed.eq_ignore_ascii_case("@annually")
        {
            "0 0 1 1 *"
        } else if trimmed.eq_ignore_ascii_case("@monthly") {
            "0 0 1 * *"
        } else if trimmed.eq_ignore_ascii_case("@weekly") {
            "0 0 * * 0"
        } else if trimmed.eq_ignore_ascii_case("@daily")
            || trimmed.eq_ignore_ascii_case("@midnight")
        {
            "0 0 * * *"
        } else if trimmed.eq_ignore_ascii_case("@hourly") {
            "0 * * * *"
        } else {
            return Err(format!("unsupported cron macro {trimmed}"));
        };
        let (_, matcher, desc) = parse_schedule_expression(expanded, false, false)?;
        return Ok((trimmed.to_owned(), matcher, desc));
    }

    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    parse_schedule_parts(&parts, allow_seconds, Some(trimmed))
}

fn parse_schedule_parts(
    parts: &[&str],
    allow_seconds: bool,
    raw_expr: Option<&str>,
) -> Result<(String, Option<CronMatcher>, String), String> {
    let (sec_set, offset) = match parts.len() {
        5 => (None, 0),
        6 if allow_seconds => (Some(parse_cron_field(parts[0], 0, 59, 59, None)?), 1),
        _ => {
            return Err(format!(
                "expected {} cron fields in '{}'",
                if allow_seconds { "5 or 6" } else { "5" },
                raw_expr.unwrap_or("")
            ));
        }
    };

    let minutes = parse_cron_field(parts[offset], 0, 59, 59, None)?;
    let hours = parse_cron_field(parts[offset + 1], 0, 23, 23, None)?;
    let dom = parse_cron_field(parts[offset + 2], 1, 31, 31, None)?;
    let months = parse_cron_field(parts[offset + 3], 1, 12, 12, Some(month_name))?;
    let mut dow = parse_cron_field(parts[offset + 4], 0, 7, 6, Some(dow_name))?;
    if dow.bits[7] {
        dow.bits[0] = true;
        dow.bits[7] = false;
    }

    let desc = describe_cron(
        (offset == 1).then_some(parts[0]),
        parts[offset],
        parts[offset + 1],
        parts[offset + 2],
        parts[offset + 3],
        parts[offset + 4],
    );

    Ok((
        parts.join(" "),
        Some(CronMatcher {
            seconds: sec_set,
            minutes,
            hours,
            dom,
            months,
            dow,
        }),
        desc,
    ))
}

fn parse_cron_field(
    field: &str,
    min: usize,
    max: usize,
    domain_max: usize,
    named: Option<fn(&str) -> Option<usize>>,
) -> Result<FieldSet, String> {
    let trimmed = field.trim();
    if trimmed.is_empty() {
        return Err("empty cron field".into());
    }
    let wildcard = trimmed == "*";
    let mut bits = [false; 60];
    let span = domain_max - min + 1;

    for part in trimmed.split(',') {
        let (range_part, step) = if let Some((left, right)) = part.split_once('/') {
            let s: usize = right
                .trim()
                .parse()
                .map_err(|_| format!("invalid cron step '{right}'"))?;
            if s == 0 || s > span {
                return Err(format!("cron step out of range '{part}'"));
            }
            (left.trim(), s)
        } else {
            (part.trim(), 1)
        };

        let (start, end) = if range_part == "*" {
            (min, domain_max)
        } else if let Some((a, b)) = range_part.split_once('-') {
            let start = parse_cron_atom(a.trim(), min, max, named)?;
            let end = parse_cron_atom(b.trim(), min, max, named)?;
            if start > end {
                return Err(format!("expected start <= end in cron range '{part}'"));
            }
            (start, end)
        } else {
            let single = parse_cron_atom(range_part, min, max, named)?;
            if part.contains('/') {
                let norm_start = if single > domain_max { min } else { single };
                (norm_start, domain_max)
            } else {
                (single, single)
            }
        };

        let mut v = start;
        while v <= end {
            bits[v] = true;
            v += step;
        }
    }

    Ok(FieldSet { wildcard, bits })
}

fn parse_cron_atom(
    atom: &str,
    min: usize,
    max: usize,
    named: Option<fn(&str) -> Option<usize>>,
) -> Result<usize, String> {
    let val = if let Some(lookup) = named
        && let Some(mapped) = lookup(atom)
    {
        mapped
    } else {
        atom.parse::<usize>()
            .map_err(|_| format!("invalid cron value '{atom}'"))?
    };
    if !(min..=max).contains(&val) {
        return Err(format!("cron value '{atom}' out of range {min}..={max}"));
    }
    Ok(val)
}

fn month_name(raw: &str) -> Option<usize> {
    Some(if raw.eq_ignore_ascii_case("jan") {
        1
    } else if raw.eq_ignore_ascii_case("feb") {
        2
    } else if raw.eq_ignore_ascii_case("mar") {
        3
    } else if raw.eq_ignore_ascii_case("apr") {
        4
    } else if raw.eq_ignore_ascii_case("may") {
        5
    } else if raw.eq_ignore_ascii_case("jun") {
        6
    } else if raw.eq_ignore_ascii_case("jul") {
        7
    } else if raw.eq_ignore_ascii_case("aug") {
        8
    } else if raw.eq_ignore_ascii_case("sep") {
        9
    } else if raw.eq_ignore_ascii_case("oct") {
        10
    } else if raw.eq_ignore_ascii_case("nov") {
        11
    } else if raw.eq_ignore_ascii_case("dec") {
        12
    } else {
        return None;
    })
}

fn dow_name(raw: &str) -> Option<usize> {
    Some(if raw.eq_ignore_ascii_case("sun") {
        0
    } else if raw.eq_ignore_ascii_case("mon") {
        1
    } else if raw.eq_ignore_ascii_case("tue") {
        2
    } else if raw.eq_ignore_ascii_case("wed") {
        3
    } else if raw.eq_ignore_ascii_case("thu") {
        4
    } else if raw.eq_ignore_ascii_case("fri") {
        5
    } else if raw.eq_ignore_ascii_case("sat") {
        6
    } else {
        return None;
    })
}

fn describe_cron(
    sec: Option<&str>,
    min: &str,
    hour: &str,
    dom: &str,
    month: &str,
    dow: &str,
) -> String {
    if sec.is_none() && min == "*" && hour == "*" && dom == "*" && month == "*" && dow == "*" {
        return "Every minute".into();
    }
    if sec.is_none()
        && let Some(step) = min.strip_prefix("*/")
        && !step.is_empty()
        && step.bytes().all(|b| b.is_ascii_digit())
        && hour == "*"
        && dom == "*"
        && month == "*"
        && dow == "*"
    {
        return format!("Every {step} minutes");
    }
    if sec.is_none() && min == "0" && hour == "*" && dom == "*" && month == "*" && dow == "*" {
        return "Every hour on minute 00".into();
    }
    if sec.is_none()
        && min == "0"
        && let Some(step) = hour.strip_prefix("*/")
        && !step.is_empty()
        && step.bytes().all(|b| b.is_ascii_digit())
        && dom == "*"
        && month == "*"
        && dow == "*"
    {
        return format!("Every {step} hours");
    }
    if sec.is_none()
        && !min.is_empty()
        && !hour.is_empty()
        && min.bytes().all(|b| b.is_ascii_digit())
        && hour.bytes().all(|b| b.is_ascii_digit())
    {
        let hh = hour.parse::<u32>().unwrap_or(0);
        let mm = min.parse::<u32>().unwrap_or(0);
        if dom == "*" && month == "*" && dow == "*" {
            return format!("Daily at {hh:02}:{mm:02}");
        }
        if dom == "1" && month == "1" && dow == "*" {
            return format!("Yearly on Jan 1 at {hh:02}:{mm:02}");
        }
        if !dom.is_empty() && dom.bytes().all(|b| b.is_ascii_digit()) && month == "*" && dow == "*"
        {
            return format!("Monthly on day {dom} at {hh:02}:{mm:02}");
        }
        if dom == "*" && month == "*" {
            if dow == "1-5" || dow.eq_ignore_ascii_case("mon-fri") {
                return format!("Weekdays at {hh:02}:{mm:02}");
            }
            if dow == "0,6"
                || dow == "6,0"
                || dow == "6,7"
                || dow == "7,6"
                || dow.eq_ignore_ascii_case("sat,sun")
                || dow.eq_ignore_ascii_case("sun,sat")
            {
                return format!("Weekends at {hh:02}:{mm:02}");
            }
            if let Some(day) = single_weekday_name(dow) {
                return format!("Weekly on {day} at {hh:02}:{mm:02}");
            }
            return format!("At {hh:02}:{mm:02} on {dow}");
        }
    }
    if let Some(sec_expr) = sec {
        format!(
            "Schedule sec/min/hr/dom/mon/dow: sec={sec_expr}, min={min}, hour={hour}, dom={dom}, month={month}, dow={dow}"
        )
    } else {
        format!(
            "Schedule min/hr/dom/mon/dow: min={min}, hour={hour}, dom={dom}, month={month}, dow={dow}"
        )
    }
}

fn single_weekday_name(raw: &str) -> Option<&'static str> {
    Some(
        if raw == "0" || raw == "7" || raw.eq_ignore_ascii_case("sun") {
            "Sunday"
        } else if raw == "1" || raw.eq_ignore_ascii_case("mon") {
            "Monday"
        } else if raw == "2" || raw.eq_ignore_ascii_case("tue") {
            "Tuesday"
        } else if raw == "3" || raw.eq_ignore_ascii_case("wed") {
            "Wednesday"
        } else if raw == "4" || raw.eq_ignore_ascii_case("thu") {
            "Thursday"
        } else if raw == "5" || raw.eq_ignore_ascii_case("fri") {
            "Friday"
        } else if raw == "6" || raw.eq_ignore_ascii_case("sat") {
            "Saturday"
        } else {
            return None;
        },
    )
}

fn parse_from_timestamp(raw: &str) -> Result<i64, String> {
    let trimmed = raw.trim();
    let (date_str, time_str) = match trimmed.split_once(['T', 't', ' ']) {
        Some((d, t)) => (d, Some(t.strip_suffix(['Z', 'z']).unwrap_or(t))),
        None => (trimmed, None),
    };
    let mut d_parts = date_str.split('-');
    let (Some(y_str), Some(m_str), Some(d_str), None) = (
        d_parts.next(),
        d_parts.next(),
        d_parts.next(),
        d_parts.next(),
    ) else {
        return Err(format!(
            "expected ISO date YYYY-MM-DD[THH:MM] in from={raw}"
        ));
    };
    if y_str.len() != 4 || m_str.len() != 2 || d_str.len() != 2 {
        return Err(format!(
            "expected ISO date YYYY-MM-DD[THH:MM] in from={raw}"
        ));
    }
    let year: i64 = y_str
        .parse()
        .map_err(|_| format!("invalid year in {raw}"))?;
    let month: u32 = m_str
        .parse()
        .map_err(|_| format!("invalid month in {raw}"))?;
    let day: u32 = d_str.parse().map_err(|_| format!("invalid day in {raw}"))?;
    if !(1..=12).contains(&month) {
        return Err(format!("invalid month in from={raw}"));
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if !(1..=max_day).contains(&day) {
        return Err(format!("invalid day in from={raw}"));
    }

    let mut secs = days_from_civil(year, month, day) * 86_400;
    if let Some(time_raw) = time_str {
        let mut t_parts = time_raw.split(':');
        let (Some(h_str), Some(min_str), sec_opt, None) = (
            t_parts.next(),
            t_parts.next(),
            t_parts.next(),
            t_parts.next(),
        ) else {
            return Err(format!("invalid time in from={raw}"));
        };
        let hour: i64 = h_str
            .parse()
            .map_err(|_| format!("invalid hour in {raw}"))?;
        let minute: i64 = min_str
            .parse()
            .map_err(|_| format!("invalid minute in {raw}"))?;
        let second: i64 = match sec_opt {
            Some(s_str) => s_str
                .parse()
                .map_err(|_| format!("invalid second in {raw}"))?,
            None => 0,
        };
        if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) || !(0..=59).contains(&second) {
            return Err(format!("time out of range in from={raw}"));
        }
        secs += hour * 3_600 + minute * 60 + second;
    }
    Ok(secs)
}

fn compute_next_runs(matcher: &CronMatcher, from_epoch: i64, count: usize) -> Vec<String> {
    let mut results = Vec::new();
    let start_day = from_epoch.div_euclid(86_400);
    let start_sec_of_day = from_epoch.rem_euclid(86_400);
    let sec_values = match matcher.seconds {
        Some(ref set) => set.values(59),
        None => vec![0],
    };
    let min_values = matcher.minutes.values(59);
    let hour_values = matcher.hours.values(23);
    let start_h = (start_sec_of_day / 3_600) as usize;
    let start_m = ((start_sec_of_day % 3_600) / 60) as usize;
    let start_s = (start_sec_of_day % 60) as usize;

    let mut day_offset = 0_i64;
    while day_offset <= 1_464 {
        let day_num = start_day + day_offset;
        let (year, month, dom) = super::civil_from_days(day_num);
        if !matcher.months.contains(month as usize) {
            let (next_y, next_m) = if month == 12 {
                (year + 1, 1)
            } else {
                (year, month + 1)
            };
            day_offset = days_from_civil(next_y, next_m, 1) - start_day;
            continue;
        }
        let dow = (day_num + 4).rem_euclid(7) as usize;
        let day_match = match (matcher.dom.wildcard, matcher.dow.wildcard) {
            (true, true) => true,
            (false, true) => matcher.dom.contains(dom as usize),
            (true, false) => matcher.dow.contains(dow),
            (false, false) => matcher.dom.contains(dom as usize) || matcher.dow.contains(dow),
        };
        if !day_match {
            day_offset += 1;
            continue;
        }

        let hours = if day_offset == 0 {
            let idx = hour_values.partition_point(|&h| h < start_h);
            &hour_values[idx..]
        } else {
            &hour_values
        };
        for &h in hours {
            let mins = if day_offset == 0 && h == start_h {
                let idx = min_values.partition_point(|&m| m < start_m);
                &min_values[idx..]
            } else {
                &min_values
            };
            for &m in mins {
                let secs = if day_offset == 0 && h == start_h && m == start_m {
                    let idx = sec_values.partition_point(|&s| s < start_s);
                    &sec_values[idx..]
                } else {
                    &sec_values
                };
                for &s in secs {
                    results.push(format!(
                        "{year:04}-{month:02}-{dom:02} {h:02}:{m:02}:{s:02} UTC"
                    ));
                    if results.len() >= count {
                        return results;
                    }
                }
            }
        }
        day_offset += 1;
    }

    results
}
