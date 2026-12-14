use super::notice_types::{mail_invitation, reminder_module};
use super::{
    Alert, AlertSource, App, Cmd, HealthReminder, NotificationSound, SystemHud, WirelessEvent,
};
use crate::app::{BLUETOOTH_PAGE, MAIL_PAGE};
use crate::messenger::{Capture, NotificationFilter};

const QUEUE_LIMIT: usize = 8;
const HISTORY_LIMIT: usize = 50;

impl Alert {
    pub(super) fn new(
        source: AlertSource,
        title: String,
        body: String,
        page: usize,
        at: f64,
    ) -> Self {
        let hud = source == AlertSource::Internal && SystemHud::from_title(&title).is_some();
        Self {
            at,
            source,
            title,
            body,
            page,
            duration: if hud { 2.5 } else { 8. },
            meeting: None,
            unread: None,
            bluetooth: None,
            wireless_id:None,last_wireless_battery:None,awaiting_power:false,
        }
    }
    fn replaces(&self, earlier: &Self) -> bool {
        if self.hud() == Some(SystemHud::Bluetooth) {
            // A new link state supersedes an obsolete one for that device only.
            return self.wireless_id.is_some() && self.wireless_id == earlier.wireless_id
                && self.bluetooth.zip(earlier.bluetooth).is_some_and(|((_, new), (_, old))|
                    new.disconnected() != old.disconnected());
        }
        if self.input_feedback() && earlier.input_feedback() {
            return true;
        }
        if let (Some((new, _)), Some((old, _))) = (&self.meeting, &earlier.meeting) {
            return crate::calendar::dedupe_key(new) == crate::calendar::dedupe_key(old);
        }
        self.source == earlier.source
            && self.title == earlier.title
            && self.unread == earlier.unread
            && (self.is_hud() || self.body == earlier.body)
    }
}
impl App {
    pub fn alert(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        page: usize,
        system: bool,
    ) {
        let notice = Alert::new(
            AlertSource::Internal,
            title.into(),
            body.into(),
            page,
            self.t,
        );
        self.enqueue_alert(notice, system);
    }
    pub fn print_feedback(&mut self,job:u32,title:&str,progress:Option<u8>,transition:bool) {
        let key=format!("#{job} · ");
        let body=format!("{key}{}",progress.map_or_else(||title.to_owned(),|v|format!("{v}%")));
        if transition {
            self.alert(title,body,5,false);
        }else{
            for item in self.notice.iter_mut().chain(self.alerts.iter_mut()) {
                if item.title==title && item.body.starts_with(&key){item.body.clone_from(&body);}
            }
        }
    }
    pub(crate) fn new_mail_alert(&mut self, body: String) {
        self.mail.bell_at = Some(self.t);
        self.alert("新邮件", body, MAIL_PAGE, false);
    }
    pub(crate) fn mail_code_alert(&mut self, account: String, uid: u32, body: String) {
        let item = Alert::new(
            AlertSource::MailCode(account, uid),
            "新邮件".into(),
            body,
            MAIL_PAGE,
            self.t,
        );
        self.enqueue_alert(item, false);
    }
    pub(crate) fn meeting_alert(
        &mut self,
        meeting: crate::mail::Meeting,
        source: String,
        page: usize,
    ) {
        let summary = format!("{} · {} · {source}", meeting.title, meeting.at);
        let mut item = Alert::new(
            AlertSource::Internal,
            "会议提醒".into(),
            summary,
            page,
            self.t,
        );
        item.meeting = Some((meeting, source));
        item.duration = 12.;
        self.enqueue_alert(item, true);
    }
    pub(crate) fn bluetooth_alert(&mut self, device: &crate::bt::Device, connected: bool) {
        let mut device = device.clone();
        device.name = self.settings.dabai.wireless_name(&device.id, &device.name).to_owned();
        if !connected {
            self.bluetooth_disconnection(&device.id, &device.name, device.kind, device.battery);
            return;
        }
        if !self.settings.bluetooth_notifications {
            return;
        }
        if device.kind.is_audio() {
            self.alerts.retain(|a| a.title != "系统音量");
            self.notice.take_if(|a| a.title == "系统音量");
        }
        self.bluetooth_link_notice(device.kind, WirelessEvent::Connected, device.summary(), None,Some(&device.id));
    }
    pub(crate) fn bluetooth_disconnection(&mut self, id: &str, name: &str, device: crate::bt::DeviceKind, last_battery: Option<u8>) {
        if self.settings.bluetooth_notifications {
            self.bluetooth_link_notice(
                device,
                WirelessEvent::Disconnected,
                format!("{name} · 已断开"),
                last_battery,Some(id),
            );
        }
    }
    pub(crate) fn bluetooth_link_notice(
        &mut self,
        device: crate::bt::DeviceKind,
        event: WirelessEvent,
        description: String,
        last_battery: Option<u8>, id:Option<&str>,
    ) {
        let mut notice = Alert::new(
            AlertSource::Internal,
            "蓝牙设备".to_owned(),
            description,
            5,
            self.t,
        );
        notice.bluetooth = Some((device, event));
        notice.duration = if event.disconnected() { 3.5 } else { 5.0 };
        notice.awaiting_power = matches!(event, WirelessEvent::ReceiverInserted | WirelessEvent::Connected)
            && id.is_some() && last_battery.is_none();
        notice.last_wireless_battery = last_battery;
        notice.wireless_id=id.map(str::to_owned);
        self.enqueue_alert(notice, false);
    }
    pub(crate) fn enqueue_alert(&mut self, item: Alert, system: bool) {
        let internal = item.source == AlertSource::Internal;
        if !item.hud_enabled(&self.settings) {
            return;
        }
        if internal {
            if let Some(page) = reminder_module(&item.title) {
                if !self.module_on(page) {
                    return;
                }
            }
            if mail_invitation(&item.title, &item.body) && !self.module_on(MAIL_PAGE) {
                return;
            }
        }
        if item.hud()!=Some(SystemHud::Music) {
            self.notice.take_if(|previous| previous.hud()==Some(SystemHud::Music));
            self.alerts.retain(|previous|previous.hud()!=Some(SystemHud::Music));
        }else if self.notice.as_ref().is_some_and(|previous|previous.hud()!=Some(SystemHud::Music)) {
            return;
        }
        let health = item.health();
        if let Some(kind) = health {
            let pending = &mut self.health_pending[kind as usize];
            if *pending {
                return;
            }
            *pending = true;
            crate::model::save_health_pending(self.health_pending);
        }
        if matches!(
            item.source,
            AlertSource::Internal | AlertSource::MailCode(..)
        ) {
            let mut copy = item.clone();
            copy.source = AlertSource::Internal;
            self.history.push_front(copy);
            self.history.truncate(HISTORY_LIMIT);
        }
        if !self.settings.notifications || self.fullscreen_hidden && health.is_some() {
            return;
        }
        if self.focus_quiet() && !Self::priority_alert(&item) { return; }
        if system && internal && self.settings.system_notify {
            let sound = match (self.settings.sound, health) {
                (false, _) => NotificationSound::Silent,
                (_, Some(_)) => NotificationSound::Health,
                _ => NotificationSound::System,
            };
            self.pending
                .push(Cmd::Notify(item.title.clone(), item.body.clone(), sound));
        }
        self.alerts.retain(|earlier| !item.replaces(earlier));
        if self
            .notice
            .as_ref()
            .is_some_and(|shown| item.replaces(shown))
        {
            self.notice = Some(item);
            return;
        }
        self.alerts.push_back(item);
        while self.alerts.len() > QUEUE_LIMIT {
            self.alerts.pop_front();
        }
    }

