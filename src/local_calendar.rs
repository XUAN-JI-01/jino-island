//! Editable local events. The on-disk format uses Unix seconds and an exclusive end.
use crate::mail::Meeting;
use chrono::{DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone};
use serde::Serialize;
use serde_json::Value;
use std::{fs, io::ErrorKind, path::PathBuf};

#[derive(Clone)]
pub(crate) struct Entry {
    pub event: Meeting,
    pub reminder: Option<u32>,
}

#[derive(Default)]
pub(crate) struct Draft {
    pub uid: Option<String>,
    pub title: String,
    pub start_date: String,
    pub start_time: String,
    pub end_date: String,
    pub end_time: String,
    pub all_day: bool,
    pub reminder: Option<u32>,
    pub error: String,
    pub focused: bool,
    pub confirm_delete: bool,
    pub picker: Option<crate::calendar_editor::Picker>,
}

impl Draft {
    fn with_times(start: NaiveDateTime, end: NaiveDateTime) -> Self {
        let date = |when: NaiveDateTime| when.date().to_string();
        let clock = |when: NaiveDateTime| when.format("%H:%M").to_string();
        Self {
            start_date: date(start),
            start_time: clock(start),
            end_date: date(end),
            end_time: clock(end),
            ..Self::default()
        }
    }

    pub fn new(day: NaiveDate) -> Self {
        let now = Local::now();
        let start = if now.date_naive() == day {
            (now + Duration::minutes(30)).naive_local()
        } else {
            day.and_hms_opt(9, 0, 0).unwrap()
        };
        Self {
            reminder: Some(15),
            ..Self::with_times(start, start + Duration::hours(1))
        }
    }

    pub fn edit(entry: &Entry) -> Self {
        let event = &entry.event;
        // Midnight at the exclusive end belongs to the next day, outside the editor's range.
        let last = event.end.unwrap_or_else(|| event.start + 3600) - i64::from(event.all_day);
        let wall_time = |seconds| {
            Local
                .timestamp_opt(seconds, 0)
                .single()
                .unwrap()
                .naive_local()
        };
        Self {
            uid: Some(event.uid.clone()),
            title: event.title.clone(),
            reminder: entry.reminder,
            all_day: event.all_day,
            ..Self::with_times(wall_time(event.start), wall_time(last))
        }
    }

    fn period(&self) -> Result<(DateTime<Local>, DateTime<Local>), String> {
        fn day(input: &str) -> Result<NaiveDate, String> {
            NaiveDate::parse_from_str(input.trim(), "%Y-%m-%d").map_err(|_| {
                crate::tr!(
                    "日期格式：2026-11-03",
                    "Use YYYY-MM-DD, such as 2026-11-03."
                )
                .into()
            })
        }
        fn clock(input: &str) -> Result<NaiveTime, String> {
            NaiveTime::parse_from_str(input.trim(), "%H:%M")
                .map_err(|_| crate::tr!("时间格式：18:30", "Use HH:MM, such as 18:30.").into())
        }
        fn resolve(wall: NaiveDateTime) -> Result<DateTime<Local>, String> {
            Local.from_local_datetime(&wall).single().ok_or_else(|| {
                crate::tr!(
                    "此时间不存在或有歧义，请调整时间",
                    "This local time is ambiguous or unavailable. Choose another time."
                )
                .into()
            })
        }
        let first = day(&self.start_date)?;
        let last = day(&self.end_date)?;
        let (from, until) = if self.all_day {
            let tomorrow = last
                .succ_opt()
                .ok_or(crate::tr!("结束日期无效", "Invalid end date."))?;
            (
                first.and_time(NaiveTime::MIN),
                tomorrow.and_time(NaiveTime::MIN),
            )
        } else {
            (
                first.and_time(clock(&self.start_time)?),
                last.and_time(clock(&self.end_time)?),
            )
        };
        let span = (resolve(from)?, resolve(until)?);
        if span.0 >= span.1 {
            return Err(crate::tr!(
                "结束时间必须晚于开始时间",
                "End time must be after start time."
            )
            .into());
        }
        Ok(span)
    }

    pub fn entry(&self) -> Result<Entry, String> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err(crate::tr!("请填写日程名称", "Enter an event title.").into());
        }
        let (start, end) = self.period()?;
        let uid = self.uid.clone().unwrap_or_else(|| {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            format!("local-{}-{stamp}", std::process::id())
        });
        Ok(Entry::from_times(
            uid,
            title.to_owned(),
            start,
            end.timestamp(),
            self.all_day,
            self.reminder,
        ))
    }
}

impl Entry {
    fn from_times(
        uid: String,
        title: String,
        start: DateTime<Local>,
        end: i64,
        all_day: bool,
        reminder: Option<u32>,
    ) -> Self {
        let event = Meeting {
            uid,
            title,
            all_day,
            start: start.timestamp(),
            end: Some(end),
            at: start.format("%m-%d %H:%M").to_string(),
        };
        Self { event, reminder }
    }

    pub fn reminder_at(&self) -> Option<i64> {
        let lead = Duration::minutes(i64::from(self.reminder?));
        if !self.event.all_day {
            return self.event.start.checked_sub(lead.num_seconds());
        }
        let local_day = Local
            .timestamp_opt(self.event.start, 0)
            .single()?
            .date_naive();
        let morning = local_day.and_hms_opt(9, 0, 0)?;
        Some(Local.from_local_datetime(&morning).earliest()?.timestamp())
    }

