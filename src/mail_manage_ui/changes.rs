//! Local-only actions are committed to disk before the visible list changes.
use super::*;
fn path() -> std::path::PathBuf {
    crate::model::config_dir().join("mail-local-state.json")
}
impl App {
    pub(crate) fn mail_reload_local(&mut self) {
        self.mail.manage.local = std::fs::File::open(path())
            .ok()
            .and_then(|f| serde_json::from_reader(std::io::BufReader::new(f)).ok())
            .unwrap_or_default();
        self.mail.manage.local_loaded = true;
    }
    pub(crate) fn mail_locally_removed(&self, m: &Item) -> bool {
        !self.settings.mail_sync_operations
            && self
                .local_key(m)
                .and_then(|k| self.mail.manage.local.get(&k))
                .is_some_and(|f| f.removed)
    }
    fn persist_mail_flags(&self) -> Result<(), String> {
        let p = path();
        let bytes = serde_json::to_vec(&self.mail.manage.local)
            .map_err(|_| crate::tr!("无法保存本机邮件状态", "Could not save local mail state"))?;
        std::fs::create_dir_all(p.parent().expect("state folder"))
            .and_then(|_| crate::model::atomic_write(&p, &bytes))
            .map_err(|_| {
                crate::tr!(
                    "本机邮件状态保存失败，请检查数据目录权限",
                    "Could not save local mail state. Check the data folder permissions."
                )
                .into()
            })
    }
    pub(super) fn local_mail_action(
        &mut self,
        account: Option<&str>,
        folder: Folder,
        action: Action,
    ) {
        let (wanted, seen, moving) = match action {
            Action::Read { uid, seen } => (Some(uid), Some(seen), false),
            Action::ReadAll => (None, Some(true), false),
            Action::Move { uid } => (Some(uid), None, true),
            Action::Load => return,
        };
        let view = if folder == Folder::Trash && wanted.is_some() {
            &self.mail.manage.trash
        } else {
            &self.mail.recent
        };
        let mut updates = Vec::new();
        for (at, item) in view.iter().enumerate() {
            if !account.is_none_or(|s| item.account.eq_ignore_ascii_case(s))
                || wanted.is_some_and(|uid| account.is_none() || uid != item.uid)
            {
                continue;
            }
            let Some(key) = self.local_key(item) else {
                self.mail.manage.message =
                    crate::tr!("请等待邮件状态同步完成", "Wait for mail to finish syncing").into();
                return;
            };
            let old = self.mail.manage.local.get(&key).copied();
            let mut next = old.unwrap_or_default();
            if moving {
                next.removed = folder == Folder::Inbox;
                next.seen = next.seen.or_else(|| self.mail_seen(item, folder))
            }
            if seen.is_some() {
                next.seen = seen
            }
            updates.push((at, key, old, next));
        }
        if updates.is_empty() {
            self.mail.manage.message = crate::tr!(
                "没有可整理的邮件，请刷新列表",
                "No messages available. Refresh the list."
            )
            .into();
            return;
        }
        for (_, id, _, value) in &updates {
            self.mail.manage.local.insert(id.clone(), *value);
        }
        if let Err(e) = self.persist_mail_flags() {
            for (_, id, old, _) in updates {
                if let Some(old) = old {
                    self.mail.manage.local.insert(id, old);
                } else {
                    self.mail.manage.local.remove(&id);
                }
            }
            self.mail.manage.message = e;
            return;
        }
        self.mail.manage.message = if moving {
            let (origin, destination) = if folder == Folder::Inbox {
                (&mut self.mail.recent, &mut self.mail.manage.trash)
            } else {
                (&mut self.mail.manage.trash, &mut self.mail.recent)
            };
            for (i, _, _, _) in updates.into_iter().rev() {
                let item = origin.remove(i);
                destination.retain(|m| {
                    m.uid != item.uid || !m.account.eq_ignore_ascii_case(&item.account)
                });
                destination.insert(0, item);
            }
            self.mail.open_uid = None;
            self.mail.reading = None;
            use crate::app::feedback::Action as Face;
            self.feedback(if folder == Folder::Inbox { Face::Delete } else { Face::Restore });
            if folder == Folder::Inbox {
                crate::tr!("已移到本机回收站", "Moved to local trash")
            } else {
                crate::tr!("已恢复本机记录", "Restored locally")
            }
        } else {
            crate::tr!("已更新本机状态", "Local state updated")
        }
        .into();
    }
}
