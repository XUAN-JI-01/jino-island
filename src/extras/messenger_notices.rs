use super::{Alert, AlertSource, App};
use crate::app::{Messenger, Unread};
use crate::capsule_desk::Target;
use crate::messenger::{Capture, NotificationFilter};

impl App {
    fn forget_notices(&mut self, belongs: impl Fn(&Alert) -> bool) {
        self.alerts.retain(|item| !belongs(item));
        if self.notice.take_if(|n| belongs(n)).is_some() {
            self.notification_bell_until = 0.;
        }
    }
    fn clear_messenger_notices(&mut self, client: Messenger) {
        self.forget_notices(|item| item.messenger() == Some(client));
    }
    fn clear_account_notices(&mut self, client: Messenger, pid: u32) {
        self.forget_notices(|item| {
            item.unread
                .is_some_and(|u| (u.source, u.pid) == (client, pid))
        });
    }
    fn clear_if_read(&mut self, client: Messenger) {
        if self
            .pending_messengers
            .iter()
            .all(|other| other.source != client)
        {
            self.clear_messenger_notices(client);
        }
    }
    pub fn viewed_messenger(&mut self, client: Messenger) {
        self.pending_messengers.retain(|u| u.source != client);
        self.clear_messenger_notices(client);
    }
    pub fn viewed_client(&mut self, client: Messenger, pid: u32) {
        let read = |u: Unread| u.viewed_by(client, pid);
        for row in &mut self.desk.inbox {
            if row.generic && matches!(&row.target,Target::Windows{unread:Some(u),..}if read(*u)) {
                row.unread = false;
            }
        }
        self.pending_messengers.retain(|u| !read(*u));
        self.forget_notices(|item| {
            item.unread.is_some_and(|u| {
                u.source == client
                    && ((pid != 0 && u.pid == pid)
                        || (u.pid == 0 && !client.adapter().keep_unidentified))
            })
        });
        self.clear_if_read(client);
    }
    pub fn confirm_messenger_open(
        &mut self,
        unread: Unread,
        foreground: Option<(Messenger, u32)>,
    ) -> bool {
        let verified = unread.pid != 0 && foreground == Some((unread.source, unread.pid));
        if verified {
            self.viewed_client(unread.source, unread.pid);
        }
        verified
    }
    pub fn discard_unread(&mut self, unread: Unread) {
        let before = self.pending_messengers.len();
        self.pending_messengers.retain(|entry| entry != &unread);
        if before != self.pending_messengers.len() {
            self.clear_account_notices(unread.source, unread.pid);
            self.clear_if_read(unread.source);
        }
    }
    fn track_unread(&mut self, unread: Unread) {
        let same_account =
            |entry: &Unread| (entry.source, entry.pid) == (unread.source, unread.pid);
        let Some(old) = self
            .pending_messengers
            .iter_mut()
            .find(|entry| same_account(entry))
        else {
            self.pending_messengers.push(unread);
            return;
        };
        if unread.window == 0 || old.window == unread.window {
            return;
        }
        *old = unread;
        match unread.source.adapter().capture {
            Capture::Taskbar => {
                for n in self.notice.iter_mut().chain(&mut self.alerts) {
                    if n.unread.as_ref().is_some_and(same_account) {
                        n.unread = Some(unread);
                    }
                }
            }
            _ => self.clear_account_notices(unread.source, unread.pid),
        }
    }
    pub(crate) fn latest_unread(&self, source: Messenger) -> Unread {
        self.pending_messengers
            .iter()
            .copied()
            .rfind(|unread| unread.source == source)
            .unwrap_or_else(|| Unread::of(source))
    }
    pub fn receive_wechat_reminder(&mut self) {
        self.receive_wechat_reminder_from(0, 0);
    }
    pub fn receive_wechat_reminder_from(&mut self, pid: u32, window: isize) {
        self.receive_messenger_reminder(Unread {
            window,
            pid,
            source: Messenger::Wechat,
        });
    }
    pub fn receive_messenger_reminder(&mut self, unread: Unread) {
        let client = unread.source;
        if !client.enabled(&self.settings) || client.adapter().capture != Capture::Taskbar {
            return;
        }
        self.track_unread(unread);
        let target = Target::Windows {
            client: Some(client),
            unread: Some(unread),
            chat: String::new(),
            app_id: String::new(),
        };
        self.desk.add(client.name(), "", "", target, true);
    }
    pub fn set_messenger_status(&mut self, client: Messenger, status: String) {
        self.messenger_statuses.insert(client, status);
    }
    pub fn messenger_status(&self, client: Messenger) -> &str {
        self.messenger_statuses
            .get(&client)
            .map_or("", |value| value.as_str())
    }
    pub fn receive_notification(&mut self, app: String, id: String, body: String) {
        self.receive_toast(app, id, body, None, String::new(), None);
    }
    pub fn receive_notification_from(
        &mut self,
        app: String,
        id: String,
        body: String,
        unread: Option<Unread>,
    ) {
        self.receive_toast(app, id, body, unread, String::new(), None);
    }
    pub fn receive_windows_message(
        &mut self,
        app: String,
        id: String,
        body: String,
        unread: Option<Unread>,
        app_id: String,
    ) {
        self.receive_toast(app, id, body, unread, app_id, None);
    }
    pub fn receive_toast(
        &mut self,
        app: String,
        id: String,
        body: String,
        unread: Option<Unread>,
        app_id: String,
        key: Option<(u32, i64)>,
    ) {
        let origin = crate::message_source::Source::identify(&app, &id);
        if !self.settings.notifications
            || id.is_empty()
            || id == "Jino.Island"
            || app.contains("Jino的小岛")
        {
            return;
        }
        let enabled = origin.map_or(self.settings.read_notifications, |s| {
            s.enabled(&self.settings)
        });
        if !enabled
            || !NotificationFilter::for_settings(&self.settings).includes(&app, &id, u16::MAX)
        {
            return;
        }
        // Windows may echo a notice we submitted locally as “title · body”.
        if !self.history.is_empty() {
            let identity = if body.contains('\n') {
                std::borrow::Cow::Owned(body.replace('\n', " · "))
            } else {
                std::borrow::Cow::Borrowed(body.as_str())
            };
            if self.history.iter().any(|n| {
                identity
                    .strip_prefix(n.title.as_str())
                    .and_then(|rest| rest.strip_prefix(" · "))
                    == Some(n.body.as_str())
            }) {
                return;
            }
        }
        if !self.notification_apps.observe(&id, &app) {
            return;
        }
        let client = Messenger::from_notification_id(&id)
            .or_else(|| crate::messenger::taskbar_client(&app, &id));
        if client.is_some_and(|c| !c.enabled(&self.settings)) {
            return;
        }
        if let Some(pending) = unread {
            self.track_unread(pending);
        }
        let display = origin
            .map(|s| s.name())
            .or_else(|| client.map(|c| c.name()))
            .unwrap_or(&app);
        let (sender, preview) = body
            .split_once('\n')
            .or_else(|| body.split_once(" · "))
            .map_or(("", body.trim()), |(s, t)| (s.trim(), t.trim()));
        let placeholder =
            (sender.is_empty() || sender == display) && crate::capsule_desk::placeholder(preview);
        self.desk.add_message(
            display,
            sender,
            preview,
            Target::Windows {
                chat: sender.into(),
                client,
                unread,
                app_id,
            },
            placeholder,
            false,
            key,
        );
    }
    pub fn reveal_messenger_notice(&mut self, unread: Unread) {
        let client = unread.source;
        if !client.adapter().dismiss_unread || !self.pending_messengers.contains(&unread) {
            return;
        }
        let source = match client.adapter().capture {
            Capture::Taskbar => AlertSource::Messenger(client),
            _ => AlertSource::External(client.adapter().notification_id.to_owned()),
        };
        let message = if unread.pid != 0 {
            crate::tr!("暂时无法打开对应窗口", "Couldn't open the window")
        } else {
            crate::tr!("消息账号暂无法确认", "Couldn't identify the account")
        };
        let mut notice = Alert::new(
            source,
            client.name().into(),
            message.into(),
            usize::MAX,
            self.t,
        );
        notice.duration = 4.5;
        notice.unread = Some(unread);
        self.notification_bell_at = self.t;
        self.notification_bell_until = self.t + notice.duration;
        self.notice = Some(notice);
    }
}