    fn from_json(row: Value) -> Result<Self, String> {
        let invalid_time = || {
            crate::tr!(
                "本机日程时间无效",
                "The local calendar file contains an invalid time."
            )
        };
        let start = row["start"].as_i64().ok_or_else(invalid_time)?;
        let end = row["end"].as_i64().ok_or_else(invalid_time)?;
        let local = Local
            .timestamp_opt(start, 0)
            .single()
            .ok_or_else(invalid_time)?;
        if end <= start || DateTime::from_timestamp(end, 0).is_none() {
            return Err(crate::tr!(
                "本机日程结束时间无效",
                "The local calendar file contains an invalid end time."
            )
            .into());
        }
        let required = |key: &str| {
            row[key].as_str().map(String::from).ok_or_else(|| {
                crate::tr!(
                    "本机日程字段缺失",
                    "The local calendar file is missing a required field."
                )
            })
        };
        let lead = row["reminder"].as_u64().and_then(|n| u32::try_from(n).ok());
        Ok(Self::from_times(
            required("uid")?,
            required("title")?,
            local,
            end,
            row["all_day"].as_bool().unwrap_or_default(),
            lead,
        ))
    }
}

pub(crate) fn decode(raw: &[u8]) -> Result<Vec<Entry>, String> {
    let rows: Vec<Value> = serde_json::from_slice(raw).map_err(|_| {
        crate::tr!(
            "本机日程文件无法读取",
            "Couldn't read the local calendar file."
        )
    })?;
    rows.into_iter().map(Entry::from_json).collect()
}

fn calendar_path() -> PathBuf {
    crate::model::config_dir().join("local-calendar.json")
}

pub(crate) fn load() -> Result<Vec<Entry>, String> {
    match fs::read(calendar_path()) {
        Ok(bytes) => decode(&bytes),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err(crate::tr!(
            "无法读取本机日程文件",
            "Couldn't read the local calendar file."
        )
        .into()),
    }
}

// Field order matches earlier releases so an unchanged calendar also round-trips byte-for-byte.
#[derive(Serialize)]
struct SavedEvent<'a> {
    all_day: bool,
    end: Option<i64>,
    reminder: Option<u32>,
    start: i64,
    title: &'a str,
    uid: &'a str,
}

pub(crate) fn save(entries: &[Entry]) -> Result<(), String> {
    let path = calendar_path();
    fs::create_dir_all(path.parent().unwrap())
        .map_err(|_| crate::tr!("无法创建日程目录", "Couldn't create the calendar folder."))?;
    let records: Vec<_> = entries
        .iter()
        .map(|entry| {
            let m = &entry.event;
            SavedEvent {
                uid: &m.uid,
                title: &m.title,
                start: m.start,
                end: m.end,
                all_day: m.all_day,
                reminder: entry.reminder,
            }
        })
        .collect();
    let bytes = serde_json::to_vec(&records)
        .map_err(|_| crate::tr!("日程序列化失败", "Couldn't encode the calendar events."))?;
    crate::model::atomic_write(&path, &bytes).map_err(|_| {
        crate::tr!(
            "日程保存失败，请检查磁盘和文件权限",
            "Couldn't save events. Check disk space and file permissions."
        )
        .into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_calendar_edits_legacy_events_without_replacing_their_ids() {
        let raw =
            br#"[{"uid":"old:1","title":"team","start":0,"end":7200,"reminder":15,"extra":true}]"#;
        let entry = decode(raw).unwrap().pop().unwrap();
        let mut draft = Draft::edit(&entry);
        draft.title = "  新的标题  ".into();
        let saved = draft.entry().unwrap();
        assert_eq!(saved.event.uid, "old:1");
        assert_eq!(saved.event.title, "新的标题");
        assert_eq!(saved.event.start, 0);
        assert_eq!(saved.reminder_at(), Some(-900));
    }

    #[test]
    fn local_calendar_whole_days_use_midnight_and_nine_in_local_time() {
        let mut draft = Draft::new("2028-02-29".parse().unwrap());
        draft.title = "假期".into();
        draft.all_day = true;
        draft.end_date = "2028-03-01".into();
        let entry = draft.entry().unwrap();
        let local = |ts| {
            Local
                .timestamp_opt(ts, 0)
                .unwrap()
                .format("%F %R")
                .to_string()
        };
        assert_eq!(local(entry.event.end.unwrap()), "2028-03-02 00:00");
        assert_eq!(local(entry.reminder_at().unwrap()), "2028-02-29 09:00");
        assert_eq!(Draft::edit(&entry).entry().unwrap().event, entry.event);
    }

    #[test]
    fn local_calendar_rejects_missing_titles_invalid_dates_and_nonpositive_intervals() {
        let mut draft = Draft::new("2026-11-03".parse().unwrap());
        assert!(draft.entry().is_err());
        draft.title = "test".into();
        draft.start_date = "2026-02-29".into();
        assert!(draft.entry().is_err());
        draft.start_date = draft.end_date.clone();
        for time in ["25:01", "10:00", "13:00"] {
            draft.start_time = time.into();
            assert!(draft.entry().is_err());
        }
    }
}
