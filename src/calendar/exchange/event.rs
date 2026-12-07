use super::{invalid, Failure, Node, CAL};
use base64::Engine;
use chrono::{DateTime, Datelike, Duration, NaiveDateTime, Utc};
use std::fmt::Write;
const UTC_FORMAT: &str = "%Y%m%dT%H%M%SZ";
pub(super) fn date(value: &str) -> Result<DateTime<Utc>, Failure> {
    NaiveDateTime::parse_from_str(value, UTC_FORMAT)
        .map(|v| v.and_utc())
        .map_err(|_| invalid())
}
fn ical_escape(s: &str) -> String {
    let mut text = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\r' => {}
            '\n' => text.push_str("\\n"),
            c @ (';' | ',' | '\\') => {
                text.push('\\');
                text.push(c);
            }
            c => text.push(c),
        }
    }
    text
}
fn rule(n: &Node, unlocated: Option<DateTime<Utc>>) -> Result<String, Failure> {
    if !matches!(n.text(CAL, 55), "" | "0" | "1") {
        return Err(Failure::text("暂不支持非公历的重复日程"));
    }
    let kind = n.required(CAL, 28)?;
    let period = match kind {
        "0" => "DAILY",
        "1" => "WEEKLY",
        "2" | "3" => "MONTHLY",
        "5" | "6" => "YEARLY",
        _ => return Err(Failure::text("暂不支持返回的重复日程类型")),
    };
    let mut specs = vec![format!("FREQ={period}")];
    for (key, tag) in [
        ("INTERVAL", 31),
        ("COUNT", 30),
        ("BYMONTHDAY", 33),
        ("BYMONTH", 35),
    ] {
        if let Some(field) = n.child(CAL, tag).filter(|x| !x.value.is_empty()) {
            let number = field
                .value
                .parse::<u32>()
                .ok()
                .filter(|v| *v > 0)
                .ok_or_else(invalid)?;
            specs.push(format!("{key}={number}"));
        }
    }
    if let Some(until) = n.child(CAL, 29).filter(|x| !x.value.is_empty()) {
        specs.push(format!("UNTIL={}", date(&until.value)?.format(UTC_FORMAT)));
    }
    if let Some(field) = n.child(CAL, 32).filter(|x| !x.value.is_empty()) {
        let mut bits = field.value.parse::<u8>().map_err(|_| invalid())?;
        if let Some(at) = unlocated.filter(|_| kind == "1") {
            let mask = |t: DateTime<Utc>| 1u8 << t.weekday().num_days_from_sunday();
            if [at - Duration::hours(12), at + Duration::hours(14)]
                .into_iter()
                .any(|t| mask(t) == bits)
            {
                bits = mask(at);
            }
        }
        let days = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"]
            .into_iter()
            .enumerate()
            .filter_map(|(position, name)| (bits & (1 << position) != 0).then_some(name))
            .collect::<Vec<_>>();
        if days.is_empty() {
            return Err(invalid());
        }
        specs.push(format!("BYDAY={}", days.join(",")));
    }
    if matches!(kind, "3" | "6") {
        match n.required(CAL, 34)?.parse::<u8>().ok() {
            Some(i @ 1..=4) => specs.push(format!("BYSETPOS={i}")),
            Some(5) => specs.push("BYSETPOS=-1".into()),
            _ => return Err(invalid()),
        }
    }
    Ok(format!("RRULE:{}\n", specs.join(";")))
}
struct Clock {
    day: bool,
    seconds: i64,
    zone: Option<String>,
}
impl Clock {
    fn from(data: &str, day: bool, series: bool) -> Result<Self, Failure> {
        let mut result = Self {
            day,
            seconds: 0,
            zone: None,
        };
        if data.is_empty() {
            return Ok(result);
        }
        if data.len() > 256 {
            return Err(invalid());
        }
        let buf = base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|_| invalid())?;
        if buf.len() != 172 {
            return Err(invalid());
        }
        let minutes = |i| i64::from(i32::from_le_bytes(buf[i..i + 4].try_into().unwrap()));
        result.seconds = -60 * (minutes(0) + minutes(84));
        if series && buf[154..156] != [0, 0] {
            return Err(Failure::text("暂不支持含夏令时切换的重复日程"));
        }
        if series && !day && result.seconds != 0 {
            if !(-43_200..=50_400).contains(&result.seconds) || result.seconds % 3600 != 0 {
                return Err(Failure::text("暂不支持此时区的重复日程"));
            }
            result.zone = Some(format!("Etc/GMT{:+}", -result.seconds / 3600));
        }
        Ok(result)
    }
    fn property(&self, name: &str, instant: DateTime<Utc>) -> Result<String, Failure> {
        if !self.day && self.zone.is_none() {
            return Ok(format!("{name}:{}\n", instant.format(UTC_FORMAT)));
        }
        let local = instant
            .checked_add_signed(Duration::seconds(self.seconds))
            .ok_or_else(invalid)?;
        Ok(if self.day {
            format!("{name};VALUE=DATE:{}\n", local.format("%Y%m%d"))
        } else {
            format!(
                "{name};TZID={}:{}\n",
                self.zone.as_deref().unwrap_or("UTC"),
                local.format("%Y%m%dT%H%M%S")
            )
        })
    }
}
fn cancelled(s: &str) -> bool {
    matches!(s, "5" | "7")
}
pub(super) fn event_ics(item: &Node, fallback: &str) -> Result<String, Failure> {
    if cancelled(item.text(CAL, 24)) {
        return Ok(String::new());
    }
    let uid = item
        .child(CAL, 40)
        .map(|f| f.value.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback);
    let start = date(item.required(CAL, 39)?)?;
    let end = date(item.required(CAL, 18)?)?;
    let all_day = item.text(CAL, 6) == "1";
    let recurring = item.child(CAL, 27);
    let zone = item.text(CAL, 5);
    let clock = Clock::from(zone, all_day, recurring.is_some())?;
    let mut ics = String::new();
    let uid_line = format!("BEGIN:VEVENT\nUID:{}\n", ical_escape(uid));
    ics.push_str(&uid_line);
    let title = item.text(CAL, 38);
    let _ = writeln!(ics, "SUMMARY:{}", ical_escape(title));
    ics.push_str(&clock.property("DTSTART", start)?);
    ics.push_str(&clock.property("DTEND", end)?);
    if let Some(r) = recurring {
        ics.push_str(&rule(r, (zone.is_empty() && !all_day).then_some(start))?);
    }
    ics.push_str("END:VEVENT\n");
    if let Some(list) = item.child(CAL, 20) {
        for change in list
            .children
            .iter()
            .filter(|n| (n.page, n.tag) == (CAL, 19))
        {
            let original = date(change.required(CAL, 22)?)?;
            if change.text(CAL, 21) == "1" || cancelled(change.text(CAL, 24)) {
                ics.push_str(&uid_line);
                ics.push_str(&clock.property("DTSTART", original)?);
                ics.push_str("STATUS:CANCELLED\n");
            } else {
                let property =
                    |tag, default| change.child(CAL, tag).map_or(default, |n| n.value.as_str());
                let this_uid = property(40, uid);
                let _ = writeln!(
                    ics,
                    "BEGIN:VEVENT\nUID:{}\nSUMMARY:{}",
                    ical_escape(this_uid),
                    ical_escape(property(38, title))
                );
                let display = Clock::from(
                    property(5, zone),
                    property(6, item.text(CAL, 6)) == "1",
                    false,
                )?;
                let replacement = |tag, otherwise| match change.child(CAL, tag) {
                    Some(field) => date(&field.value),
                    None => Ok(otherwise),
                };
                let until = original
                    .checked_add_signed(end - start)
                    .ok_or_else(invalid)?;
                ics.push_str(&display.property("DTSTART", replacement(39, original)?)?);
                ics.push_str(&display.property("DTEND", replacement(18, until)?)?);
            }
            ics.push_str(&clock.property("RECURRENCE-ID", original)?);
            ics.push_str("END:VEVENT\n");
        }
    }
    Ok(ics)
}
