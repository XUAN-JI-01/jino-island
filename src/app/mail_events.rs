use super::{App, Cmd, MailState, MAIL_PAGE};
use crate::{
    mail::{self, Event, Item, Status},
    mail_manage::Folder,
};

fn same_message(left: &Item, right: &Item) -> bool {
    left.uid == right.uid && left.account.eq_ignore_ascii_case(&right.account)
}
fn replace_recent(list: &mut Vec<Item>, item: Item) {
    if let Some(index) = list.iter().position(|entry| same_message(entry, &item)) {
        list.remove(index);
    }
    if list.len() >= 60 {
        list.truncate(59);
    }
    list.insert(0, item);
}
impl App {
    pub fn open_mail_settings(&mut self) {
        self.mail.form.open = true;
        self.settings_tab = 7;
        self.open_settings();
    }
    pub fn mail_accounts(&self) -> &[mail::Account] {
        self.mail.accounts.as_slice()
    }
    fn mailbox_enabled(&self, address: &str) -> bool {
        self.mail_active()
            && self
                .mail_accounts()
                .iter()
                .any(|a| a.email.eq_ignore_ascii_case(address) && a.enabled)
    }
    pub fn mail_event(&mut self, event: Event) {
        if !self.module_on(MAIL_PAGE) {
            return;
        }
        match event {
            Event::Test { account, ok, note } => {
                self.mail.testing.take();
                let mut note = if ok {
                    crate::tr!("连接成功", "Connected").to_owned()
                } else {
                    note
                };
                if let Some((limit, _)) = note.char_indices().nth(120) {
                    note.truncate(limit);
                    note.push('…');
                }
                self.mail.note = format!("{account}：{note}");
                self.say(if ok {
                    crate::tr!("{} 连接成功","Connected to {}";account)
                } else {
                    crate::tr!("{} 连接失败","Could not connect to {}";account)
                });
            }
            Event::Managed(answer) => self.mail_managed(answer),
            Event::Status { account, status } if self.mailbox_enabled(&account) => {
                let key = account.to_ascii_lowercase();
                if status == Status::Ready {
                    self.mail.manage.data.remove(&(key.clone(), Folder::Inbox));
                    self.mail.manage.next_refresh = 0.;
                    let reading_inbox =
                        !self.mail.manage.trash_open || !self.settings.mail_sync_operations;
                    let opened = self
                        .mail
                        .open_uid
                        .as_ref()
                        .is_some_and(|(id, _)| account.eq_ignore_ascii_case(id));
                    if reading_inbox && opened {
                        self.mail.open_uid.take();
                        self.mail.manage.auto_read.take();
                    }
                }
                self.mail.status.insert(key, status);
            }
            Event::Mail { item, new } if self.mailbox_enabled(&item.account) => {
                self.receive_mail(item, new)
            }
            _ => {}
        }
    }
    fn receive_mail(&mut self, item: Item, new: bool) {
        if !new {
            let key = (item.account.to_ascii_lowercase(), Folder::Inbox);
            if self
                .mail
                .manage
                .data
                .get(&key)
                .is_some_and(|known| known.entries.iter().all(|(uid, _)| *uid != item.uid))
            {
                return;
            }
        }
        let fresh_code =
            self.mail
                .privacy
                .observe(&item, new, self.t, chrono::Utc::now().timestamp());
        let fresh_mail =
            item.code.is_none() && new && !self.mail.recent.iter().any(|m| same_message(m, &item));
        if self.mail_locally_removed(&item) {
            replace_recent(&mut self.mail.manage.trash, item);
            return;
        }
        let notify = new
            && (fresh_code || fresh_mail)
            && self.settings.notifications
            && (item.code.is_some() || !self.settings.mail_code_only_notifications);
        if notify {
            if self.settings.dabai.inbox_mail {
                let mut preview = item.subject.clone();
                if !item.summary.is_empty() {
                    preview.push('\n');
                    preview.push_str(&item.summary);
                }
                if let Some(code) = &item.code {
                    preview = crate::mail_privacy::mask(&preview, code);
                }
                self.desk.add(
                    "邮件",
                    &item.from,
                    &preview,
                    crate::capsule_desk::Target::Mail(item.account.clone(), item.uid),
                    false,
                );
            }
            self.mail.bell_at = Some(self.t);
        }
        replace_recent(&mut self.mail.recent, item);
        if new {
            self.mail.manage.next_refresh = 0.;
        }
        let MailState {
            privacy,
            recent,
            reading,
            manage,
            ..
        } = &mut self.mail;
        privacy.retain(recent.iter().chain(&manage.trash).chain(reading.iter()));
    }
    pub(crate) fn mail_accounts_changed(&mut self) {
        self.mail_lines_cache.clear();
        let MailState {
            accounts,
            manage,
            recent,
            reading,
            open_uid,
            privacy,
            ..
        } = &mut self.mail;
        let saved = &manage.identities;
        let active: std::collections::HashSet<_> = accounts
            .iter()
            .filter(|a| a.enabled)
            .filter_map(|a| {
                let id = mail::key(a);
                saved
                    .get(&id)
                    .is_none_or(|before| before == a)
                    .then_some(id)
            })
            .collect();
        let keep = |m: &Item| active.contains(&m.account.to_ascii_lowercase());
        recent.retain(&keep);
        manage.trash.retain(&keep);
        manage.data.retain(|(email, _), _| active.contains(email));
        if !reading.as_ref().is_none_or(&keep) {
            reading.take();
        }
        if open_uid
            .as_ref()
            .is_some_and(|(id, _)| !active.contains(&id.to_ascii_lowercase()))
        {
            open_uid.take();
            manage.auto_read.take();
        }
        privacy.retain(recent.iter().chain(&manage.trash).chain(reading.iter()));
        manage.identities.retain(|_, old| accounts.contains(old));
        manage.next_refresh = 0.;
        mail::save_accounts(accounts);
        self.pending.push(Cmd::MailSync);
    }
}
