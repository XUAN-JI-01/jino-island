use super::{App, CalendarFeed, CalendarForm, CalendarState, Cmd, CALENDAR_PAGE};
use crate::{
    calendar::{self, Config, Event, Provider},
    calendar_ui::State as Page,
    mail::Meeting,
};
use chrono::NaiveDate;

impl CalendarState {
    fn feed(&mut self, account: &Config) -> Option<&mut CalendarFeed> {
        self.feeds.iter_mut().find(|f| &f.config == account)
    }
    fn accounts(&self) -> impl Iterator<Item = &Config> {
        self.feeds
            .iter()
            .map(|f| &f.config)
            .chain(self.config.iter().filter(|_| self.feeds.is_empty()))
    }
    fn note(&mut self, status: Result<String, String>) {
        self.note_error = status.is_err();
        self.note = status.unwrap_or_else(|s| s);
    }
    fn ready(&mut self) {
        self.connected = true;
        self.failures = 0;
        self.error.clear();
    }
}
impl CalendarFeed {
    fn ready(&mut self) {
        self.connected = true;
        self.failures = 0;
        self.error.clear();
    }
}
fn display_month(view: &mut Page, month: NaiveDate, data: Result<Vec<Meeting>, String>) {
    view.loading = false;
    view.warning.clear();
    match data {
        Ok(list) => {
            view.events = list;
            view.error.clear();
            view.loaded = Some(month);
        }
        Err(reason) => view.error = reason,
    }
}
impl App {
    pub fn calendar_configs(&self) -> Vec<Config> {
        self.calendar.accounts().cloned().collect()
    }
    pub fn calendar_configs_match(&self, known: &[Config]) -> bool {
        self.calendar.accounts().eq(known)
    }
    pub fn calendar_event(&mut self, received: Event) {
        if !self.module_on(CALENDAR_PAGE) {
            return;
        }
        let state = &mut self.calendar;
        match received {
            Event::Test {
                ok,
                message,
                count,
                config,
            } => self.calendar_connection(ok, config, count, message),
            Event::Synced { config, events, at } => {
                let visible = state.config.as_ref() == Some(&config);
                if let Some(feed) = state.feed(&config) {
                    feed.ready();
                    feed.warning.clear();
                    if !visible {
                        feed.events = events;
                        feed.last_sync = at;
                        return;
                    }
                    feed.events.clone_from(&events);
                    feed.last_sync.clone_from(&at);
                }
                if visible {
                    state.ready();
                    state.events = events;
                    state.last_sync = at;
                    state.warning.clear();
                }
            }
            Event::MonthLoaded {
                config,
                month,
                result,
            } => {
                if state.view.month != month {
                    return;
                }
                if let Some(feed) = state.feed(&config) {
                    display_month(&mut feed.month, month, result);
                    self.refresh_calendar_month_status();
                } else if state.feeds.is_empty() && state.config.as_ref() == Some(&config) {
                    display_month(&mut state.view, month, result);
                }
            }
            Event::Warning {
                config,
                month: Some(month),
                message,
            } => {
                if state.view.month != month {
                    return;
                }
                if let Some(feed) = state.feed(&config) {
                    feed.month.warning = message;
                    self.refresh_calendar_month_status();
                } else if state.feeds.is_empty() && state.config.as_ref() == Some(&config) {
                    state.view.warning = message;
                }
            }
            Event::Warning {
                config,
                month: None,
                message,
            } => {
                let visible = state.config.as_ref() == Some(&config);
                if let Some(feed) = state.feed(&config) {
                    feed.ready();
                    if !visible {
                        feed.warning = message;
                        return;
                    }
                    feed.warning.clone_from(&message);
                }
                if visible {
                    state.ready();
                    state.warning = message;
                }
            }
            Event::Failed { config, message } => {
                let visible = state.config.as_ref() == Some(&config);
                if let Some(feed) = state.feed(&config) {
                    feed.connected = false;
                    feed.failures = feed.failures.saturating_add(1);
                    feed.warning.clear();
                    if !visible {
                        feed.error = message;
                        return;
                    }
                    feed.error.clone_from(&message);
                }
                if visible {
                    state.connected = false;
                    state.failures = state.failures.saturating_add(1);
                    state.warning.clear();
                    state.error = message;
                }
            }
        }
    }
    fn calendar_connection(
        &mut self,
        ok: bool,
        profile: Option<Config>,
        count: usize,
        detail: String,
    ) {
        let state = &mut self.calendar;
        state.testing = false;
        let close = std::mem::take(&mut state.form.close_after_save);
        let authenticated = if ok {
            profile.ok_or_else(|| {
                crate::tr!(
                    "服务器没有返回日历地址",
                    "The server did not return a calendar URL."
                )
                .to_owned()
            })
        } else {
            Err(detail.clone())
        };
        let saved = authenticated.and_then(|cfg| {
            calendar::save_connection(&cfg, &state.test_password, state.config.as_ref())
                .map(|()| cfg)
        });
        let cfg = match saved {
            Ok(cfg) => cfg,
            Err(reason) => {
                state.note(Err(reason));
                return;
            }
        };
        if state.config.as_ref() != Some(&cfg) {
            state.events.clear();
            state.last_sync.clear();
            state.view.events.clear();
            state.view.loaded = None;
            state.view.error.clear();
            state.view.loading = false;
        }
        let notice = if detail.is_empty() {
            crate::tr!("已连接 · 未来 24 小时 {} 个日程","Connected · Events in the next 24 hours: {}";count)
        } else {
            crate::tr!("已连接 · {}","Connected · {}";detail)
        };
        state.note(Ok(notice));
        if !state.feeds.iter().any(|feed| feed.config == cfg) {
            state.feeds.retain(|f| f.config.provider != cfg.provider);
            state.feeds.push(CalendarFeed::new(cfg.clone()));
        }
        if let Some(f) = state.feed(&cfg) {
            f.ready();
            f.warning.clone_from(&detail);
        }
        state.ready();
        state.warning = detail;
        state.config = Some(cfg);
        state.test_password.clear();
        state.form.password.clear();
        if close {
            state.form.dismiss_add_dialog();
        }
        self.pending.push(Cmd::CalendarSync);
        self.request_calendar_month(true);
    }
    pub(crate) fn refresh_calendar_month_status(&mut self) {
        fn append(target: &mut String, source: Provider, text: &str) {
            if text.is_empty() {
                return;
            }
            if !target.is_empty() {
                target.push('；');
            }
            target.push_str(source.label());
            target.push('：');
            target.push_str(text);
        }
        let view = &mut self.calendar.view;
        view.error.clear();
        view.warning.clear();
        view.loading = false;
        let mut complete = !self.calendar.feeds.is_empty();
        for feed in &self.calendar.feeds {
            view.loading |= feed.month.loading;
            let current = feed.month.loaded == Some(view.month);
            complete &= current;
            append(&mut view.error, feed.config.provider, &feed.month.error);
            if current {
                append(&mut view.warning, feed.config.provider, &feed.month.warning);
            }
        }
        view.loaded = complete.then_some(view.month);
    }
    pub(crate) fn select_calendar_provider(&mut self, provider: Provider) {
        let state = &mut self.calendar;
        if state.testing || state.form.provider == provider {
            return;
        }
        if let Err(reason) = calendar::select_provider(provider) {
            state.note(Err(reason));
            return;
        }
        let source = state.feeds.iter().find(|f| f.config.provider == provider);
        state.config = source.map(|f| f.config.clone());
        state.connected = source.is_some_and(|f| f.connected);
        state.failures = source.map_or(0, |f| f.failures);
        if let Some(f) = source {
            state.events.clone_from(&f.events);
            state.last_sync.clone_from(&f.last_sync);
            state.error.clone_from(&f.error);
            state.warning.clone_from(&f.warning);
        } else {
            state.events.clear();
            state.last_sync.clear();
            state.error.clear();
            state.warning.clear();
        }
        let account = state.config.as_ref();
        state.form = CalendarForm {
            provider,
            guide_open: state.form.guide_open,
            open: state.form.open,
            username: account.map(|cfg| cfg.username.clone()).unwrap_or_default(),
            server: account
                .filter(|cfg| cfg.provider.custom_server())
                .and_then(|cfg| cfg.server.clone())
                .unwrap_or_default(),
            ..Default::default()
        };
        state.note(Ok(String::new()));
    }
    pub fn forget_calendar(&mut self) -> Option<Config> {
        let state = &mut self.calendar;
        let removed = state.config.take();
        if let Some(profile) = &removed {
            state.feeds.retain(|f| f.config != *profile);
            let belongs = |a: &crate::extras::Alert| {
                a.meeting
                    .as_ref()
                    .is_some_and(|(_, name)| name == profile.provider.label())
            };
            self.alerts.retain(|a| !belongs(a));
            if self.notice.as_ref().is_some_and(belongs) {
                self.notice.take();
            }
        }
        state.connected = false;
        state.events.clear();
        state.view.events.clear();
        state.last_sync.clear();
        state.failures = 0;
        state.error.clear();
        state.note(Ok(String::new()));
        state.warning.clear();
        self.refresh_calendar_month_status();
        removed
    }
}
