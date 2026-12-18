// SPDX-License-Identifier: MIT OR Apache-2.0

use std::{
    collections::{BTreeMap, HashSet},
    fmt::Write,
};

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
    if calendar
        .components
        .iter()
        .filter(|event| &*event.name == "VEVENT")
        .count()
        > 128
    {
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
    let zone_ids: HashSet<&str> = zones.iter().map(|z| z.id.as_str()).collect();
    let mut groups: BTreeMap<String, Vec<IcalComponent<'_>>> = BTreeMap::new();
    for mut event in calendar
        .components
        .into_iter()
        .filter(|event| &*event.name == "VEVENT")
    {
        // A cancellation may name its instance without providing a replacement start.
        let mut synthesized_dtstart = false;
        if field(&event, IcalPropKind::DtStart).is_none()
            && let Some(identity) = field(&event, IcalPropKind::RecurrenceId)
            && !visible(&event)
        {
            let mut start_prop = identity.clone();
            start_prop.name = ical::prop::IcalPropName::Kind(IcalPropKind::DtStart);
            event.props.push(start_prop);
            synthesized_dtstart = true;
        }
        let uid = text(&event, IcalPropKind::Uid)
            .filter(|uid| !uid.is_empty())
            .ok_or("VEVENT needs a UID")?
            .to_owned();
        let anchor = field(&event, IcalPropKind::DtStart).ok_or("VEVENT needs a DTSTART")?;
        let raw_start = match &anchor.value {
            IcalValue::Date(value) => value.0.as_ref(),
            IcalValue::DateTime(value) => value.0.as_ref(),
            _ => return Err("invalid DTSTART".into()),
        };
        let dtstart = IcalRecurDateTime::parse(raw_start).map_err(|_| "invalid DTSTART")?;
        if synthesized_dtstart {
            for prop in &event.props {
                if let IcalValue::Recur(value) = &prop.value {
                    let rule = IcalRecurRule::parse(value.0.as_ref())
                        .map_err(|error| error.to_string())?;
                    validate_recurrence(&rule, Some(dtstart), to.seconds())?;
                }
            }
        }
        if event
            .props
            .iter()
            .flat_map(|prop| &prop.params)
            .any(|param| matches!(param, IcalParam::TzId(id) if !zone_ids.contains(id.as_ref())))
        {
            return Err("unknown event timezone".into());
        }
        groups.entry(uid).or_default().push(event);
    }

    struct RenderedRow<'a> {
        occurrence: IcalRecurInstant,
        start_local: IcalRecurDateTime,
        summary: &'a str,
        location: &'a str,
        status: &'a str,
        description: &'a str,
    }

    let mut rows: Vec<RenderedRow<'_>> = Vec::new();
    let mut scanned = 0;
    for (uid, group) in &groups {
        let mut masters = group
            .iter()
            .filter(|event| field(event, IcalPropKind::RecurrenceId).is_none());
        let event = masters
            .next()
            .ok_or("VEVENT override has no master event")?;
        if masters.next().is_some() {
            return Err("more than one master VEVENT with the same UID".into());
        }
        let master_fields = EventTextFields::extract(event);
        if !master_fields.is_visible() {
            continue;
        }
        let timeline = IcalRecurTimeline::of_uid(group, uid, &zones);
        let mut exact_overrides = BTreeMap::new();
        let mut future_overrides = BTreeMap::new();
        for replacement in group {
            if let Some(rule) =
                IcalRecurOverride::of_component(replacement, &timeline.set().zone, &zones)
            {
                if exact_overrides.contains_key(&rule.id) || future_overrides.contains_key(&rule.id)
                {
                    return Err("duplicate RECURRENCE-ID".into());
                }
                let fields = EventTextFields::extract(replacement);
                if rule.this_and_future {
                    future_overrides.insert(rule.id, fields);
                } else {
                    exact_overrides.insert(rule.id, fields);
                }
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
            let replacement = exact_overrides.get(&occurrence.id).or_else(|| {
                future_overrides
                    .range(..occurrence.id)
                    .next_back()
                    .map(|(_, entry)| entry)
            });
            if replacement.is_some_and(|rep| !rep.is_visible()) {
                continue;
            }
            let start_local = local(
                occurrence.start,
                occurrence.date || occurrence.floating,
                zone.as_ref(),
            );
            rows.push(RenderedRow {
                occurrence,
                start_local,
                summary: replacement
                    .and_then(|rep| rep.summary)
                    .or(master_fields.summary)
                    .unwrap_or("Untitled event"),
                location: replacement
                    .and_then(|rep| rep.location)
                    .or(master_fields.location)
                    .unwrap_or(""),
                status: replacement
                    .and_then(|rep| rep.status)
                    .or(master_fields.status)
                    .unwrap_or(""),
                description: replacement
                    .and_then(|rep| rep.description)
                    .or(master_fields.description)
                    .unwrap_or(""),
            });
        }
    }
    rows.sort_by_key(|row| (row.start_local, row.summary));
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
            for row in rows {
                html.push_str("<tr><td>");
                render_time_local(
                    &mut html,
                    &row.occurrence,
                    row.occurrence.start,
                    row.start_local,
                );
                let end = row.occurrence.end
                    - if row.occurrence.date && row.occurrence.end > row.occurrence.start {
                        DAY
                    } else {
                        0
                    };
                if end > row.occurrence.start {
                    html.push_str(" – ");
                    let end_local = local(
                        end,
                        row.occurrence.date || row.occurrence.floating,
                        zone.as_ref(),
                    );
                    render_time_local(&mut html, &row.occurrence, end, end_local);
                }
                if row.occurrence.floating && !row.occurrence.date {
                    html.push_str(" (local time)");
                }
                write!(
                    html,
                    "</td><td>{}</td><td>{}</td></tr>",
                    escape(row.summary),
                    escape(row.location)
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
                .map(|row| {
                    let mut when = format_plain_time_with_local(
                        row.start_local,
                        row.occurrence.start,
                        row.occurrence.date || row.occurrence.floating,
                        row.occurrence.date,
                        zone.as_ref(),
                    );
                    let end = row.occurrence.end
                        - if row.occurrence.date && row.occurrence.end > row.occurrence.start {
                            DAY
                        } else {
                            0
                        };
                    if end > row.occurrence.start {
                        when.push_str(" – ");
                        let end_local = local(
                            end,
                            row.occurrence.date || row.occurrence.floating,
                            zone.as_ref(),
                        );
                        when.push_str(&format_plain_time_with_local(
                            end_local,
                            end,
                            row.occurrence.date || row.occurrence.floating,
                            row.occurrence.date,
                            zone.as_ref(),
                        ));
                    }
                    if row.occurrence.floating && !row.occurrence.date {
                        when.push_str(" (local time)");
                    }
                    Entry {
                        name: row.summary.to_owned(),
                        cells: vec![
                            Cell::Text(when),
                            Cell::Text(row.location.to_owned()),
                            Cell::Text(row.status.to_owned()),
                            Cell::Text(row.description.to_owned()),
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
                    id: None,
                    entry_ids: Vec::new(),
                }]
            };
            Ok(render_tree(&config, &overview, &sections))
        }
    }
}

fn format_plain_time_with_local(
    shown: IcalRecurDateTime,
    seconds: i64,
    floating_or_date: bool,
    date_only: bool,
    zone: Option<&IcalTz>,
) -> String {
    let shown = if floating_or_date && zone.is_some() {
        shown
    } else {
        let _ = (seconds, zone);
        shown
    };
    if date_only {
        format!("{:04}-{:02}-{:02}", shown.year, shown.month, shown.day)
    } else {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            shown.year, shown.month, shown.day, shown.hour, shown.minute
        )
    }
}

