use super::{calendar, mail, App, Env};
use chrono::{Datelike, Local, NaiveDate, NaiveTime};
use eframe::egui::Color32;
use std::collections::{BTreeMap, HashMap};
pub(crate) struct State {
    pub day: NaiveDate,
    pub month: NaiveDate,
    pub show_ended: bool,
    pub first: usize,
    pub focus: Option<String>,
    pub scroll_to_focus: bool,
    pub events: Vec<mail::Meeting>,
    pub loaded: Option<NaiveDate>,
    pub loading: bool,
    pub warning: String,
    pub error: String,
}
impl Default for State {
    fn default() -> Self {
        let day = Local::now().date_naive();
        Self {
            month: calendar::month_start(day),
            day,
            show_ended: false,
            first: 0,
            focus: None,
            scroll_to_focus: false,
            events: vec![],
            loaded: None,
            loading: false,
            warning: String::new(),
            error: String::new(),
        }
    }
}
fn local_time(ts: i64) -> Option<chrono::DateTime<Local>> {
    Some(chrono::DateTime::from_timestamp(ts, 0)?.with_timezone(&Local))
}
pub(super) fn event_day(event: &mail::Meeting) -> Option<NaiveDate> {
    Some(local_time(event.start)?.date_naive())
}
pub(super) fn event_days(event: &mail::Meeting) -> Option<(NaiveDate, NaiveDate)> {
    let start = event_day(event)?;
    let last = event
        .end
        .and_then(|ts| ts.checked_sub(1))
        .and_then(local_time)
        .map(|ts| ts.date_naive())
        .unwrap_or(start);
    Some((start, start.max(last)))
}
pub(crate) fn has_ended(event: &mail::Meeting, now: i64) -> bool {
    let end = event.end.or_else(|| {
        if !event.all_day {
            return None;
        }
        Some(
            event_day(event)?
                .succ_opt()?
                .and_time(NaiveTime::MIN)
                .and_local_timezone(Local)
                .earliest()?
                .timestamp(),
        )
    });
    now >= end.unwrap_or_else(|| event.start.saturating_add(60))
}
pub(super) fn calendar_today(env: &Env) -> NaiveDate {
    env.today
        .parse()
        .unwrap_or_else(|_| Local::now().date_naive())
}
pub(super) fn calendar_now(env: &Env) -> i64 {
    env.clock
        .parse::<NaiveTime>()
        .ok()
        .and_then(|time| {
            calendar_today(env)
                .and_time(time)
                .and_local_timezone(Local)
                .earliest()
        })
        .unwrap_or_else(Local::now)
        .timestamp()
}
pub(super) fn short_weekday(day: NaiveDate) -> &'static str {
    const DAYS: [(&str, &str); 7] = [
        ("周一", "Mon"),
        ("周二", "Tue"),
        ("周三", "Wed"),
        ("周四", "Thu"),
        ("周五", "Fri"),
        ("周六", "Sat"),
        ("周日", "Sun"),
    ];
    let day = DAYS[day.weekday().num_days_from_monday() as usize];
    if crate::locale::is_english() {
        day.1
    } else {
        day.0
    }
}
pub(super) fn event_time(event: &mail::Meeting, day: NaiveDate) -> String {
    if event.all_day {
        return crate::tr!("全天", "All day").to_string();
    }
    match local_time(event.start) {
        Some(start) if start.date_naive() == day => start.format("%H:%M").to_string(),
        _ => crate::tr!("跨天", "Multi-day").to_string(),
    }
}
pub(super) fn event_status(event: &mail::Meeting, now: i64, today: NaiveDate) -> String {
    let seconds = event.start.saturating_sub(now);
    if seconds <= 0 {
        return match event.end {
            Some(end) if end <= now => crate::tr!("已结束", "Ended"),
            Some(_) => crate::tr!("进行中", "In progress"),
            None => crate::tr!("已开始", "Started"),
        }
        .into();
    }
    if event_day(event) != Some(today) {
        return crate::tr!("待开始", "Upcoming").into();
    }
    match seconds {
        1..=59 => crate::tr!("即将开始", "Starting soon").into(),
        60..=3599 => {
            crate::tr!("{n} 分钟后","In {n} min";n=seconds.div_euclid(60)+i64::from(seconds%60!=0))
        }
        _ => {
            crate::tr!("{n} 小时后","In {n} hr";n=seconds.div_euclid(3600)+i64::from(seconds%3600!=0))
        }
    }
}
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Source<'a> {
    Local,
    Mail(&'a str),
    Calendar(Option<calendar::Provider>),
}
impl Source<'_> {
    pub(super) fn icon_key(self) -> &'static str {
        match self {
            Self::Mail(_) => "mail",
            Self::Local => "local",
            Self::Calendar(p) => p.map(calendar::Provider::key).unwrap_or("calendar"),
        }
    }
    pub(super) fn label(self) -> String {
        match self {
            Self::Calendar(source) => source
                .map(calendar::Provider::label)
                .unwrap_or(crate::tr!("工作日历", "Work calendar"))
                .into(),
            Self::Local => crate::tr!("本机日程", "Local event").into(),
            Self::Mail(id) => crate::tr!("邮件 · {id}","Email · {id}";),
        }
    }
    pub(super) fn color(self) -> Color32 {
        use calendar::Provider::*;
        let [r, g, b] = match self {
            Self::Local | Self::Calendar(Some(WeCom)) => [105, 208, 157],
            Self::Calendar(Some(DingTalk)) => [77, 192, 242],
            Self::Calendar(Some(ICloud)) => [255, 105, 97],
            Self::Mail(_) => [199, 168, 255],
            Self::Calendar(_) => [112, 162, 255],
        };
        Color32::from_rgb(r, g, b)
    }
}
pub(crate) fn marker_colors(sources: &[Source<'_>]) -> Vec<Color32> {
    let mut colors = Vec::with_capacity(3);
    for color in sources.iter().map(|s| s.color()) {
        if !colors.contains(&color) {
            colors.push(color);
            if colors.len() == 3 {
                break;
            }
        }
    }
    colors
}
pub(crate) struct Entry<'a> {
    pub sources: Vec<Source<'a>>,
    pub event: &'a mail::Meeting,
}
pub(super) fn entry_key(event: &mail::Meeting) -> String {
    if !event.uid.is_empty() {
        return calendar::dedupe_key(event);
    }
    format!("{}|{}", event.start, event.title.trim())
}
fn group<'a>(stream: impl IntoIterator<Item = (&'a mail::Meeting, Source<'a>)>) -> Vec<Entry<'a>> {
    let mut collected = HashMap::new();
    for (event, source) in stream {
        let entry = collected.entry(entry_key(event)).or_insert_with(|| Entry {
            event,
            sources: Vec::with_capacity(1),
        });
        if !entry.sources.contains(&source) {
            entry.sources.push(source);
        }
    }
    let mut sorted: Vec<_> = collected.into_values().collect();
    sorted.sort_by_key(|entry| {
        let e = entry.event;
        (!e.all_day, e.start, &e.title, &e.uid)
    });
    sorted
}
pub(super) fn featured_index(
    entries: &[Entry<'_>],
    focus: Option<&str>,
    now: i64,
) -> Option<usize> {
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.event.all_day && !has_ended(e.event, now))
        .min_by_key(|(_, entry)| {
            let focused = focus.is_some_and(|key| key == entry_key(entry.event));
            (!focused, entry.event.start > now, entry.event.start)
        })
        .map(|(id, _)| id)
}
impl App {
    pub(crate) fn work_event_iter(
        &self,
        requested: Option<NaiveDate>,
    ) -> impl Iterator<Item = (&mail::Meeting, Option<calendar::Provider>)> {
        let historical = &self.calendar;
        let single = if historical.feeds.is_empty() {
            if requested.is_some() && historical.view.loaded == requested {
                historical.view.events.as_slice()
            } else {
                &historical.events
            }
        } else {
            &[]
        };
        let source = historical.config.as_ref().map(|c| c.provider);
        single
            .iter()
            .map(move |event| (event, source))
            .chain(historical.feeds.iter().flat_map(move |feed| {
                let source = Some(feed.config.provider);
                let cache = if requested.is_some() && feed.month.loaded == requested {
                    &feed.month.events
                } else {
                    &feed.events
                };
                cache.iter().map(move |event| (event, source))
            }))
    }
    pub(crate) fn calendar_work_events(
        &self,
        month: Option<NaiveDate>,
    ) -> Vec<(&mail::Meeting, Option<calendar::Provider>)> {
        self.work_event_iter(month).collect()
    }
    pub(super) fn calendar_sources(
        &self,
        month: NaiveDate,
    ) -> impl Iterator<Item = (&mail::Meeting, Source<'_>)> {
        let calendars = self
            .work_event_iter(Some(month))
            .map(|(e, p)| (e, Source::Calendar(p)));
        let inbox = self.mail.recent.iter().filter_map(|message| {
            let e = message.meeting.as_ref()?;
            (!self.mail_event_ignored(e)).then_some((e, Source::Mail(message.account.as_str())))
        });
        calendars.chain(inbox).chain(
            self.calendar
                .local
                .iter()
                .map(|e| (&e.event, Source::Local)),
        )
    }
    pub(crate) fn calendar_entries(&self, date: NaiveDate) -> Vec<Entry<'_>> {
        group(
            self.calendar_sources(calendar::month_start(date))
                .filter(|(e, _)| event_days(e).is_some_and(|(a, b)| (a..=b).contains(&date))),
        )
    }
    pub(super) fn calendar_upcoming_entries(
        &self,
        day: NaiveDate,
        today: NaiveDate,
        now: i64,
    ) -> Vec<(NaiveDate, Entry<'_>)> {
        let from_month = calendar::month_start(day);
        let active = self
            .work_event_iter(None)
            .filter(|(e, _)| event_day(e).is_some_and(|d| calendar::month_start(d) != from_month))
            .map(|(e, p)| (e, Source::Calendar(p)));
        let mut ordered: Vec<_> = group(
            self.calendar_sources(calendar::month_start(day))
                .chain(active)
                .filter(|(e, _)| {
                    !has_ended(e, now) && event_day(e).is_some_and(|d| d > day && d >= today)
                }),
        )
        .into_iter()
        .filter_map(|entry| Some((event_day(entry.event)?, entry)))
        .collect();
        ordered.sort_by_key(|(_, item)| item.event.start);
        ordered
    }
    pub(super) fn agenda_entries(&self, today: NaiveDate) -> Vec<(NaiveDate, Entry<'_>)> {
        let month = self.calendar.view.month;
        let from = month.max(today);
        let thru = month
            .checked_add_months(chrono::Months::new(1))
            .and_then(|next| next.pred_opt())
            .unwrap_or(NaiveDate::MAX);
        let mut by_day = BTreeMap::<_, Vec<_>>::new();
        for (event, source) in self.calendar_sources(month) {
            if let Some((first, last)) = event_days(event) {
                for day in from
                    .max(first)
                    .iter_days()
                    .take_while(|day| *day <= thru.min(last))
                {
                    by_day.entry(day).or_default().push((event, source));
                }
            }
        }
        by_day
            .into_iter()
            .flat_map(|(day, items)| group(items).into_iter().map(move |entry| (day, entry)))
            .collect()
    }
}
