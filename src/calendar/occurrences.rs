//! Read iCalendar records in two passes so moved or cancelled instances override the recurring master.
use super::{dav_xml::Reply, Failure, ParsedEvents, ReadReport};
use crate::mail::{meeting_of, Meeting};
use chrono::{DateTime, Utc};
use std::collections::{HashMap, HashSet};
type Range = (DateTime<Utc>, DateTime<Utc>);

#[derive(Default)]
struct EventRecord {
    body: String,
    uid: String,
    rule: Vec<String>,
    repeats: bool,
    exception: Option<String>,
    cancelled: bool,
}
impl EventRecord {
    fn field(&mut self, head: &str, value: &str) {
        let key = head.split(';').next().unwrap_or(head);
        match key {
            "UID" => self.uid = value.to_owned(),
            "STATUS" => self.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            "RECURRENCE-ID" => self.exception = Some(format!("{head}:{value}")),
            "RRULE" => self.repeats = true,
            _ => {}
        }
        if matches!(key, "DTSTART" | "RRULE" | "RDATE" | "EXDATE") {
            let vl = if key == "RRULE" {
                value.to_ascii_uppercase()
            } else {
                value.to_owned()
            };
            self.rule.push(format!("{head}:{vl}"));
        }
        if matches!(key, "UID" | "DTSTART" | "DTEND" | "SUMMARY" | "STATUS") {
            self.body.push_str(head);
            self.body.push(':');
            self.body.push_str(value);
            self.body.push('\n');
        }
    }
    fn meeting(&self) -> Option<Meeting> {
        meeting_of(&format!("BEGIN:VEVENT\n{}END:VEVENT", self.body))
    }
    fn exception_time(&self) -> Option<i64> {
        let line = self.exception.as_deref()?.strip_prefix("RECURRENCE-ID")?;
        if line
            .split(':')
            .next()?
            .split(';')
            .any(|p| p.starts_with("RANGE="))
        {
            return None;
        }
        meeting_of(&format!("BEGIN:VEVENT\nDTSTART{line}\nEND:VEVENT")).map(|m| m.start)
    }
}
#[derive(Default)]
struct Records {
    valid: bool,
    items: Vec<EventRecord>,
    report: ReadReport,
}
impl Records {
    fn import(&mut self, text: &str) {
        let start_count = self.items.len();
        let mut current: Option<EventRecord> = None;
        let mut cancelled = false;
        let mut inner = 0u32;
        let mut accept = |line: &str| {
            let Some((name, value)) = line.split_once(':') else {
                return;
            };
            let name = name.trim();
            let value = value.trim_end();
            if name.eq_ignore_ascii_case("BEGIN") {
                if value.eq_ignore_ascii_case("VEVENT") {
                    self.valid = true;
                    self.report.received += 1;
                    if current.replace(EventRecord::default()).is_some() {
                        self.report.invalid += 1;
                    }
                    inner = 0;
                } else {
                    if value.eq_ignore_ascii_case("VCALENDAR") {
                        self.valid = true;
                    }
                    if current.is_some() {
                        inner += 1;
                    } else if ["VTODO", "VJOURNAL", "VFREEBUSY"]
                        .iter()
                        .any(|v| value.eq_ignore_ascii_case(v))
                    {
                        self.report.unsupported += 1;
                    }
                }
                return;
            }
            if name.eq_ignore_ascii_case("END") {
                if value.eq_ignore_ascii_case("VEVENT") {
                    if let Some(e) = current.take() {
                        self.items.push(e);
                    }
                    inner = 0;
                } else if current.is_some() {
                    inner = inner.saturating_sub(1);
                }
                return;
            }
            if inner > 0 {
                return;
            }
            if let Some(event) = &mut current {
                let mut normalized = String::with_capacity(name.len());
                for (i, part) in name.split(';').enumerate() {
                    if i != 0 {
                        normalized.push(';');
                    }
                    if let Some((parameter, value)) = part.split_once('=') {
                        normalized.push_str(&parameter.to_ascii_uppercase());
                        normalized.push('=');
                        normalized.push_str(value);
                    } else {
                        normalized.push_str(&part.to_ascii_uppercase());
                    }
                }
                event.field(&normalized, value);
            } else if name.eq_ignore_ascii_case("METHOD") && value.eq_ignore_ascii_case("CANCEL") {
                cancelled = true;
            }
        };
        let mut line = String::new();
        for phys in text.trim_start_matches('\u{feff}').lines() {
            if let Some(rest) = phys.strip_prefix([' ', '\t']) {
                line.push_str(rest);
            } else {
                accept(&line);
                line.clear();
                line.push_str(phys);
            }
        }
        accept(&line);
        if current.is_some() {
            self.report.invalid += 1;
            self.report
                .problem(crate::tr!("日程内容不完整", "Incomplete event data"));
        }
        if cancelled {
            self.report.cancelled += self.items.len() - start_count;
            self.items.truncate(start_count);
        }
    }
    fn resolve(self, range: Range) -> ParsedEvents {
        let Records {
            items, mut report, ..
        } = self;
        let mut overrides = HashMap::<&str, HashSet<i64>>::new();
        let mut reject = HashSet::new();
        for event in items.iter().filter(|r| r.exception.is_some()) {
            if let Some(time) = event
                .exception_time()
                .filter(|_| event.cancelled || event.meeting().is_some())
            {
                overrides.entry(&event.uid).or_default().insert(time);
            } else {
                reject.insert(event.uid.as_str());
                report.problem(crate::tr!(
                    "部分重复日程的修改规则或时间暂无法解析",
                    "Some recurring event exceptions could not be read"
                ));
            }
        }
        let mut events = Vec::new();
        let mut seen = HashSet::new();
        let mut insert = |event: Meeting, report: &mut ReadReport| {
            if event.start >= range.1.timestamp()
                || event.end.unwrap_or_else(|| event.start.saturating_add(1)) <= range.0.timestamp()
            {
                report.outside += 1;
                return true;
            }
            if !seen.insert(dedupe_key(&event)) {
                return true;
            }
            if events.len() >= 5000 {
                report.limited = true;
                return false;
            }
            events.push(event);
            true
        };
        'sequence: for record in &items {
            if reject.contains(record.uid.as_str()) {
                report.invalid += 1;
                continue;
            }
            if record.cancelled {
                report.cancelled += 1;
                continue;
            }
            let Some(meeting) = record.meeting() else {
                report.invalid += 1;
                report.problem(crate::tr!(
                    "部分日程的时间或时区无法解析",
                    "Some event times or time zones could not be read"
                ));
                continue;
            };
            let suppressed = |at: i64| {
                overrides
                    .get(record.uid.as_str())
                    .is_some_and(|times| times.contains(&at))
            };
            if !record.repeats || record.exception.is_some() {
                if (record.exception.is_some() || !suppressed(meeting.start))
                    && !insert(meeting, &mut report)
                {
                    break;
                }
                continue;
            }
            let Ok(rules) = record.rule.join("\n").parse::<rrule::RRuleSet>() else {
                report.invalid += 1;
                report.problem(crate::tr!(
                    "部分日程的重复规则无法解析",
                    "Some event recurrence rules could not be read"
                ));
                continue;
            };
            let duration = meeting.end.map(|end| end.saturating_sub(meeting.start));
            let lo = range
                .0
                .checked_sub_signed(chrono::Duration::seconds(duration.unwrap_or(1).max(1)))
                .unwrap_or(DateTime::<Utc>::MIN_UTC);
            let dates = rules
                .after(lo.with_timezone(&rrule::Tz::UTC))
                .before(range.1.with_timezone(&rrule::Tz::UTC))
                .all(2000);
            if dates.dates.is_empty() {
                report.outside += 1;
            }
            report.limited |= dates.limited;
            for at in dates.dates {
                if suppressed(at.timestamp()) {
                    continue;
                }
                let mut event = meeting.clone();
                event.start = at.timestamp();
                event.end = duration.map(|delta| event.start.saturating_add(delta));
                event.at = at
                    .with_timezone(&chrono::Local)
                    .format(if event.all_day {
                        crate::tr!("%m-%d 全天", "%b %d · All day")
                    } else {
                        "%m-%d %H:%M"
                    })
                    .to_string();
                if !insert(event, &mut report) {
                    break 'sequence;
                }
            }
        }
        events.sort_by_key(|e| e.start);
        ParsedEvents { events, report }
    }
}
pub fn dedupe_key(event: &Meeting) -> String {
    match event.uid.is_empty() {
        true => format!("t{}|{}", event.start, event.title.trim()),
        false => format!("{}|{}", event.uid, event.start),
    }
}
pub fn inspect_ics(
    text: &str,
    from: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<ParsedEvents, String> {
    let mut records = Records::default();
    records.import(text);
    if !records.valid {
        return Err(
            crate::tr!("不是有效的日历文件（.ics）", "Invalid calendar file (.ics)").into(),
        );
    }
    Ok(records.resolve((from, until)))
}
pub fn events_from_ics(
    text: &str,
    from: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<Vec<Meeting>, String> {
    extract(inspect_ics(text, from, until)?)
}
fn extract(parsed: ParsedEvents) -> Result<Vec<Meeting>, String> {
    if parsed.events.is_empty() && parsed.report.invalid > 0 {
        Err(parsed.report.warning())
    } else {
        Ok(parsed.events)
    }
}
#[cfg(test)]
pub(super) fn parse_events_in_range(
    xml: &str,
    from: DateTime<Utc>,
    until: DateTime<Utc>,
) -> ParsedEvents {
    from_records(Reply::read(xml).data, from, until)
}
pub(super) fn from_records(
    data: Vec<String>,
    from: DateTime<Utc>,
    until: DateTime<Utc>,
) -> ParsedEvents {
    let mut records = Records::default();
    for text in data {
        records.import(&text);
    }
    records.resolve((from, until))
}
#[cfg(test)]
pub(super) fn events_in_range(
    xml: &str,
    from: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<Vec<Meeting>, Failure> {
    extract(parse_events_in_range(xml, from, until)).map_err(Failure::text)
}
pub fn events_from_report(xml: &str) -> Vec<Meeting> {
    let mut seen = HashSet::new();
    Reply::read(xml)
        .data
        .into_iter()
        .flat_map(|text| crate::mail::meetings_of(&text))
        .filter(|e| seen.insert(dedupe_key(e)))
        .collect()
}
