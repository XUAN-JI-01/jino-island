use super::{atomic_write, config_dir};
use chrono::{Datelike, NaiveDate};
use std::{fmt::Write, fs};

pub const REPEAT_ALL: u8 = 127;
pub const REPEAT_WORKDAYS: u8 = 31;
pub const REPEAT_WEEKEND: u8 = 96;
pub const WEEKDAY_NAMES: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

pub(crate) fn weekday_names() -> &'static [&'static str; 7] {
    if crate::locale::is_english() {
        &["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    } else { &WEEKDAY_NAMES }
}

fn day_mask(date: &str) -> u8 {
    date.get(..10).and_then(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").ok())
        .map_or(0, |d| 1 << d.weekday().num_days_from_monday())
}

fn repeat_text(days: u8, concise: bool) -> String {
    match days & REPEAT_ALL {
        0 if concise => String::new(),
        0 => crate::tr!("不重复", "Does not repeat").into(),
        REPEAT_ALL => crate::tr!("每天", "Daily").into(),
        REPEAT_WORKDAYS => crate::tr!("工作日", "Weekdays").into(),
        REPEAT_WEEKEND => crate::tr!("周末", "Weekends").into(),
        bits => {
            let (prefix, separator) = if concise {
                (crate::tr!("周", ""), crate::tr!("", "/"))
            } else { (crate::tr!("每周", "Every "), crate::tr!("、", ", ")) };
            let mut text = prefix.to_owned();
            let mut included = false;
            for (index, name) in weekday_names().iter().enumerate() {
                if bits & (1 << index) == 0 { continue; }
                if included { text.push_str(separator); }
                text.push_str(name);
                included = true;
            }
            text
        }
    }
}

pub fn repeat_tag(mask: u8) -> String { repeat_text(mask, true) }
pub fn repeat_label(mask: u8) -> String { repeat_text(mask, false) }

#[derive(Clone, Debug, Default)]
pub struct TodoItem {
    pub text: String,
    pub done_on: Option<String>,
    pub due: Option<String>,
    pub reminded: bool,
    pub repeat: u8,
    pub reminded_on: Option<String>,
}

impl TodoItem {
    pub fn new(text: impl Into<String>) -> Self { Self { text: text.into(), ..Self::default() } }
    pub fn is_repeating(&self) -> bool { self.repeat & REPEAT_ALL > 0 }
    fn scheduled(&self, day: u8) -> bool { !self.is_repeating() || self.repeat & day != 0 }
    pub fn scheduled_on(&self, today: &str) -> bool { self.scheduled(day_mask(today)) }
    pub fn done_for(&self, today: &str) -> bool {
        self.done_on.as_ref().is_some_and(|date| !self.is_repeating() || date == today)
    }
    pub fn toggle(&mut self, today: &str) {
        self.done_on = (!self.done_for(today)).then(|| today.to_owned());
    }
    pub fn reminder_due(&self, now: &str) -> bool {
        let Some(deadline) = &self.due else { return false };
        let today = now.get(..10).unwrap_or("");
        if self.done_for(today) { return false; }
        if !self.is_repeating() { return !self.reminded && now >= deadline.as_str(); }
        deadline.get(11..16).zip(now.get(11..16)).is_some_and(|(alarm, time)| time >= alarm)
            && self.reminded_on.as_deref() != Some(today) && self.scheduled_on(today)
    }
    pub fn mark_reminded(&mut self, now: &str) {
        if self.is_repeating() { self.reminded_on = now.get(..10).map(str::to_owned); }
        else { self.reminded = true; }
    }
    pub fn reminder_text(&self) -> Option<String> {
        self.due.as_ref().map(|due| match self.is_repeating() {
            true => format!("{} {}", repeat_label(self.repeat), due.get(11..16).unwrap_or(due)),
            false => due.clone(),
        })
    }

    fn decode(line: &str) -> Option<Self> {
        let raw = line.trim();
        if raw.is_empty() { return None; }
        let Some((flag, fields)) = raw.split_once('|') else { return Some(Self::new(raw)) };
        let (date, body) = fields.split_once('|')?;
        let repeat = flag.strip_prefix('r').and_then(|value| value.parse::<u8>().ok()).unwrap_or(0) & REPEAT_ALL;
        let (mut due, mut notice) = (None, "");
        let mut text = body.trim();
        if let Some(fields) = text.strip_prefix("@due:") {
            let (stamp, rest) = fields.split_once('|')?;
            (notice, text) = rest.split_once('|')?;
            due = Some(stamp.to_owned());
        }
        if text.is_empty() { return None; }
        Some(Self {
            text: text.to_owned(), due, repeat,
            done_on: (date != "-" && (flag == "x" || repeat != 0)).then(|| date.to_owned()),
            reminded: repeat == 0 && notice == "1",
            reminded_on: (repeat != 0 && notice.len() == 10).then(|| notice.to_owned()),
        })
    }

    fn encode(&self, output: &mut String) {
        let repeat = self.is_repeating();
        if repeat { let _ = write!(output, "r{}", self.repeat & REPEAT_ALL); }
        else { output.push(if self.done_on.is_some() { 'x' } else { 'o' }); }
        let _ = write!(output, "|{}|", self.done_on.as_deref().unwrap_or("-"));
        if let Some(due) = &self.due {
            let sent = if repeat { self.reminded_on.as_deref().unwrap_or("0") }
                else if self.reminded { "1" } else { "0" };
            let _ = write!(output, "@due:{due}|{sent}|");
        }
        output.extend(self.text.chars().map(|ch| if matches!(ch, '\r' | '\n') { ' ' } else { ch }));
        output.push('\n');
    }
}

#[derive(Clone, Debug, Default)]
pub struct TodoList { pub items: Vec<TodoItem> }
impl TodoList {
    pub fn load() -> Self {
        fs::read_to_string(config_dir().join("todo.txt")).map_or_else(|_| Self::default(), |body| Self::parse(&body))
    }
    pub fn parse(text: &str) -> Self { Self { items: text.lines().filter_map(TodoItem::decode).collect() } }
    pub fn serialize(&self) -> String {
        let mut output = String::new();
        for task in &self.items { task.encode(&mut output); }
        output
    }
    pub fn save(&self) {
        let root = config_dir();
        if fs::create_dir_all(&root).is_ok() { let _ = atomic_write(&root.join("todo.txt"), self.serialize().as_bytes()); }
    }
    pub fn done_today(&self, today: &str) -> usize {
        self.items.iter().filter(|task| task.done_on.as_deref() == Some(today)).count()
    }
    pub fn progress(&self, today: &str) -> (usize, usize) {
        let day = day_mask(today);
        self.items.iter().filter(|task| task.scheduled(day)).fold((0, 0), |(done, total), task| {
            (done + usize::from(task.done_for(today)), total + 1)
        })
    }
    pub fn display_order(&self, today: &str) -> Vec<usize> {
        let day = day_mask(today);
        let rank = |task: &TodoItem| usize::from(!task.scheduled(day)) + 2 * usize::from(task.done_for(today));
        let mut sizes = [0; 4];
        for task in &self.items { sizes[rank(task)] += 1; }
        let mut dest = [0, sizes[0], sizes[0] + sizes[1], self.items.len() - sizes[3]];
        let mut order = vec![0; self.items.len()];
        for (index, task) in self.items.iter().enumerate() {
            let cursor = &mut dest[rank(task)];
            order[*cursor] = index;
            *cursor += 1;
        }
        order
    }
}
