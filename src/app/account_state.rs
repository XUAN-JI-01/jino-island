use crate::{
    calendar::{self, Config},
    mail::{self, Account, Item, Meeting, Status},
};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct MailForm {
    pub open: bool,
    pub email: String,
    pub password: String,
    pub show: bool,
    pub provider: mail::Provider,
    pub custom: mail::CustomImap,
    pub use_windows_proxy: bool,
}
#[derive(Default)]
pub(crate) struct MailState {
    pub accounts: Vec<Account>,
    pub status: HashMap<String, Status>,
    pub form: MailForm,
    pub note: String,
    pub testing: Option<String>,
    pub recent: Vec<Item>,
    pub reading: Option<Item>,
    pub open_uid: Option<(String, u32)>,
    pub reader_focus: bool,
    pub manage: crate::mail_manage_ui::State,
    pub privacy: crate::mail_privacy::Privacy,
    pub bell_at: Option<f64>,
    pub(super) code_alerts: Vec<(String, u32, String)>,
    pub fired: HashSet<String>,
}
impl MailState {
    pub fn status_of(&self, email: &str) -> Status {
        self.status
            .get(email)
            .or_else(|| {
                if email.bytes().any(|b| b.is_ascii_uppercase()) {
                    self.status.get(&email.to_ascii_lowercase())
                } else {
                    None
                }
            })
            .cloned()
            .unwrap_or(Status::Idle)
    }
    pub fn code_item(&self) -> Option<&Item> {
        self.recent.iter().find(|entry| entry.code.is_some())
    }
    pub(crate) fn alert_code_item(
        &self,
        email: &str,
        uid: u32,
        at: f64,
        seconds: u32,
    ) -> Option<&Item> {
        self.recent
            .iter()
            .find(|m| m.uid == uid && m.account.eq_ignore_ascii_case(email))
            .filter(|m| m.code.is_some() && !self.privacy.hidden(m, at, seconds))
    }
}
#[derive(Default)]
pub(crate) struct CalendarForm {
    pub provider: calendar::Provider,
    pub username: String,
    pub server: String,
    pub password: String,
    pub show: bool,
    pub open: bool,
    pub close_after_save: bool,
    pub guide_open: bool,
}
impl CalendarForm {
    pub(crate) fn show_add_dialog(&mut self) {
        self.close_after_save &= self.open;
        self.open = true;
        self.guide_open = true;
    }
    pub(crate) fn dismiss_add_dialog(&mut self) {
        (self.open, self.close_after_save) = (false, false);
    }
}
pub(crate) struct CalendarFeed {
    pub config: Config,
    pub last_sync: String,
    pub events: Vec<Meeting>,
    pub month: crate::calendar_ui::State,
    pub connected: bool,
    pub error: String,
    pub warning: String,
    pub failures: u32,
}
impl CalendarFeed {
    pub(super) fn new(config: Config) -> Self {
        Self {
            config,
            connected: false,
            failures: 0,
            month: Default::default(),
            events: vec![],
            last_sync: Default::default(),
            warning: Default::default(),
            error: Default::default(),
        }
    }
}
#[derive(Default)]
pub(crate) struct CalendarState {
    pub feeds: Vec<CalendarFeed>,
    pub config: Option<Config>,
    pub events: Vec<Meeting>,
    pub last_sync: String,
    pub connected: bool,
    pub failures: u32,
    pub warning: String,
    pub error: String,
    pub local: Vec<crate::local_calendar::Entry>,
    pub local_error: String,
    pub import_note: String,
    pub draft: Option<crate::local_calendar::Draft>,
    pub view: crate::calendar_ui::State,
    pub agenda: bool,
    pub agenda_first: usize,
    pub form: CalendarForm,
    pub note: String,
    pub note_error: bool,
    pub testing: bool,
    pub test_password: String,
}
impl CalendarState {
    pub fn load() -> Self {
        let (provider, profiles) = calendar::load_profiles();
        let config = profiles.iter().find(|p| p.provider == provider).cloned();
        let mut form = CalendarForm {
            provider,
            ..Default::default()
        };
        if let Some(selected) = &config {
            form.username.clone_from(&selected.username);
            if provider.custom_server() {
                form.server = selected.server.clone().unwrap_or_default();
            }
        }
        let (local, local_error) = match crate::local_calendar::load() {
            Ok(events) => (events, String::new()),
            Err(issue) => (vec![], issue),
        };
        Self {
            form,
            local,
            local_error,
            config,
            feeds: profiles.into_iter().map(CalendarFeed::new).collect(),
            ..Default::default()
        }
    }
}
