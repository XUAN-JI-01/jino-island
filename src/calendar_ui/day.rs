use super::*;
pub(super) enum Action {
    Select(NaiveDate, String),
    Edit(String),
    Ignore(mail::Meeting),
    New,
    Connect,
    Ended,
}
const MUTED: Color32 = Color32::from_rgb(142, 142, 150);
pub(super) fn hint(ui: &mut egui::Ui, entry: &Entry<'_>) {
    ui.label(&entry.event.title);
    ui.label(&entry.event.at);
    ui.label(
        entry
            .sources
            .iter()
            .map(|s| s.label())
            .collect::<Vec<_>>()
            .join(" · "),
    );
}
fn feature(c: &Card, event: &mail::Meeting, date: NaiveDate, now: i64, today: NaiveDate) {
    c.centered_text(
        187.,
        68.,
        &event_time(event, date),
        23.,
        W::Semibold,
        theme::WHITE,
        H::Left,
    );
    let status = event_status(event, now, today);
    let width = 46f32.max(14. + c.text_w(&status, 7.5, W::Semibold));
    let ended = event.end.is_some_and(|until| until <= now);
    c.fill(
        366. - width,
        60.,
        width,
        14.,
        7.,
        if ended {
            theme::BTN
        } else {
            Color32::from_rgb(28, 48, 68)
        },
    );
    c.centered_text(
        366. - width / 2.,
        67.,
        &status,
        7.5,
        W::Semibold,
        if ended { MUTED } else { CALENDAR_ACCENT },
        H::Center,
    );
    if let Some(end) = event
        .end
        .and_then(|ts| chrono::DateTime::from_timestamp(ts, 0))
        .map(|at| at.with_timezone(&chrono::Local))
    {
        let fmt = if end.date_naive() == date {
            "%H:%M"
        } else {
            crate::tr!("%m-%d %H:%M", "%b %-d %H:%M")
        };
        c.centered_text(
            187.,
            110.,
            &crate::tr!("{at} 结束","Ends {at}";at=end.format(fmt)),
            8.4,
            W::Regular,
            MUTED,
            H::Left,
        );
    }
    c.seg((187., 121.), (376., 121.), 0.6, Color32::from_gray(39));
}
struct Row<'a> {
    day: NaiveDate,
    selected_day: NaiveDate,
    entry: &'a Entry<'a>,
    line: Option<usize>,
    focus: Option<&'a str>,
}
impl Row<'_> {
    fn paint(&self, c: &Card, now: i64, today: NaiveDate) -> Option<Action> {
        let item = self.entry.event;
        let key = entry_key(item);
        let focused = self.focus == Some(&key);
        let featured = self.line.is_none();
        let top = self.line.map(|n| 130. + 18.8 * n as f32).unwrap_or(52.);
        let center = if featured { 93. } else { top + 8. };
        let height = if featured { 68. } else { 18.8 };
        let row = c.hit(177., top, 201., height, ("calendar-event", &key));
        if focused || row.hovered() {
            c.fill(
                177.,
                top,
                201.,
                height,
                5.,
                Color32::from_gray(if focused { 29 } else { 20 }),
            );
        }
        let mark_y = if featured {68.} else {center};
        c.seg((180.,top+2.),(180.,top+height-2.),0.7,crate::paint::alpha(CALENDAR_ACCENT,0.28));
        c.circle(180.,mark_y,if featured {2.7} else {1.7},CALENDAR_ACCENT);
        let mut x = if featured {
            feature(c, item, self.day, now, today);
            187.
        } else {
            let another = self.day != self.selected_day;
            let pos = if another { 216. } else { 187. };
            if another {
                c.centered_text(
                    187.,
                    center,
                    &self.day.format("%m/%d").to_string(),
                    8.7,
                    W::Semibold,
                    CALENDAR_ACCENT,
                    H::Left,
                );
            }
            let time = c.fit(&event_time(item, self.day), 8.7, W::Regular, 33.);
            c.centered_text(
                pos,
                center,
                &time,
                8.7,
                W::Regular,
                if focused { CALENDAR_ACCENT } else { MUTED },
                H::Left,
            );
            if another {
                250.
            } else {
                221.
            }
        };
        let size = if featured { 16. } else { 13. };
        let mut icons = Vec::new();
        for &source in &self.entry.sources {
            let tag = source.icon_key();
            if !icons.contains(&tag) {
                source_icon(c, source, x, center - size * 0.5, size);
                x += size + if featured { 5. } else { 2. };
                icons.push(tag);
            }
        }
        let editable = self.entry.sources.contains(&Source::Local);
        let from_mail = self
            .entry
            .sources
            .iter()
            .any(|s| matches!(s, Source::Mail(_)));
        let inset = if editable || from_mail { 352. } else { 371. };
        let font = if featured { 14. } else { 10.2 };
        c.centered_text(
            x + 2.,
            center,
            &c.fit(&item.title, font, W::Semibold, (inset - x - 2.).max(0.)),
            font,
            W::Semibold,
            if has_ended(item, now) {
                MUTED
            } else {
                theme::WHITE
            },
            H::Left,
        );
        let mut result = row
            .on_hover_ui(|ui| hint(ui, self.entry))
            .clicked()
            .then(|| Action::Select(self.day, key.clone()));
        if editable {
            let x = if from_mail { 341. } else { 365. };
            c.centered_text(
                x,
                center,
                crate::tr!("编辑", "Edit"),
                7.5,
                W::Regular,
                CALENDAR_ACCENT,
                H::Center,
            );
            if c.hit(
                x - 11.,
                center - 8.,
                23.,
                16.,
                ("calendar-edit-local", item.uid.as_str()),
            )
            .clicked()
            {
                result = Some(Action::Edit(item.uid.clone()));
            }
        }
        if from_mail {
            let button = c
                .hit(357., center - 8., 18., 16., ("calendar-ignore-mail", key))
                .on_hover_text(crate::tr!(
                    "忽略此邮件日程；可在邮件详情恢复",
                    "Ignore this event. Restore it in the email details."
                ));
            paint::close(
                c,
                366.,
                center,
                3.,
                if button.hovered() {
                    theme::WHITE
                } else {
                    MUTED
                },
            );
            if button.clicked() {
                result = Some(Action::Ignore(item.clone()));
            }
        }
        result
    }
}
fn no_events(
    c: &Card,
    view: &State,
    ended: usize,
    connect: bool,
    upcoming: bool,
) -> Option<Action> {
    let reason = if view.loading {
        crate::tr!("正在获取日程…", "Loading events…")
    } else if !view.error.is_empty() {
        crate::tr!("暂时无法获取日程", "Couldn't load events")
    } else if !view.warning.is_empty() {
        crate::tr!("部分日程未同步", "Some events haven't synced")
    } else if ended > 0 {
        crate::tr!("当天日程已结束", "Today's events have ended")
    } else {
        crate::tr!("当天暂无日程", "No events today")
    };
    c.text(187., 80., reason, 14., W::Semibold, theme::WHITE, H::Left);
    let (add, button) = paint::capsule(
        c,
        187.,
        89.,
        76.,
        20.,
        "calendar-empty-add",
        theme::BTN,
        theme::BTN_HOVER,
    );
    c.stroke(187.,89.,76.,20.,10.,0.8, CALENDAR_ACCENT);
    button.centered_text(
        225.,
        99.,
        crate::tr!("＋ 添加日程", "+ Add event"),
        9.,
        W::Regular,
        theme::WHITE,
        H::Center,
    );
    let mut change = add.clicked().then_some(Action::New);
    if connect {
        c.centered_text(
            325.,
            99.,
            crate::tr!("连接日历", "Connect"),
            9.,
            W::Regular,
            MUTED,
            H::Center,
        );
        if c.hit(287., 89., 76., 20., "calendar-connect").clicked() {
            change = Some(Action::Connect);
        }
    }
    if upcoming {
        c.text(
            187.,
            123.,
            crate::tr!("后续日程", "Upcoming events"),
            8.5,
            W::Semibold,
            CALENDAR_ACCENT,
            H::Left,
        );
    }
    change
}
impl App {
    pub(super) fn paint_day(&mut self, c: &Card, env: &Env, now: i64, today: NaiveDate) {
        c.seg((174.,36.), (174.,182.), 0.7, crate::paint::alpha(theme::GRAY,0.28));
        let day = self.calendar.view.day;
        let day_name = if today == day {
            crate::tr!("今天", "Today")
        } else {
            short_weekday(day)
        };
        c.text(
            187.,
            44.,
            &format!(
                "{day_name} · {}",
                day.format(crate::tr!("%-m月%-d日", "%b %-d"))
            ),
            8.8,
            W::Semibold,
            CALENDAR_ACCENT,
            H::Left,
        );
        let should_reveal = c.live && std::mem::take(&mut self.calendar.view.scroll_to_focus);
        let view = &self.calendar.view;
        let focus = view.focus.as_deref();
        let mut rows = self.calendar_entries(day);
        let ended = rows
            .iter()
            .filter(|entry| has_ended(entry.event, now))
            .count();
        if !view.show_ended {
            rows.retain(|entry| !has_ended(entry.event, now));
        }
        rows.sort_by_key(|entry| {
            (
                has_ended(entry.event, now),
                !entry.event.all_day,
                entry.event.start,
            )
        });
        let pinned = featured_index(&rows, focus, now);
        let later = self.calendar_upcoming_entries(day, today, now);
        let remaining = rows
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != pinned)
            .map(|(_, entry)| (day, entry))
            .chain(later.iter().map(|(day, e)| (*day, e)));
        let count = rows.len() + later.len() - usize::from(pinned.is_some());
        let first = if should_reveal {
            remaining
                .clone()
                .position(|(_, entry)| focus.is_some_and(|id| id == entry_key(entry.event)))
                .unwrap_or(0)
        } else {
            view.first
        };
        let first = first.min(count.saturating_sub(DAY_ROWS));
        let mut action = None;
        if let Some(index) = pinned {
            action = Row {
                day,
                selected_day: day,
                entry: &rows[index],
                line: None,
                focus,
            }
            .paint(c, now, today);
        } else if rows.is_empty() {
            action = no_events(
                c,
                view,
                ended,
                self.calendar_configs().is_empty(),
                !later.is_empty(),
            );
        } else {
            c.centered_text(
                274.,
                76.,
                crate::tr!("暂无待开始的定时日程", "No upcoming timed events"),
                11.,
                W::Regular,
                theme::GRAY,
                H::Center,
            );
        }
        let sliding=c.shifted(0.,c.scroll_lead("day-rows",first,12.));
        for (index, (date, entry)) in remaining.skip(first).take(DAY_ROWS).enumerate() {
            let next = Row {
                day: date,
                selected_day: day,
                line: Some(index),
                entry,
                focus,
            }
            .paint(&sliding, now, today);
            if next.is_some() {
                action = next;
            }
        }
        if ended != 0 {
            let sign = if view.show_ended { "-" } else { "+" };
            c.centered_text(
                248.,
                44.,
                &crate::tr!("{sign} 已结束 {ended}","{sign} Ended {ended}";),
                8.,
                W::Regular,
                MUTED,
                H::Left,
            );
            if c.hit(242., 34., 76., 18., "calendar-toggle-ended")
                .clicked()
            {
                action = Some(Action::Ended);
            }
        }
        if count > DAY_ROWS {
            let begin = first + 1;
            let end = count.min(first + DAY_ROWS);
            c.text(
                376.,
                208.,
                &crate::tr!("列表 {begin}–{end} / {count}","List {begin}–{end} / {count}";),
                7.,
                W::Regular,
                MUTED,
                H::Right,
            );
        }
        self.calendar.view.first = first;
        match action {
            Some(Action::Select(chosen, key)) => {
                if chosen != day {
                    self.select_calendar_day(chosen);
                    self.calendar.view.scroll_to_focus = true;
                }
                self.calendar.view.focus = Some(key);
            }
            Some(Action::Ended) => {
                let view = &mut self.calendar.view;
                view.show_ended = !view.show_ended;
                view.first = 0;
            }
            Some(Action::Edit(uid)) => self.open_calendar_editor(Some(&uid)),
            Some(Action::Ignore(event)) => self.toggle_mail_event(&event),
            Some(Action::New) => self.open_calendar_editor(None),
            Some(Action::Connect) => {
                self.settings_tab = 8;
                self.calendar.form.show_add_dialog();
                self.open_settings();
            }
            None => {}
        }
    }
}