    pub(crate) fn clear_module_reminders(&mut self, page: usize) {
        let belongs = |title: &str, message: &str| {
            reminder_module(title) == Some(page)
                || page == MAIL_PAGE && mail_invitation(title, message)
        };
        let selected = |n: &Alert| {
            matches!(n.source, AlertSource::Internal | AlertSource::MailCode(..))
                && belongs(&n.title, &n.body)
        };
        self.alerts.retain(|n| !selected(n));
        for shown in [&mut self.notice, &mut self.hud_notice] {
            shown.take_if(|n| selected(n));
        }
        self.pending
            .retain(|cmd| !matches!(cmd,Cmd::Notify(title,message,_)if belongs(title,message)));
    }
    pub(crate) fn tick_alerts(&mut self) {
        let settings = &self.settings;
        let apps = &self.notification_apps.items;
        let subscribed = |id: &str| apps.iter().any(|(key, _, on)| *on && key == id);
        self.pending_messengers.retain(|unread| {
            let origin = unread.source.adapter();
            unread.source.enabled(settings)
                && (origin.capture != Capture::SystemToast || subscribed(origin.notification_id))
        });
        if self.fullscreen_hidden {
            self.pending.retain(|cmd|!matches!(cmd,Cmd::Notify(name,..)if HealthReminder::ALL.iter().any(|h|h.title()==name)));
        }
        if self.alerts.is_empty() && self.notice.is_none() && self.hud_notice.is_none() {
            return;
        }
        let filter = NotificationFilter::for_settings(settings);
        let suppressed = crate::messenger::toast_suppression(settings);
        let can_show = |n: &Alert| match &n.source {
            AlertSource::External(id) => {
                settings.notifications
                    && settings.read_notifications
                    && filter.allows(id)
                    && subscribed(id)
                    && !crate::messenger::suppresses_toast(&n.title, id, suppressed)
            }
            AlertSource::Messenger(origin) => origin.enabled(settings),
            AlertSource::MailCode(..) => !self.fullscreen_hidden,
            AlertSource::Internal => {
                settings.notifications
                    && n.hud_enabled(settings)
                    && (!self.fullscreen_hidden || n.health().is_none())
            }
        };
        let hidden = crate::tr!(
            "收到新通知 · 内容已隐藏",
            "New notification · Preview hidden"
        );
        let retain = |n: &mut Alert| {
            let keep = can_show(n);
            if keep && matches!(n.source, AlertSource::External(_)) && n.body != hidden {
                n.body.clear();
                n.body.push_str(hidden);
            }
            keep
        };
        self.alerts.retain_mut(retain);
        for display in [&mut self.notice, &mut self.hud_notice] {
            display.take_if(|n| !retain(n));
        }
        if let Some(n) = self.notice.as_mut().filter(|n| n.awaiting_power) {
            let age = self.t - n.at;
            if age <= n.duration && n.wireless_device(&self.wireless_devices).is_some_and(|d| {
                d.peer_online != Some(false) && !d.stale_at(std::time::Instant::now())
                    && (d.battery.is_some() || crate::bluetooth_ui::charge(d, None) == Some(true))
            }) {
                // Extend once, without restarting the expression or pinning the HUD on each sample.
                n.duration = n.duration.max(age + 3.5);
                n.awaiting_power = false;
            }
        }
        if self.focus_quiet() {
            self.alerts.retain(Self::priority_alert);
            self.notice.take_if(|n| !Self::priority_alert(n));
        }
        self.notice.take_if(|n| self.t > n.at + n.duration);
        if self.notice.is_none() {
            self.notice = self.alerts.pop_front().map(|mut item| {
                item.at = self.t;
                item
            });
        }
    }
}
