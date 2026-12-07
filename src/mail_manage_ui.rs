//! Coordinates the inbox, its separate reader window and account-specific UID epochs.
use crate::{
    app::{App, Cmd, MAIL_PAGE},
    mail::{Account, Item},
    mail_manage::{Action, Folder, Request, Snapshot},
};
use std::collections::{BTreeMap, HashMap, HashSet};
mod changes;
mod snapshots;

#[derive(Default)]
pub(crate) struct MailView {
    pub(crate) aliases: BTreeMap<String, String>,
    pub(crate) start_date: Option<chrono::NaiveDate>,
    pub(crate) show_unread: bool,
}
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
struct LocalFlags {
    seen: Option<bool>,
    removed: bool,
}
#[derive(Default)]
pub(crate) struct State {
    pub identities: HashMap<String, Account>,
    pub data: HashMap<(String, Folder), Snapshot>,
    pub view_account: Option<(String, String)>,
    pub unread_only: bool,
    pub trash_open: bool,
    pub trash: Vec<Item>,
    pub pending: HashSet<String>,
    pub errors: Vec<String>,
    pub message: String,
    pub next_refresh: f64,
    pub auto_read: Option<(String, u32)>,
    pub reader_trash: bool,
    reader_identity: Option<(Account, u32)>,
    local_loaded: bool,
    local: HashMap<String, LocalFlags>,
}
fn identity(a: &Account) -> String {
    use std::fmt::Write;
    let name = [a.provider.key(), &a.credential_key()].join(":");
    let digest = ring::digest::digest(&ring::digest::SHA256, name.as_bytes());
    let mut key = String::with_capacity(64);
    for b in digest.as_ref() {
        let _ = write!(key, "{b:02x}");
    }
    key
}
fn newest(list: &mut [Item]) {
    list.sort_by(|a, b| (b.received_unix, &b.time, b.uid).cmp(&(a.received_unix, &a.time, a.uid)));
}
impl State {
    pub fn folder(&self) -> Folder {
        if self.trash_open {
            Folder::Trash
        } else {
            Folder::Inbox
        }
    }
    fn lookup(&self, email: &str, folder: Folder) -> Option<&Snapshot> {
        self.data.get(&(email.to_ascii_lowercase(), folder))
    }
    pub fn seen(&self, m: &Item, folder: Folder) -> Option<bool> {
        self.lookup(&m.account, folder)?
            .entries
            .iter()
            .find(|(uid, _)| *uid == m.uid)
            .map(|r| r.1)
    }
    pub fn ready(&self, account: &str, folder: Folder) -> bool {
        self.pending.is_empty() && self.lookup(account, folder).is_some()
    }
}
impl App {
    fn stored_folder(&self, folder: Folder) -> Folder {
        if self.settings.mail_sync_operations {
            folder
        } else {
            Folder::Inbox
        }
    }
    fn current_mail_account(&self, email: &str) -> Option<&Account> {
        let cached = self
            .mail
            .manage
            .identities
            .get(&email.to_ascii_lowercase())?;
        self.mail.accounts.iter().find(|a| *a == cached)
    }
    fn local_key(&self, item: &Item) -> Option<String> {
        let a = self.current_mail_account(&item.account)?;
        let snapshot = self.mail.manage.lookup(&item.account, Folder::Inbox)?;
        Some(format!(
            "{}:{}:{}",
            identity(a),
            snapshot.validity,
            item.uid
        ))
    }
    pub(crate) fn mail_ready(&self, email: &str, folder: Folder) -> bool {
        self.current_mail_account(email).is_some()
            && self.mail.manage.ready(email, self.stored_folder(folder))
    }
    pub(crate) fn mail_seen(&self, item: &Item, folder: Folder) -> Option<bool> {
        if !self.settings.mail_sync_operations {
            if let Some(value) = self
                .local_key(item)
                .and_then(|k| self.mail.manage.local.get(&k))
                .and_then(|f| f.seen)
            {
                return Some(value);
            }
        }
        self.mail.manage.seen(item, self.stored_folder(folder))
    }
    pub(crate) fn mail_rows(&self) -> &[Item] {
        if self.mail.manage.trash_open {
            &self.mail.manage.trash
        } else {
            &self.mail.recent
        }
    }
    pub(crate) fn mail_open_reader(&mut self, item: &Item) {
        if !self.module_on(MAIL_PAGE) {
            return;
        }
        let folder = self.mail.manage.folder();
        let slot = self.stored_folder(folder);
        let stamp = self
            .mail
            .manage
            .lookup(&item.account, slot)
            .filter(|s| s.entries.iter().any(|r| r.0 == item.uid))
            .map(|s| s.validity);
        self.mail.manage.reader_identity =
            self.current_mail_account(&item.account).cloned().zip(stamp);
        self.mail.manage.reader_trash = folder == Folder::Trash;
        self.mail.reader_focus = true;
        self.mail.reading = Some(item.clone());
    }
    pub(crate) fn mail_reader_ready(&self, item: &Item, folder: Folder) -> bool {
        let Some((owner, epoch)) = &self.mail.manage.reader_identity else {
            return false;
        };
        self.mail_ready(&item.account, folder)
            && self.current_mail_account(&item.account) == Some(owner)
            && self
                .mail
                .manage
                .lookup(&item.account, self.stored_folder(folder))
                .is_some_and(|s| s.validity == *epoch && s.entries.iter().any(|r| r.0 == item.uid))
    }
    fn clear_mail_views(&mut self) {
        self.mail.reading = None;
        self.mail.open_uid = None;
        self.mail.manage.reader_identity = None;
        self.mail.manage.auto_read = None;
        self.mail.manage.message.clear();
        self.mail.manage.next_refresh = 0.;
    }
    pub(crate) fn close_mail_module(&mut self) {
        self.clear_mail_views();
        self.mail.bell_at = None;
        self.mail.testing = None;
        self.mail.form = Default::default();
        self.mail.note.clear();
        self.mail.reader_focus = false;
        self.mail.manage.pending.clear();
        self.pending
            .retain(|cmd| !matches!(cmd, Cmd::MailManage(_) | Cmd::MailTest(..) | Cmd::MailSync));
    }
    pub(crate) fn mail_manage_mode_changed(&mut self) {
        self.clear_mail_views();
        self.mail.manage.trash = Vec::new();
        self.mail.manage.trash_open = false;
    }
    pub(crate) fn mail_open(&mut self, item: &Item) {
        let key = (item.account.clone(), item.uid);
        self.mail.open_uid = Some(key.clone());
        self.mail.manage.auto_read = Some(key);
    }
    pub(crate) fn mail_toggle_trash(&mut self) {
        self.mail.manage.trash_open = !self.mail.manage.trash_open;
        self.mail.manage.next_refresh = 0.;
        self.mail.open_uid = None;
        self.mail.manage.auto_read = None;
        self.mail.manage.message.clear();
    }
    pub(crate) fn mail_manage_tick(&mut self) {
        if !self.mail.manage.local_loaded {
            if cfg!(test) {
                self.mail.manage.local_loaded = true
            } else {
                self.mail_reload_local()
            }
        }
        if !self.mail.manage.pending.is_empty() {
            return;
        }
        let folder = self.mail.manage.folder();
        if let Some((email, uid)) = self.mail.manage.auto_read.take() {
            let unread = self
                .mail_rows()
                .iter()
                .find(|m| m.uid == uid && m.account.eq_ignore_ascii_case(&email))
                .is_some_and(|m| self.mail_seen(m, folder) == Some(false));
            if unread {
                self.mail_manage_request(Some(&email), folder, Action::Read { uid, seen: true });
                return;
            }
        }
        if !cfg!(test) && self.mail.manage.next_refresh <= self.t {
            self.mail.manage.next_refresh = self.t + 60.;
            self.mail_manage_request(None, folder, Action::Load);
        }
    }
    pub(crate) fn mail_manage_request(
        &mut self,
        selected: Option<&str>,
        folder: Folder,
        action: Action,
    ) {
        if !self.module_on(MAIL_PAGE) || !self.mail.manage.pending.is_empty() {
            return;
        }
        if !self.settings.mail_sync_operations && action != Action::Load {
            self.local_mail_action(selected, folder, action);
            return;
        }
        let folder = self.stored_folder(folder);
        let mut jobs = vec![];
        for a in self.mail.accounts.iter().filter(|a| {
            a.enabled && selected.is_none_or(|email| a.email.eq_ignore_ascii_case(email))
        }) {
            let email = crate::mail::key(a);
            let epoch = self
                .mail
                .manage
                .lookup(&email, folder)
                .filter(|_| self.mail.manage.identities.get(&email) == Some(a))
                .map(|s| s.validity);
            if epoch.is_none() && action != Action::Load {
                if action == Action::ReadAll {
                    continue;
                }
                self.mail.manage.message =
                    crate::tr!("请等待邮件状态同步完成", "Wait for mail to finish syncing").into();
                return;
            }
            let source = if folder == Folder::Trash {
                &self.mail.manage.trash
            } else {
                &self.mail.recent
            };
            let mut known = source
                .iter()
                .filter(|m| m.account.eq_ignore_ascii_case(&email))
                .map(|m| m.uid)
                .collect::<Vec<_>>();
            let mut extra = Vec::new();
            if !self.settings.mail_sync_operations {
                known.extend(
                    self.mail
                        .manage
                        .trash
                        .iter()
                        .filter(|m| m.account.eq_ignore_ascii_case(&email))
                        .map(|m| m.uid),
                );
                if self.mail.manage.trash_open {
                    let owner = format!("{}:", identity(a));
                    extra.extend(
                        self.mail
                            .manage
                            .local
                            .iter()
                            .filter(|(_, flag)| flag.removed)
                            .filter_map(|(k, _)| {
                                let (stamp, uid) = k.strip_prefix(&owner)?.split_once(':')?;
                                Some((stamp.parse::<u32>().ok()?, uid.parse::<u32>().ok()?))
                            }),
                    );
                    extra.sort_unstable_by_key(|&(_, id)| std::cmp::Reverse(id));
                    extra.truncate(60);
                }
            }
            jobs.push((
                email,
                Request {
                    action: action.clone(),
                    account: a.clone(),
                    folder,
                    validity: epoch,
                    known,
                    extra,
                },
            ));
        }
        if jobs.is_empty() {
            return;
        }
        self.mail.manage.errors.clear();
        self.mail.manage.message = if action == Action::Load {
            crate::tr!("读取邮件状态…", "Reading mail state…")
        } else {
            crate::tr!("同步中…", "Syncing…")
        }
        .into();
        for (id, job) in jobs {
            self.mail.manage.pending.insert(id);
            self.pending.push(Cmd::MailManage(job));
        }
    }
}
pub(crate) fn trash_icon(c: &crate::paint::Card, x: f32, y: f32, ink: eframe::egui::Color32) {
    // Draw on the same native feature-icon grid as other row actions.
    c.seg((x - 5.5, y - 4.5), (x + 5.5, y - 4.5), 1.3, ink);
    c.path(
        &[
            (x - 2., y - 4.5),
            (x - 2., y - 6.),
            (x + 2., y - 6.),
            (x + 2., y - 4.5),
        ],
        1.2,
        ink,
    );
    c.path(
        &[
            (x - 4.4, y - 2.6),
            (x - 3.5, y + 5.4),
            (x + 3.5, y + 5.4),
            (x + 4.4, y - 2.6),
        ],
        1.3,
        ink,
    );
    for dx in [-1.5, 1.5] {
        c.seg((x + dx, y - 1.), (x + dx, y + 2.8), 1., ink);
    }
}
