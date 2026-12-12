use super::*;
use crate::mail_manage::Completed;

impl App {
    pub(crate) fn mail_managed(&mut self, done: Completed) {
        let request = done.request;
        let email = crate::mail::key(&request.account);
        self.mail.manage.pending.remove(&email);
        if !self.mail.accounts.contains(&request.account) {
            return;
        }
        let mut snapshot = match done.result {
            Err(message) => {
                self.mail
                    .manage
                    .errors
                    .push(format!("{}：{message}", request.account.email));
                self.mail.manage.message = self.mail.manage.errors.join("；");
                return;
            }
            Ok(view) => view,
        };
        let changed = self
            .mail
            .manage
            .lookup(&email, request.folder)
            .is_some_and(|old| old.validity != snapshot.validity);
        let available: HashSet<u32> = snapshot.entries.iter().map(|r| r.0).collect();
        let fresh: HashSet<u32> = snapshot.items.iter().map(|m| m.uid).collect();
        let unix = chrono::Utc::now().timestamp();
        let primary = if request.folder == Folder::Inbox {
            &mut self.mail.recent
        } else {
            &mut self.mail.manage.trash
        };
        primary.retain(|m| {
            !m.account.eq_ignore_ascii_case(&email)
                || !changed && available.contains(&m.uid) && !fresh.contains(&m.uid)
        });
        for m in snapshot.items.drain(..) {
            self.mail.privacy.observe(&m, false, self.t, unix);
            primary.push(m)
        }
        newest(primary);
        if self.settings.mail_sync_operations || request.folder == Folder::Trash {
            primary.truncate(60)
        } else {
            self.partition_local_inbox(&request, &email, snapshot.validity, &available, changed);
        }
        let removed = self.mail.open_uid.as_ref().is_some_and(|(name, id)| {
            name.eq_ignore_ascii_case(&email) && (changed || !available.contains(id))
        });
        if removed && self.stored_folder(self.mail.manage.folder()) == request.folder {
            self.mail.open_uid = None;
            self.mail.manage.auto_read = None;
        }
        let reader_folder = if self.mail.manage.reader_trash {
            Folder::Trash
        } else {
            Folder::Inbox
        };
        let reader_outdated = self.mail.reading.as_ref().is_some_and(|m| {
            m.account.eq_ignore_ascii_case(&email)
                && (!available.contains(&m.uid)
                    || self
                        .mail
                        .manage
                        .reader_identity
                        .as_ref()
                        .is_none_or(|(a, v)| a != &request.account || *v != snapshot.validity))
        });
        let moved_reader = matches!(request.action,Action::Move{uid} if self.mail.reading.as_ref().is_some_and(|m|m.uid==uid && m.account.eq_ignore_ascii_case(&email)) && reader_folder==request.folder);
        if moved_reader || reader_outdated && self.stored_folder(reader_folder) == request.folder {
            self.mail.reading = None;
            self.mail.manage.reader_identity = None;
        }
        self.mail.manage.message = match request.action {
            Action::Move { .. } => {
                use crate::app::feedback::Action as Face;
                self.feedback(if request.folder == Folder::Inbox { Face::Delete } else { Face::Restore });
                if self.mail.manage.folder() != request.folder {
                    self.mail.manage.next_refresh = 0.;
                }
                if request.folder == Folder::Inbox {
                    crate::tr!("已移至回收站", "Moved to trash")
                } else {
                    crate::tr!("已恢复到收件箱", "Restored to inbox")
                }
            }
            Action::ReadAll => {
                crate::tr!("已将邮箱未读邮件标为已读", "Unread messages marked as read")
            }
            _ => "",
        }
        .into();
        self.mail
            .manage
            .identities
            .insert(email.clone(), request.account);
        self.mail
            .manage
            .data
            .insert((email, request.folder), snapshot);
        self.mail.privacy.retain(
            self.mail
                .recent
                .iter()
                .chain(&self.mail.manage.trash)
                .chain(&self.mail.reading),
        );
        if !self.mail.manage.errors.is_empty() {
            self.mail.manage.message = self.mail.manage.errors.join("；")
        }
    }
    fn partition_local_inbox(
        &mut self,
        r: &Request,
        email: &str,
        epoch: u32,
        available: &HashSet<u32>,
        changed: bool,
    ) {
        if changed || !r.extra.is_empty() {
            self.mail.manage.trash.retain(|m| {
                !m.account.eq_ignore_ascii_case(email) || !changed && available.contains(&m.uid)
            });
        }
        let prefix = format!("{}:{epoch}:", identity(&r.account));
        let mut i = 0;
        while i < self.mail.recent.len() {
            let m = &self.mail.recent[i];
            let removed = m.account.eq_ignore_ascii_case(email)
                && self
                    .mail
                    .manage
                    .local
                    .get(&format!("{prefix}{}", m.uid))
                    .is_some_and(|f| f.removed);
            if !removed {
                i += 1;
                continue;
            }
            let m = self.mail.recent.remove(i);
            self.mail
                .manage
                .trash
                .retain(|other| !other.account.eq_ignore_ascii_case(email) || other.uid != m.uid);
            self.mail.manage.trash.push(m);
        }
        self.mail.recent.truncate(60);
        newest(&mut self.mail.manage.trash);
        self.mail.manage.trash.truncate(60);
    }
}
