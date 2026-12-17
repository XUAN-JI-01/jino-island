//! Opt-in foreground accounting. No titles, paths or raw activity log.
use crate::{
    paint::{Card, H},
    theme::{self, W},
};
use chrono::{Duration as Span, Local, NaiveDate};
use eframe::egui;
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};
type Day = BTreeMap<String, u64>;
type History = BTreeMap<NaiveDate, Day>;
#[derive(Default)]
pub(crate) struct Usage {
    days: History,
    sample: Option<(Instant, NaiveDate, Option<String>)>,
    loaded: bool,
    dirty: bool,
    written: Option<Instant>,
    pub open: bool,
    week: bool,
    offset: usize,
    confirm: bool,
    failed: bool,
}
fn store() -> std::path::PathBuf {
    crate::model::config_dir().join("screen-time.json")
}
fn stamp(n: u64) -> String {
    if n >= 3600 {
        format!("{} h {:02} min", n / 3600, n / 60 % 60)
    } else if n >= 60 {
        format!("{} min", n / 60)
    } else {
        format!("{n} s")
    }
}
impl Usage {
    #[cfg(test)]
    pub(crate) fn demo(&mut self) {
        self.loaded = true;
        self.open = true;
        let today = Local::now().date_naive();
        self.sample = Some((Instant::now(), today, None));
        for (i, m) in [84, 126, 59, 104, 48, 72, 82].into_iter().enumerate() {
            let day = self.days.entry(today - Span::days(i as i64)).or_default();
            for (app, n) in [("Code", m), ("Edge", 44), ("Paint", 21), ("Notepad", 15)] {
                day.insert(app.into(), n * 60);
            }
        }
    }
    fn retain(&mut self, today: NaiveDate) {
        let n = self.days.len();
        self.days
            .retain(|d, _| *d <= today && *d > today - Span::days(7));
        self.dirty |= self.days.len() != n;
    }
    fn record(&mut self, now: Instant, day: NaiveDate, current: Option<String>) {
        if let Some((then, date, Some(name))) = self.sample.replace((now, day, current)) {
            let secs = now.saturating_duration_since(then).as_secs();
            if date == day && (1..=10).contains(&secs) {
                let v = self.days.entry(day).or_default().entry(name).or_default();
                *v = v.saturating_add(secs).min(86400);
                self.dirty = true;
            }
        }
        self.retain(day);
    }
    fn flush(&mut self) {
        if !self.dirty {
            return;
        }
        self.written = Some(Instant::now());
        self.failed = serde_json::to_vec(&self.days)
            .ok()
            .is_none_or(|bytes| crate::model::atomic_write(&store(), &bytes).is_err());
        self.dirty = self.failed;
    }
    pub fn tick(&mut self, on: bool, locked: bool, ctx: &egui::Context) {
        if !on {
            if self.sample.take().is_some() {
                self.flush();
            }
            return;
        }
        let now = Instant::now();
        if locked {
            if self.sample.take().is_some() {
                self.flush();
            }
            return;
        }
        if self
            .sample
            .as_ref()
            .is_some_and(|s| now.duration_since(s.0) < Duration::from_secs(2))
        {
            return;
        }
        ctx.request_repaint_after(Duration::from_secs(2));
        if !self.loaded {
            self.days = std::fs::read(store())
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok())
                .unwrap_or_default();
            self.loaded = true;
        }
        #[cfg(windows)]
        let name = if crate::system::idle_seconds() >= 300. {
            None
        } else {
            crate::system::active_executable()
        };
        #[cfg(not(windows))]
        let name = None;
        self.record(now, Local::now().date_naive(), name);
        if self
            .written
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(60))
        {
            self.flush();
        }
    }
    pub fn options(&mut self, ui: &mut egui::Ui) {
        if self.failed {
            ui.colored_label(
                ui.visuals().error_fg_color,
                crate::tr!("使用时间未能保存", "Could not save usage"),
            );
        }
        if self.loaded || store().is_file() {
            ui.horizontal(|ui| {
                if ui
                    .button(if self.confirm {
                        crate::tr!("确认清除", "Confirm")
                    } else {
                        crate::tr!("清除使用记录", "Clear usage")
                    })
                    .clicked()
                {
                    if self.confirm {
                        self.loaded = true;
                        self.days.clear();
                        self.sample = None;
                        self.dirty = true;
                        self.flush();
                    }
                    self.confirm = !self.confirm;
                }
                if self.confirm && ui.button(crate::tr!("取消", "Cancel")).clicked() {
                    self.confirm = false;
                }
            });
        }
    }
    fn total(&self, day: NaiveDate) -> u64 {
        self.days.get(&day).map_or(0, |d| d.values().sum())
    }
    pub fn today(&self) -> String {
        stamp(self.total(Local::now().date_naive()))
    }
    pub fn draw(&mut self, c: &Card, on: bool) -> bool {
        if !on {
            c.centered_text(
                209.,
                69.,
                crate::tr!("屏幕使用时间", "Screen time"),
                16.,
                W::Semibold,
                theme::WHITE,
                H::Center,
            );
            c.centered_text(
                209.,
                92.,
                crate::tr!(
                    "在健康设置中开启后，记录前台应用的使用时长",
                    "Enable in Health settings to track active apps"
                ),
                11.,
                W::Regular,
                theme::GRAY,
                H::Center,
            );
            c.centered_text(
                209.,
                120.,
                crate::tr!("前往设置", "Settings"),
                12.,
                W::Semibold,
                theme::CYAN,
                H::Center,
            );
            return c.hit(156., 106., 106., 28., "usage-enable").clicked();
        }
        let today = Local::now().date_naive();
        c.instrument(26., 21., 150., 134., theme::CYAN, false, false);
        c.instrument(181., 21., 207., 134., theme::CYAN, false, false);
        let mut rows = Day::new();
        let mut daily = [0u64; 7];
        for (i, total) in daily.iter_mut().enumerate() {
            let date = today - Span::days(6 - i as i64);
            *total = self.total(date);
            if self.week || i == 6 {
                if let Some(d) = self.days.get(&date) {
                    for (name, n) in d {
                        *rows.entry(name.clone()).or_default() += n;
                    }
                }
            }
        }
        let sum = rows.values().sum();
        for (i, text) in [crate::tr!("今天", "Today"), crate::tr!("近七天", "7 days")]
            .iter()
            .enumerate()
        {
            let x = 32. + i as f32 * 58.;
            let selected = self.week == (i == 1);
            if selected {
                c.fill(
                    x,
                    27.,
                    56.,
                    19.,
                    9.5,
                    crate::paint::alpha(theme::CYAN, 0.17),
                );
            }
            c.centered_text(
                x + 28.,
                36.5,
                text,
                10.,
                W::Semibold,
                if selected { theme::CYAN } else { theme::GRAY },
                H::Center,
            );
            if c.hit(x, 27., 56., 19., ("usage-range", i)).clicked() {
                self.week = i == 1;
                self.offset = 0;
            }
        }
        c.centered_text(36., 66., &stamp(sum), 19., W::Bold, theme::WHITE, H::Left);
        let max = (*daily.iter().max().unwrap()).max(1) as f32;
        for (i, n) in daily.into_iter().enumerate() {
            let x = 40. + i as f32 * 19.;
            let h = (n as f32 / max * 41.).max(2.);
            c.fill(
                x,
                132. - h,
                10.,
                h,
                4.,
                if i == 6 {
                    theme::CYAN
                } else {
                    crate::paint::alpha(theme::CYAN, 0.34)
                },
            );
            let date = today - Span::days(6 - i as i64);
            c.centered_text(
                x + 5.,
                143.,
                &date.format("%d").to_string(),
                9.,
                W::Regular,
                theme::GRAY,
                H::Center,
            );
            c.hit(x - 3., 88., 16., 58., ("usage-day", i))
                .on_hover_text(format!("{date} · {}", stamp(n)));
        }
        let mut rows: Vec<_> = rows.into_iter().collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.1));
        let hit = c.hit(188., 25., 193., 126., "usage-list");
        if hit.hovered() {
            let dy = c.ui.input(|i| i.raw_scroll_delta.y);
            if dy < 0. {
                self.offset += 1;
            } else if dy > 0. {
                self.offset = self.offset.saturating_sub(1);
            }
        }
        self.offset = self.offset.min(rows.len().saturating_sub(4));
        if rows.is_empty() {
            c.centered_text(
                283.,
                85.,
                crate::tr!("等待使用记录", "No usage yet"),
                11.,
                W::Regular,
                theme::GRAY,
                H::Center,
            );
        }
        for (i, (name, n)) in rows.iter().skip(self.offset).take(4).enumerate() {
            let y = 38. + i as f32 * 31.;
            c.centered_text(
                190.,
                y,
                &c.fit(name, 11., W::Semibold, 105.),
                11.,
                W::Semibold,
                theme::WHITE,
                H::Left,
            );
            c.centered_text(377., y, &stamp(*n), 10., W::Regular, theme::GRAY, H::Right);
            c.fill(
                190.,
                y + 10.,
                187.,
                3.,
                1.5,
                egui::Color32::from_white_alpha(28),
            );
            c.fill(
                190.,
                y + 10.,
                187. * (*n as f32 / sum.max(1) as f32),
                3.,
                1.5,
                theme::CYAN,
            );
        }
        false
    }
}
impl Drop for Usage {
    fn drop(&mut self) {
        if self.loaded {
            self.flush();
        }
    }
}
#[test]
fn usage_excludes_sleep_idle_and_old_days() {
    let mut u = Usage::default();
    let now = Instant::now();
    let day = Local::now().date_naive();
    u.days.insert(day - Span::days(7), Day::new());
    u.record(now, day, Some("test".into()));
    u.record(now + Duration::from_secs(3), day, None);
    u.record(now + Duration::from_secs(6), day, Some("other".into()));
    u.record(now + Duration::from_secs(160), day, None);
    assert_eq!(u.days.len(), 1);
    assert_eq!(u.total(day), 3);
}
