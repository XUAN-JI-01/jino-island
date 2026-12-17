use super::*;
pub(super) enum Action {
    Select(NaiveDate, String),
    Edit(String),
    Ignore(mail::Meeting),
    New,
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
        let center = 82. + self.line.unwrap_or(0) as f32 * 20.;
        let row = c.hit(36., center - 10., 154., 20., ("calendar-event", &key));
        if focused || row.hovered() {
            c.fill(
                36.,
                center - 9.,
                154.,
                18.,
                6.,
                paint::alpha(CALENDAR_ACCENT, 0.16),
            );
        }
        let another = self.day != self.selected_day;
        let time = if another {
            self.day.format("%m/%d").to_string()
        } else {
            event_time(item, self.day)
        };
        let font = if featured { 10.5 } else { 10. };
        let color = if featured || focused {
            CALENDAR_ACCENT
        } else {
            theme::GRAY
        };
        c.centered_text(
            38.,
            center,
            &c.fit(&time, 9., W::Semibold, 33.),
            9.,
            W::Semibold,
            color,
            H::Left,
        );
        let mut x = 72.;
        if let Some(&source) = self.entry.sources.first() {
            source_icon(c, source, x, center - 5.5, 11.);
            x += 14.;
        }
        let editable = self.entry.sources.contains(&Source::Local);
        let from_mail = self
            .entry
            .sources
            .iter()
            .any(|s| matches!(s, Source::Mail(_)));
        let inset = 190. - if editable { 24. } else { 0. } - if from_mail { 18. } else { 0. };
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
            .on_hover_ui(|ui| {
                hint(ui, self.entry);
                ui.label(format!(
                    "{} · {}",
                    event_time(item, self.day),
                    event_status(item, now, today)
                ));
            })
            .clicked()
            .then(|| Action::Select(self.day, key.clone()));
        if editable {
            let x = if from_mail { 160. } else { 178. };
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
                .hit(172., center - 8., 18., 16., ("calendar-ignore-mail", key))
                .on_hover_text(crate::tr!(
                    "忽略此邮件日程；可在邮件详情恢复",
                    "Ignore this event. Restore it in the email details."
                ));
            paint::close(
                c,
                181.,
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
fn no_events(c: &Card, view: &State, ended: usize, upcoming: bool) {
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
    let y = if upcoming { 82. } else { 117. };
    c.centered_text(
        38.,
        y,
        &c.fit(reason, 10., W::Regular, 149.),
        10.,
        W::Regular,
        MUTED,
        H::Left,
    );
}
impl App {
    pub(super) fn paint_day(&mut self, c: &Card, now: i64, today: NaiveDate) {
        let day = self.calendar.view.day;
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
        let start_row = usize::from(pinned.is_some() || rows.is_empty());
        let capacity = DAY_ROWS + 1 - start_row;
        let first = first.min(count.saturating_sub(capacity));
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
            no_events(c, view, ended, !later.is_empty());
        }
        let sliding = c.shifted(0., c.scroll_lead("day-rows", first, 2.));
        for (index, (date, entry)) in remaining.skip(first).take(capacity).enumerate() {
            let next = Row {
                day: date,
                selected_day: day,
                line: Some(start_row + index),
                entry,
                focus,
            }
            .paint(&sliding, now, today);
            if next.is_some() {
                action = next;
            }
        }
        let width = if ended == 0 { 154. } else { 95. };
        let (add, button) = paint::capsule(
            c,
            36.,
            180.,
            width,
            22.,
            "calendar-add-local",
            Color32::from_white_alpha(22),
            Color32::from_white_alpha(38),
        );
        button.seg((46., 191.), (54., 191.), 1.3, CALENDAR_ACCENT);
        button.seg((50., 187.), (50., 195.), 1.3, CALENDAR_ACCENT);
        button.centered_text(
            61.,
            191.,
            crate::tr!("添加日程", "Add event"),
            10.,
            W::Semibold,
            theme::WHITE,
            H::Left,
        );
        if add.clicked() {
            action = Some(Action::New);
        }
        if ended != 0 {
            let sign = if view.show_ended { "−" } else { "+" };
            let label = crate::tr!("{sign} 已结束 {ended}", "{sign} Ended {ended}";);
            c.centered_text(
                162.,
                191.,
                &c.fit(&label, 8., W::Regular, 54.),
                8.,
                W::Regular,
                MUTED,
                H::Center,
            );
            if c.hit(135., 180., 55., 22., "calendar-toggle-ended")
                .clicked()
            {
                action = Some(Action::Ended);
            }
        } else if count > capacity {
            let end = count.min(first + capacity);
            c.centered_text(
                179.,
                191.,
                &format!("{}–{end} / {count}", first + 1),
                8.,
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
            None => {}
        }
    }
}
