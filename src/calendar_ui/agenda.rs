use super::*;
const INK: Color32 = Color32::from_rgb(142, 142, 150);
impl App {
    pub(super) fn agenda_panel(&mut self, c: &Card, today: NaiveDate, now: i64) {
        let month = self.calendar.view.month;
        let step = chrono::Months::new(1);
        let past = month
            .checked_sub_months(step)
            .filter(|m| *m >= calendar::month_start(today));
        for (pick, x, arrow, hint) in [
            (past, 171., "‹", crate::tr!("上个月", "Previous month")),
            (
                month.checked_add_months(step),
                269.,
                "›",
                crate::tr!("下个月", "Next month"),
            ),
        ] {
            let ink = if let Some(date) = pick {
                let button = c
                    .hit(x - 11., 33., 22., 18., ("agenda-month", arrow))
                    .on_hover_text(hint);
                if button.clicked() {
                    self.show_calendar_agenda(date);
                }
                if button.hovered() {
                    theme::WHITE
                } else {
                    theme::GRAY
                }
            } else {
                Color32::from_gray(70)
            };
            c.centered_text(x, 42., arrow, 15., W::Regular, ink, H::Center);
        }
        let label = self
            .calendar
            .view
            .month
            .format(crate::tr!("%Y年%-m月", "%b %Y"))
            .to_string();
        c.centered_text(220., 42., &label, 9.5, W::Regular, theme::GRAY, H::Center);
        c.seg((34., 52.), (378., 52.), 0.6, Color32::from_gray(38));
        let events = self.agenda_entries(today);
        let maximum = events.len().saturating_sub(AGENDA_ROWS);
        let start = self.calendar.agenda_first.min(maximum);
        let shift=c.scroll_lead("agenda",start,12.);
        let mut choose = None;
        let mut prior = None;
        if events.is_empty() {
            let state = &self.calendar.view;
            let text = if state.loading {
                crate::tr!("正在获取日程…", "Loading events…")
            } else if !state.error.is_empty() {
                crate::tr!("暂时无法获取日程", "Couldn't load events")
            } else if !state.warning.is_empty() {
                crate::tr!("部分日程未同步", "Some events haven't synced")
            } else {
                crate::tr!("本月暂无后续日程", "No upcoming events this month")
            };
            c.centered_text(206., 119., text, 12., W::Regular, theme::GRAY, H::Center);
        }
        for (i, (date, entry)) in events.iter().skip(start).take(AGENDA_ROWS).enumerate() {
            let y = AGENDA_TOP + AGENDA_ROW_H * i as f32+shift;
            let center = y + AGENDA_ROW_H * 0.5;
            let head = prior.replace(*date) != Some(*date);
            let item = entry.event;
            let key = entry_key(item);
            let hit = c.hit(34., y, 338., AGENDA_ROW_H, ("agenda-event", date, &key));
            if hit.hovered() {
                c.fill(34., y, 338., AGENDA_ROW_H, 5., theme::CARD);
            }
            if i != 0 {
                c.seg(
                    (if head { 36. } else { 134. }, y),
                    (369., y),
                    0.6,
                    Color32::from_gray(if head { 43 } else { 34 }),
                );
            }
            if head {
                let day = date.format(crate::tr!("%-m月%-d日", "%b %-d")).to_string();
                let (weekday, color) = if *date == today {
                    (crate::tr!("今天", "Today"), CALENDAR_ACCENT)
                } else {
                    (short_weekday(*date), INK)
                };
                c.centered_text(41., center, &day, 10.3, W::Semibold, theme::WHITE, H::Left);
                c.centered_text(102., center, weekday, 8.6, W::Regular, color, H::Left);
            }
            let ended = has_ended(item, now);
            c.centered_text(
                134.,
                center,
                &event_time(item, *date),
                9.2,
                W::Regular,
                INK,
                H::Left,
            );
            if let Some(&source) = entry.sources.first() {
                source_icon(c, source, 174., center - 6.5, 13.);
            }
            c.centered_text(
                194.,
                center,
                &c.fit(&item.title, 10.5, W::Semibold, 172.),
                10.5,
                W::Semibold,
                if ended { INK } else { theme::WHITE },
                H::Left,
            );
            if hit.on_hover_ui(|ui| super::day::hint(ui, entry)).clicked() {
                choose = Some((*date, key, ended));
            }
        }
        if maximum > 0 {
            let height = AGENDA_ROW_H * AGENDA_ROWS as f32;
            let thumb = (height * (AGENDA_ROWS as f32 / events.len() as f32)).max(16.);
            c.fill(
                376.,
                AGENDA_TOP + (height - thumb) * (start as f32 / maximum as f32),
                2.,
                thumb,
                1.,
                theme::BTN_HOVER,
            );
        }
        self.calendar.agenda_first = start;
        if let Some((day, key, ended)) = choose {
            self.select_calendar_day(day);
            self.calendar.agenda = false;
            let view = &mut self.calendar.view;
            view.show_ended = ended;
            view.focus = Some(key);
            view.scroll_to_focus = true;
        }
    }
}
