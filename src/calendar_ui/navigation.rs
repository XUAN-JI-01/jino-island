use super::*;
impl App {
    pub(crate) fn calendar_scroll(
        &mut self,
        pointer: egui::Pos2,
        env: &Env,
    ) -> Option<(&mut usize, usize)> {
        let list = self.calendar.agenda;
        let xmax = if list { 378. } else { 191. };
        if !(34.0..=xmax).contains(&pointer.x) || !(52.0..=208.).contains(&pointer.y) {
            return None;
        }
        let today = calendar_today(env);
        if list {
            let count = self.agenda_entries(today).len().saturating_sub(AGENDA_ROWS);
            return Some((&mut self.calendar.agenda_first, count));
        }
        let day = self.calendar.view.day;
        let now = calendar_now(env);
        let mut daily = self.calendar_entries(day);
        if !self.calendar.view.show_ended {
            daily.retain(|entry| !has_ended(entry.event, now));
        }
        let count = daily.len() + self.calendar_upcoming_entries(day, today, now).len();
        let capacity = DAY_ROWS + usize::from(!daily.is_empty());
        Some((
            &mut self.calendar.view.first,
            count.saturating_sub(capacity),
        ))
    }
    pub(crate) fn mail_event_ignored(&self, m: &mail::Meeting) -> bool {
        let key = calendar::dedupe_key(m);
        self.settings
            .ignored_mail_events
            .iter()
            .any(|id| id == &key)
    }
    pub(crate) fn toggle_mail_event(&mut self, m: &mail::Meeting) {
        let key = calendar::dedupe_key(m);
        let filtered = &mut self.settings.ignored_mail_events;
        if filtered.iter().any(|id| id == &key) {
            filtered.retain(|id| id != &key);
        } else {
            filtered.push(key);
        }
        self.settings.save();
    }
    pub fn open_calendar(&mut self, meeting: Option<mail::Meeting>) {
        if self.module_on(CALENDAR_PAGE) {
            if let Some(item) = meeting {
                self.calendar.agenda = false;
                if let Some(day) = event_day(&item) {
                    self.select_calendar_day(day);
                }
                let view = &mut self.calendar.view;
                view.focus = Some(entry_key(&item));
                view.show_ended = has_ended(&item, chrono::Local::now().timestamp());
                view.scroll_to_focus = true;
            }
            self.show_page(CALENDAR_PAGE);
            self.request_calendar_month(false);
        } else {
            self.show_page(CALENDAR_PAGE);
        }
    }
    pub(crate) fn select_calendar_day(&mut self, day: NaiveDate) {
        let state = &mut self.calendar.view;
        state.focus.take();
        state.scroll_to_focus = false;
        state.first = 0;
        state.show_ended = chrono::Local::now().date_naive() > day;
        state.day = day;
        self.select_calendar_month(calendar::month_start(day));
    }
    pub(super) fn select_calendar_month(&mut self, month: NaiveDate) {
        let state = &mut self.calendar.view;
        let fetch = state.month != month;
        if fetch {
            state.month = month;
            state.loading = false;
            state.warning.clear();
            state.error.clear();
            for feed in &mut self.calendar.feeds {
                feed.month.loading = false;
                feed.month.error.clear();
                feed.month.warning.clear();
            }
        }
        self.request_calendar_month(fetch);
    }
    pub(crate) fn request_calendar_month(&mut self, force: bool) {
        if !self.module_on(CALENDAR_PAGE) || self.calendar_configs().is_empty() {
            return;
        }
        let state = &mut self.calendar.view;
        let month = state.month;
        if !force && (state.loaded == Some(month) || state.loading || !state.error.is_empty()) {
            return;
        }
        state.loading = true;
        state.error.clear();
        state.warning.clear();
        for feed in &mut self.calendar.feeds {
            let month = &mut feed.month;
            month.loading = true;
            month.warning.clear();
            month.error.clear();
        }
        self.pending.push(Cmd::CalendarMonth(month));
    }
    pub(super) fn show_calendar_agenda(&mut self, month: NaiveDate) {
        self.calendar.agenda_first = 0;
        self.calendar.agenda = true;
        self.select_calendar_month(month);
    }
    pub(super) fn sync_caption(&mut self, c: &Card, muted: Color32) {
        let state = &self.calendar.view;
        let updated = self
            .calendar
            .feeds
            .iter()
            .map(|f| f.last_sync.as_str())
            .max()
            .unwrap_or(&self.calendar.last_sync);
        let (label, hint) = if state.loading {
            (crate::tr!("同步中", "Syncing").into(), "")
        } else if !state.error.is_empty() {
            (crate::tr!("重试同步", "Retry sync").into(), &*state.error)
        } else if !state.warning.is_empty() {
            (
                crate::tr!("部分同步", "Partial sync").into(),
                &*state.warning,
            )
        } else {
            (
                updated
                    .split_whitespace()
                    .next_back()
                    .map(|at| crate::tr!("{at} 更新","Updated {at}";))
                    .unwrap_or_default(),
                crate::tr!("同步这个月份", "Sync this month"),
            )
        };
        let label = if label.is_empty() && !self.calendar_configs().is_empty() {
            crate::tr!("同步", "Sync").to_owned()
        } else { label };
        c.centered_text(352., 40.5, &c.fit(&label, 8.5, W::Regular, 52.), 8.5, W::Regular, muted, H::Center);
        if !state.loading
            && !self.calendar_configs().is_empty()
            && c.hit(326., 33., 52., 15., "calendar-sync")
                .on_hover_text(hint)
                .clicked()
        {
            self.request_calendar_month(true);
        }
    }
}
