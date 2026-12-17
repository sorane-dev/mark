// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{collections::BTreeMap, fmt::Write};

use ical::{
    component::IcalComponent,
    param::IcalParam,
    prop::{IcalProp, IcalPropKind},
    recur::{
        IcalRecurDateTime, IcalRecurFreq, IcalRecurRule,
        instant::{IcalRecurInstant, IcalRecurTimeline},
        set::{IcalRecurOverride, IcalRecurZone},
    },
    tree::cst::IcalCst,
    tz::IcalTz,
    tzdb,
    value::IcalValue,
};

use crate::{
    disclosure::{
        Cell, Entry, Layout, RenderConfig, Section, append_source_disclosure, parse_include_source,
        parse_layout, render_source_only, render_tree, source_label_for_lang,
    },
    fence::{attribute, nonempty_attr},
    inline::escape,
};

const DAY: i64 = 86_400;

pub(crate) fn render(source: &str, attrs: &str) -> Result<String, String> {
    let layout = parse_layout(attrs, Layout::Table, false)?;
    let include_source = parse_include_source(attrs)?;
    let from = date_arg(attrs, "from")?;
    let to = date_arg(attrs, "to")?;
    let days = (to.seconds() - from.seconds()) / DAY;
    if !(1..=366).contains(&days) {
        return Err("expected an exclusive to date 1–366 days after from".into());
    }
    let timezone = attribute(attrs, "timezone").unwrap_or_else(|| "UTC".into());
    let cst = IcalCst::parse(source).map_err(|error| error.to_string())?;
    let calendar = cst.decode();
    validate_calendar_components(&calendar.components, to)?;
    let mut events: Vec<_> = calendar
        .components
        .iter()
        .filter(|event| &*event.name == "VEVENT")
        .cloned()
        .collect();
    if events.len() > 128 {
        return Err("calendar exceeds 128 events and overrides".into());
    }
    let zones = tzdb::zones(&calendar.components, to.year + 1);
    let zone = if timezone == "UTC" {
        None
    } else {
        Some(
            zones
                .iter()
                .find(|zone| zone.id == timezone)
                .cloned()
                .or_else(|| tzdb::zone(&timezone, to.year + 1))
                .ok_or("unknown calendar display timezone")?,
        )
    };
    let start = zone.as_ref().map_or(from.seconds(), |zone| {
        zone.resolve(from).literal_instant(from)
    });
    let end = zone
        .as_ref()
        .map_or(to.seconds(), |zone| zone.resolve(to).literal_instant(to));
    // A cancellation may name its instance without providing a replacement start.
    for event in &mut events {
        if field(event, IcalPropKind::DtStart).is_none()
            && let Some(identity) = field(event, IcalPropKind::RecurrenceId)
            && !visible(event)
        {
            let mut start = identity.clone();
            start.name = ical::prop::IcalPropName::Kind(IcalPropKind::DtStart);
            event.props.push(start);
        }
    }
    let mut groups: BTreeMap<&str, Vec<&IcalComponent<'_>>> = BTreeMap::new();
    for event in &events {
        let uid = text(event, IcalPropKind::Uid)
            .filter(|uid| !uid.is_empty())
            .ok_or("VEVENT needs a UID")?;
        let anchor = field(event, IcalPropKind::DtStart).ok_or("VEVENT needs a DTSTART")?;
        let start = match &anchor.value {
            IcalValue::Date(value) => value.0.as_ref(),
            IcalValue::DateTime(value) => value.0.as_ref(),
            _ => return Err("invalid DTSTART".into()),
        };
        let dtstart = IcalRecurDateTime::parse(start).map_err(|_| "invalid DTSTART")?;
        for prop in &event.props {
            if let IcalValue::Recur(value) = &prop.value {
                let rule =
                    IcalRecurRule::parse(value.0.as_ref()).map_err(|error| error.to_string())?;
                validate_recurrence(&rule, Some(dtstart), to.seconds())?;
            }
        }
        if event.props.iter().flat_map(|prop| &prop.params).any(|param| {
            matches!(param, IcalParam::TzId(id) if !zones.iter().any(|zone| zone.id == id.as_ref()))
        }) {
            return Err("unknown event timezone".into());
        }
        groups.entry(uid).or_default().push(event);
    }

    let mut rows = Vec::new();
    let mut scanned = 0;
    for (uid, group) in groups {
        let mut masters = group
            .iter()
            .copied()
            .filter(|event| field(event, IcalPropKind::RecurrenceId).is_none());
        let event = masters
            .next()
            .ok_or("VEVENT override has no master event")?;
        if masters.next().is_some() {
            return Err("more than one master VEVENT with the same UID".into());
        }
        if !visible(event) {
            continue;
        }
        let timeline = IcalRecurTimeline::of_uid(&events, uid, &zones);
        let mut overrides = BTreeMap::new();
        for replacement in group {
            if let Some(rule) =
                IcalRecurOverride::of_component(replacement, &timeline.set().zone, &zones)
                && overrides
                    .insert(rule.id, (rule.this_and_future, replacement))
                    .is_some()
            {
                return Err("duplicate RECURRENCE-ID".into());
            }
        }
        let range = if matches!(timeline.set().zone, IcalRecurZone::Floating) {
            (from.seconds(), to.seconds())
        } else {
            (start, end)
        };
        for occurrence in timeline.expand(range.0, range.1) {
            scanned += 1;
            if scanned > 512 {
                return Err("calendar range exceeds 512 occurrences".into());
            }
            let replacement = overrides
                .get(&occurrence.id)
                .or_else(|| {
                    overrides
                        .range(..occurrence.id)
                        .rev()
                        .map(|(_, entry)| entry)
                        .find(|entry| entry.0)
                })
                .map(|(_, replacement)| *replacement);
            if replacement.is_some_and(|replacement| !visible(replacement)) {
                continue;
            }
            let detail = |name| {
                replacement
                    .and_then(|part| text(part, name))
                    .or_else(|| text(event, name))
            };
            rows.push((
                occurrence,
                detail(IcalPropKind::Summary).unwrap_or("Untitled event"),
                detail(IcalPropKind::Location).unwrap_or(""),
                detail(IcalPropKind::Status).unwrap_or(""),
                detail(IcalPropKind::Description).unwrap_or(""),
            ));
        }
    }
    rows.sort_by_key(|(event, title, _, _, _)| {
        (
            local(event.start, event.date || event.floating, zone.as_ref()),
            *title,
        )
    });
    let title = nonempty_attr(attrs, "title").unwrap_or_else(|| "Calendar".into());
    let period = format!(
        "{}–{}",
        day(from),
        day(IcalRecurDateTime::from_seconds(to.seconds() - DAY))
    );
    let caption_title = format!("{title} ({period}, {timezone})");
    let config = RenderConfig {
        prefix: "spec",
        title: &caption_title,
        source,
        source_lang: "ics",
        source_label: source_label_for_lang("ics"),
        include_source,
    };

    match layout {
        Layout::Source => Ok(render_source_only(&config)),
        Layout::Table => {
            let mut html = format!(
                "<table class=\"calendar-preview\"><caption>{}</caption><thead><tr><th scope=\"col\">When</th><th scope=\"col\">Event</th><th scope=\"col\">Location</th></tr></thead><tbody>",
                escape(&caption_title),
            );
            if rows.is_empty() {
                html.push_str("<tr><td colspan=\"3\">No events in this period.</td></tr>");
            }
            for (occurrence, summary, location, _, _) in rows {
                html.push_str("<tr><td>");
                render_time(&mut html, &occurrence, occurrence.start, zone.as_ref());
                let end = occurrence.end
                    - if occurrence.date && occurrence.end > occurrence.start {
                        DAY
                    } else {
                        0
                    };
                if end > occurrence.start {
                    html.push_str(" – ");
                    render_time(&mut html, &occurrence, end, zone.as_ref());
                }
                if occurrence.floating && !occurrence.date {
                    html.push_str(" (local time)");
                }
                write!(
                    html,
                    "</td><td>{}</td><td>{}</td></tr>",
                    escape(summary),
                    escape(location)
                )
                .unwrap();
            }
            html.push_str("</tbody></table>\n");
            if include_source {
                append_source_disclosure(&mut html, &config);
            }
            Ok(html)
        }
        Layout::Tree => {
            let events_count = rows.len().to_string();
            let overview = [
                ("Period", period.as_str()),
                ("Timezone", timezone.as_str()),
                ("Events", events_count.as_str()),
            ];
            let entries = rows
                .into_iter()
                .map(|(occurrence, summary, location, status, description)| {
                    let mut when = format_plain_time(
                        occurrence.start,
                        occurrence.date || occurrence.floating,
                        occurrence.date,
                        zone.as_ref(),
                    );
                    let end = occurrence.end
                        - if occurrence.date && occurrence.end > occurrence.start {
                            DAY
                        } else {
                            0
                        };
                    if end > occurrence.start {
                        when.push_str(" – ");
                        when.push_str(&format_plain_time(
                            end,
                            occurrence.date || occurrence.floating,
                            occurrence.date,
                            zone.as_ref(),
                        ));
                    }
                    if occurrence.floating && !occurrence.date {
                        when.push_str(" (local time)");
                    }
                    Entry {
                        name: summary.to_owned(),
                        cells: vec![
                            Cell::Text(when),
                            Cell::Text(location.to_owned()),
                            Cell::Text(status.to_owned()),
                            Cell::Text(description.to_owned()),
                        ],
                    }
                })
                .collect::<Vec<_>>();
            let sections = if entries.is_empty() {
                Vec::new()
            } else {
                vec![Section {
                    title: "Events".into(),
                    columns: vec![
                        "Event".into(),
                        "When".into(),
                        "Location".into(),
                        "Status".into(),
                        "Description".into(),
                    ],
                    entries,
                }]
            };
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn format_plain_time(
    seconds: i64,
    floating_or_date: bool,
    date_only: bool,
    zone: Option<&IcalTz>,
) -> String {
    let shown = local(seconds, floating_or_date, zone);
    let day_str = day(shown);
    if date_only {
        day_str
    } else {
        format!("{day_str} {:02}:{:02}", shown.hour, shown.minute)
    }
}

fn field<'a, 'input>(
    event: &'a IcalComponent<'input>,
    name: IcalPropKind,
) -> Option<&'a IcalProp<'input>> {
    event
        .props
        .iter()
        .find(|prop| prop.name == ical::prop::IcalPropName::Kind(name))
}

fn text<'a>(event: &'a IcalComponent<'_>, name: IcalPropKind) -> Option<&'a str> {
    match &field(event, name)?.value {
        IcalValue::Text(value) => Some(value.0.as_ref()),
        _ => None,
    }
}

fn visible(event: &IcalComponent<'_>) -> bool {
    !text(event, IcalPropKind::Status)
        .is_some_and(|status| status.eq_ignore_ascii_case("CANCELLED"))
        && !text(event, IcalPropKind::Class).is_some_and(|class| {
            class.eq_ignore_ascii_case("PRIVATE") || class.eq_ignore_ascii_case("CONFIDENTIAL")
        })
}

fn date_arg(attrs: &str, key: &str) -> Result<IcalRecurDateTime, String> {
    let value = attribute(attrs, key).ok_or_else(|| format!("expected {key}=YYYY-MM-DD"))?;
    let invalid = || format!("invalid {key} date; expected YYYY-MM-DD");
    let [year, month, day] = value.split('-').collect::<Vec<_>>()[..] else {
        return Err(invalid());
    };
    if year.len() != 4
        || month.len() != 2
        || day.len() != 2
        || ![year, month, day]
            .iter()
            .all(|part| part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(invalid());
    }
    let date = IcalRecurDateTime::date(
        year.parse().map_err(|_| invalid())?,
        month.parse().map_err(|_| invalid())?,
        day.parse().map_err(|_| invalid())?,
    );
    if date.year == 0 || IcalRecurDateTime::from_seconds(date.seconds()) != date {
        return Err(invalid());
    }
    Ok(date)
}

fn day(date: IcalRecurDateTime) -> String {
    format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
}

fn local(seconds: i64, floating: bool, zone: Option<&IcalTz>) -> IcalRecurDateTime {
    if let Some(zone) = zone.filter(|_| !floating) {
        return zone.local(seconds);
    }
    IcalRecurDateTime::from_seconds(seconds)
}

fn render_time(
    html: &mut String,
    occurrence: &IcalRecurInstant,
    seconds: i64,
    zone: Option<&IcalTz>,
) {
    let shown = local(seconds, occurrence.date || occurrence.floating, zone);
    let day = day(shown);
    if occurrence.date {
        write!(html, "<time datetime=\"{day}\">{day}</time>").unwrap();
        return;
    }
    let timestamp = IcalRecurDateTime::from_seconds(seconds);
    let suffix = if occurrence.floating { "" } else { "Z" };
    write!(
        html,
        "<time datetime=\"{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{suffix}\">{day} {:02}:{:02}</time>",
        timestamp.year,
        timestamp.month,
        timestamp.day,
        timestamp.hour,
        timestamp.minute,
        timestamp.second,
        shown.hour,
        shown.minute
    )
    .unwrap();
}

const MAX_CALENDAR_COMPONENTS: usize = 512;
const MAX_VTIMEZONES: usize = 64;
const MAX_CALENDAR_COMPONENT_DEPTH: usize = 8;
const MAX_RECURRENCE_PERIODS: i64 = 20_000;

fn validate_calendar_components(
    components: &[IcalComponent<'_>],
    to: IcalRecurDateTime,
) -> Result<(), String> {
    let mut total_components = 0usize;
    let mut vtimezones = 0usize;
    validate_component_slice(
        components,
        0,
        false,
        to,
        &mut total_components,
        &mut vtimezones,
    )
}

fn validate_component_slice(
    components: &[IcalComponent<'_>],
    depth: usize,
    in_vtimezone: bool,
    to: IcalRecurDateTime,
    total_components: &mut usize,
    vtimezones: &mut usize,
) -> Result<(), String> {
    if depth > MAX_CALENDAR_COMPONENT_DEPTH {
        return Err("calendar component nesting exceeds 8 levels".into());
    }
    for component in components {
        *total_components += 1;
        if *total_components > MAX_CALENDAR_COMPONENTS {
            return Err("calendar exceeds 512 components".into());
        }
        let is_vtimezone = in_vtimezone || &*component.name == "VTIMEZONE";
        if &*component.name == "VTIMEZONE" {
            *vtimezones += 1;
            if *vtimezones > MAX_VTIMEZONES {
                return Err("calendar exceeds 64 VTIMEZONE definitions".into());
            }
        }
        let dtstart = field(component, IcalPropKind::DtStart).and_then(|prop| {
            let raw = match &prop.value {
                IcalValue::Date(value) => value.0.as_ref(),
                IcalValue::DateTime(value) => value.0.as_ref(),
                _ => return None,
            };
            IcalRecurDateTime::parse(raw).ok()
        });
        if is_vtimezone
            && let Some(start) = dtstart
            && start.year < to.year - 500
        {
            return Err("VTIMEZONE DTSTART is more than 500 years before range end".into());
        }
        for prop in &component.props {
            if let IcalValue::Recur(value) = &prop.value {
                let rule =
                    IcalRecurRule::parse(value.0.as_ref()).map_err(|error| error.to_string())?;
                if is_vtimezone
                    && matches!(
                        rule.freq,
                        IcalRecurFreq::Secondly | IcalRecurFreq::Minutely | IcalRecurFreq::Hourly
                    )
                {
                    return Err("VTIMEZONE recurrence frequency cannot be hourly or finer".into());
                }
                validate_recurrence(&rule, dtstart, to.seconds())?;
            }
        }
        validate_component_slice(
            &component.components,
            depth + 1,
            is_vtimezone,
            to,
            total_components,
            vtimezones,
        )?;
    }
    Ok(())
}

fn validate_recurrence(
    rule: &IcalRecurRule,
    dtstart: Option<IcalRecurDateTime>,
    range_end_seconds: i64,
) -> Result<(), String> {
    if matches!(rule.freq, IcalRecurFreq::Secondly | IcalRecurFreq::Minutely)
        && rule.count.is_none_or(|count| count > 512)
    {
        return Err("secondly and minutely recurrences need COUNT of at most 512".into());
    }
    if rule.count.is_some_and(|count| count > 4_096) {
        return Err("recurrence COUNT exceeds 4096".into());
    }
    if let Some(start) = dtstart {
        let effective_end = rule
            .until
            .map_or(range_end_seconds, |u| u.seconds().min(range_end_seconds));
        if effective_end > start.seconds() {
            let span_secs = effective_end.saturating_sub(start.seconds());
            let freq_secs: i64 = match rule.freq {
                IcalRecurFreq::Secondly => 1,
                IcalRecurFreq::Minutely => 60,
                IcalRecurFreq::Hourly => 3_600,
                IcalRecurFreq::Daily => DAY,
                IcalRecurFreq::Weekly => 7 * DAY,
                IcalRecurFreq::Monthly => 28 * DAY,
                IcalRecurFreq::Yearly => 365 * DAY,
            };
            let step_secs = freq_secs.saturating_mul(i64::from(rule.interval.max(1)));
            let estimated_periods = (span_secs / step_secs).saturating_add(1);
            if rule.count.is_none() && estimated_periods > MAX_RECURRENCE_PERIODS {
                return Err("recurrence range spans too many periods".into());
            }
        }
    }
    let days: usize = match rule.freq {
        IcalRecurFreq::Yearly => {
            if !rule.by_day.is_empty()
                || !rule.by_year_day.is_empty()
                || !rule.by_week_no.is_empty()
                || !rule.by_month_day.is_empty()
            {
                366
            } else {
                rule.by_month.len().max(1)
            }
        }
        IcalRecurFreq::Monthly => {
            if !rule.by_day.is_empty() || !rule.by_month_day.is_empty() {
                31
            } else {
                1
            }
        }
        IcalRecurFreq::Weekly => rule.by_day.len().max(1),
        _ => 1,
    };
    let hours = if matches!(
        rule.freq,
        IcalRecurFreq::Secondly | IcalRecurFreq::Minutely | IcalRecurFreq::Hourly
    ) {
        1
    } else {
        rule.by_hour.len().max(1)
    };
    let minutes = if matches!(rule.freq, IcalRecurFreq::Secondly | IcalRecurFreq::Minutely) {
        1
    } else {
        rule.by_minute.len().max(1)
    };
    let seconds = if rule.freq == IcalRecurFreq::Secondly {
        1
    } else {
        rule.by_second.len().max(1)
    };
    let per_period = days
        .saturating_mul(hours)
        .saturating_mul(minutes)
        .saturating_mul(seconds);
    if per_period > 4_096 {
        return Err("recurrence rule expands too many candidates per period".into());
    }
    Ok(())
}