struct EventTextFields<'a> {
    summary: Option<&'a str>,
    location: Option<&'a str>,
    status: Option<&'a str>,
    description: Option<&'a str>,
    class: Option<&'a str>,
}

impl<'a> EventTextFields<'a> {
    fn extract(event: &'a IcalComponent<'_>) -> Self {
        let mut fields = Self {
            summary: None,
            location: None,
            status: None,
            description: None,
            class: None,
        };
        for prop in &event.props {
            let ical::prop::IcalPropName::Kind(kind) = prop.name else {
                continue;
            };
            let IcalValue::Text(ref value) = prop.value else {
                continue;
            };
            match kind {
                IcalPropKind::Summary if fields.summary.is_none() => {
                    fields.summary = Some(value.0.as_ref());
                }
                IcalPropKind::Location if fields.location.is_none() => {
                    fields.location = Some(value.0.as_ref());
                }
                IcalPropKind::Status if fields.status.is_none() => {
                    fields.status = Some(value.0.as_ref());
                }
                IcalPropKind::Description if fields.description.is_none() => {
                    fields.description = Some(value.0.as_ref());
                }
                IcalPropKind::Class if fields.class.is_none() => {
                    fields.class = Some(value.0.as_ref());
                }
                _ => {}
            }
        }
        fields
    }

    fn is_visible(&self) -> bool {
        !self
            .status
            .is_some_and(|status| status.eq_ignore_ascii_case("CANCELLED"))
            && !self.class.is_some_and(|class| {
                class.eq_ignore_ascii_case("PRIVATE") || class.eq_ignore_ascii_case("CONFIDENTIAL")
            })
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
    let (year, rest) = value.split_once('-').ok_or_else(invalid)?;
    let (month, day) = rest.split_once('-').ok_or_else(invalid)?;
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

fn render_time_local(
    html: &mut String,
    occurrence: &IcalRecurInstant,
    seconds: i64,
    shown: IcalRecurDateTime,
) {
    if occurrence.date {
        write!(
            html,
            "<time datetime=\"{:04}-{:02}-{:02}\">{:04}-{:02}-{:02}</time>",
            shown.year, shown.month, shown.day, shown.year, shown.month, shown.day
        )
        .unwrap();
        return;
    }
    let timestamp = IcalRecurDateTime::from_seconds(seconds);
    let suffix = if occurrence.floating { "" } else { "Z" };
    write!(
        html,
        "<time datetime=\"{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{suffix}\">{:04}-{:02}-{:02} {:02}:{:02}</time>",
        timestamp.year,
        timestamp.month,
        timestamp.day,
        timestamp.hour,
        timestamp.minute,
        timestamp.second,
        shown.year,
        shown.month,
        shown.day,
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
