use crate::{app, egui, quota_sig, quota_sig_matches, smtc, PollClock, Shell};
use std::{
    sync::mpsc::{Receiver, TryRecvError},
    time::{Duration, Instant},
};

pub(crate) fn demo(name: &str) -> bool {
    cfg!(feature = "record") && std::env::var_os(name).is_some()
}
fn completion<T>(slot: &mut Option<(T, Receiver<bool>)>) -> Option<(T, bool)> {
    let (_, receiver) = slot.as_ref()?;
    let success = match receiver.try_recv() {
        Ok(value) => value,
        Err(TryRecvError::Disconnected) => false,
        Err(TryRecvError::Empty) => return None,
    };
    slot.take().map(|(tag, _)| (tag, success))
}
impl Shell {
    pub(crate) fn poll_media_replies(&mut self) {
        if let Some((message, false)) = completion(&mut self.seek_rx) {
            self.app.say(message);
        }
        if let Some((target, false)) = completion(&mut self.music_volume_rx) {
            if self.media.lock().is_ok_and(|now| now.source == target) {
                self.app.say(daozai::tr!(
                    "音乐应用音量暂不可调，请稍后重试",
                    "Music app volume is unavailable. Try again shortly."
                ));
            }
        }
    }
    pub(crate) fn media_backend(&mut self, ctx: &egui::Context) -> Option<&smtc::ControlWorker> {
        if !self.app.module_on(app::MUSIC_PAGE) {
            return None;
        }
        self.media_fast_until = Some(Instant::now() + Duration::from_secs(3));
        if let Some(poll) = &self.media_poller {
            poll.set_interval(smtc::POLL_FAST);
        }
        if self.media_control.is_none() {
            self.media_control = smtc::ControlWorker::start(ctx.clone());
        }
        self.media_control.as_ref()
    }

    pub(crate) fn service_settings(&mut self, ctx: &egui::Context) {
        let wants_mail = self.app.module_on(app::MAIL_PAGE);
        if self.accounts.mail.is_some() != wants_mail {
            self.accounts.mail_settings.take();
            self.accounts.mail = wants_mail.then(daozai::mail::Service::start);
        }
        let wants_calendar = self.app.module_on(app::CALENDAR_PAGE);
        if self.accounts.calendar.is_some() != wants_calendar {
            self.accounts.calendar_settings.take();
            self.accounts.calendar = wants_calendar.then(daozai::calendar::Service::start);
        }
        match (self.clipboard_watch.is_some(), self.app.clipboard_active()) {
            (true, false) => {
                self.clipboard_watch.take();
            }
            (false, true) => {
                let wake = ctx.clone();
                self.clipboard_watch =
                    daozai::clipboard::watch(self.app.clipboard.clone(), move || {
                        wake.request_repaint()
                    });
            }
            _ => {}
        }
    }

    pub(crate) fn update_calendar_config(&mut self, force: bool, preview: bool) {
        let Some(service) = self.accounts.calendar.as_ref() else {
            return;
        };
        let enabled = self.app.settings.calendar_auto_sync;
        let same = self
            .accounts
            .calendar_settings
            .as_ref()
            .is_some_and(|(accounts, on)| {
                *on == enabled
                    && if preview {
                        accounts.is_empty()
                    } else {
                        self.app.calendar_configs_match(accounts)
                    }
            });
        if same && !force {
            return;
        }
        let accounts = if preview {
            Vec::new()
        } else {
            self.app.calendar_configs()
        };
        service.configure(accounts.clone(), enabled);
        self.accounts.calendar_settings = Some((accounts, enabled));
    }

    pub(crate) fn poll_accounts(&mut self) {
        self.sync_mail(false);
        if let Some(source) = &self.accounts.mail {
            for event in std::iter::from_fn(|| source.try_recv()) {
                self.app.mail_event(event);
            }
        }
        self.update_calendar_config(false, demo("DAOZAI_CAL_DEMO"));
        if let Some(source) = &self.accounts.calendar {
            for event in std::iter::from_fn(|| source.try_recv()) {
                self.app.calendar_event(event);
            }
        }
        if !demo("DAOZAI_QUOTA_DEMO") {
            self.poll_quotas();
            while let Some(event) = self.accounts.quota.try_recv(self.app.quota_config()) {
                self.app.quota_event(event);
            }
        }
    }

    fn poll_quotas(&mut self) {
        let enabled = self.app.quota_active();
        let config = self.app.quota_config();
        let changed = !self
            .accounts
            .quota_settings
            .as_ref()
            .is_some_and(|known| quota_sig_matches(known, enabled, config));
        if !changed && !self.accounts.last_quota.ready(Duration::from_secs(180)) {
            return;
        }
        let signature = quota_sig(enabled, config);
        if self.submit_quotas(&signature.1, enabled) {
            self.accounts.quota_settings = Some(signature);
        }
    }
    fn submit_quotas(&mut self, rows: &[daozai::quota::Account], enabled: bool) -> bool {
        let active = if enabled {
            rows.iter().filter(|a| a.enabled).cloned().collect()
        } else {
            Vec::new()
        };
        if !self.accounts.quota.refresh(active) {
            return false;
        }
        if enabled {
            self.app.quota_pending(rows);
        }
        self.accounts.last_quota = PollClock::now();
        true
    }
    pub(crate) fn refresh_quotas_now(&mut self) {
        if !self.accounts.last_quota.ready(Duration::from_secs(15)) {
            self.app
                .say(daozai::tr!("请稍后再刷新", "Try refreshing again shortly"));
            return;
        }
        let enabled = self.app.quota_active();
        let rows = if enabled {
            self.app
                .quota_config()
                .accounts
                .iter()
                .filter(|a| a.enabled)
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        if self.accounts.quota.refresh(rows.clone()) {
            self.app.quota_pending(&rows);
            self.accounts.last_quota = PollClock::now();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn media_completion_does_not_retain_disconnected_workers() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut slot = Some((7, rx));
        assert_eq!(completion(&mut slot), None);
        drop(tx);
        assert_eq!(completion(&mut slot), Some((7, false)));
        assert!(slot.is_none());
    }
}

pub(crate) struct Accounts {
    pub(crate) mail: Option<daozai::mail::Service>,
    pub(crate) mail_settings: Option<(bool, u32, Vec<daozai::mail::Account>)>,
    pub(crate) calendar: Option<daozai::calendar::Service>,
    pub(crate) calendar_settings: Option<(Vec<daozai::calendar::Config>, bool)>,
    pub(crate) quota: daozai::quota::Service,
    pub(crate) quota_settings: Option<(bool, Vec<daozai::quota::Account>)>,
    pub(crate) last_quota: PollClock,
}
impl Default for Accounts {
    fn default() -> Self {
        Self {
            mail: None,
            calendar: None,
            mail_settings: None,
            calendar_settings: None,
            quota: daozai::quota::Service::start(),
            quota_settings: None,
            last_quota: PollClock::default(),
        }
    }
}
