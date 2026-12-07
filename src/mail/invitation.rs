//! RFC 5545 folded content lines and the subset of VEVENT used by the calendar.
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Meeting {
    pub title: String,
    pub uid: String,
    pub start: i64,
    pub end: Option<i64>,
    pub all_day: bool,
    pub at: String,
}
struct When {
    instant: DateTime<Local>,
    date: bool,
}
impl When {
    fn from_value(raw: &str, params: impl Iterator<Item = impl AsRef<str>>) -> Option<Self> {
        let v = raw.trim();
        let zone = params
            .filter_map(|p| {
                p.as_ref()
                    .split_once('=')
                    .filter(|(name, _)| name.eq_ignore_ascii_case("TZID"))
                    .map(|(_, tz)| tz.trim_matches('"').to_owned())
            })
            .next();
        if let Ok(date) = NaiveDate::parse_from_str(v, "%Y%m%d") {
            return Some(Self {
                instant: date
                    .and_hms_opt(0, 0, 0)?
                    .and_local_timezone(Local)
                    .earliest()?,
                date: true,
            });
        }
        let utc = v.strip_suffix('Z');
        let naive = NaiveDateTime::parse_from_str(utc.unwrap_or(v), "%Y%m%dT%H%M%S").ok()?;
        let instant = if utc.is_some() {
            naive.and_utc().with_timezone(&Local)
        } else if let Some(id) = zone {
            id.parse::<chrono_tz::Tz>()
                .ok()?
                .from_local_datetime(&naive)
                .single()?
                .with_timezone(&Local)
        } else {
            Local.from_local_datetime(&naive).single()?
        };
        Some(Self {
            instant,
            date: false,
        })
    }
}
#[derive(Default)]
struct Invitation {
    start: Option<When>,
    end: Option<When>,
    uid: String,
    caption: String,
    cancelled: bool,
}
fn caption(v: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for c in v.chars() {
        if escaped {
            out.push(if matches!(c, 'n' | 'N') { ' ' } else { c });
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}
impl Invitation {
    fn put(&mut self, name: &str, head: &str, value: &str) {
        let parameters = || head.split(';').skip(1);
        match name {
            _ if name.eq_ignore_ascii_case("DTSTART") => {
                self.start = When::from_value(value, parameters())
            }
            _ if name.eq_ignore_ascii_case("DTEND") => {
                self.end = When::from_value(value, parameters())
            }
            _ if name.eq_ignore_ascii_case("SUMMARY") => self.caption = caption(value),
            _ if name.eq_ignore_ascii_case("UID") => self.uid = value.trim().into(),
            _ if name.eq_ignore_ascii_case("STATUS") => {
                self.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED")
            }
            _ => {}
        }
    }
    fn complete(self) -> Option<Meeting> {
        if self.cancelled {
            return None;
        }
        let When { instant, date } = self.start?;
        let start = instant.timestamp();
        let cutoff = self
            .end
            .map(|stamp| stamp.instant.timestamp())
            .filter(|&end| end > start)
            .or_else(|| {
                if date {
                    Some(
                        instant
                            .date_naive()
                            .succ_opt()?
                            .and_hms_opt(0, 0, 0)?
                            .and_local_timezone(Local)
                            .earliest()?
                            .timestamp(),
                    )
                } else {
                    None
                }
            });
        let fmt = if date {
            crate::tr!("%m-%d 全天", "%b %-d All day")
        } else {
            "%m-%d %H:%M"
        };
        Some(Meeting {
            start,
            end: cutoff,
            at: instant.format(fmt).to_string(),
            all_day: date,
            uid: self.uid,
            title: if self.caption.is_empty() {
                crate::tr!("会议", "Meeting").into()
            } else {
                self.caption
            },
        })
    }
}
pub fn meetings_of(document: &str) -> Vec<Meeting> {
    let mut out = Vec::new();
    let mut record = None;
    let mut nested = 0usize;
    let mut cancelled = false;
    let mut process = |line: &str| {
        let Some((head, value)) = line.split_once(':') else {
            return;
        };
        let name = head.split(';').next().unwrap_or("").trim();
        if name.eq_ignore_ascii_case("BEGIN") {
            if record.is_some() {
                nested += 1;
            } else if value.trim().eq_ignore_ascii_case("VEVENT") {
                record = Some(Invitation::default());
            }
            return;
        }
        if name.eq_ignore_ascii_case("END") {
            if nested != 0 {
                nested -= 1;
            } else if value.trim().eq_ignore_ascii_case("VEVENT") {
                if let Some(item) = record.take().and_then(Invitation::complete) {
                    out.push(item);
                }
            }
            return;
        }
        if nested != 0 {
            return;
        }
        if let Some(invitation) = &mut record {
            invitation.put(name, head, value);
        } else if name.eq_ignore_ascii_case("METHOD") && value.trim().eq_ignore_ascii_case("CANCEL")
        {
            cancelled = true;
        }
    };
    let mut unfolded = String::new();
    for line in document.lines() {
        if let Some(fragment) = line.strip_prefix([' ', '\t']) {
            unfolded.push_str(fragment);
        } else {
            process(&unfolded);
            unfolded.clear();
            unfolded.push_str(line);
        }
    }
    process(&unfolded);
    if cancelled {
        out.clear();
    }
    out
}
pub fn meeting_of(calendar: &str) -> Option<Meeting> {
    meetings_of(calendar).into_iter().next()
}
