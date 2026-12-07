use crate::messenger::Messenger;
use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    time::{SystemTime, UNIX_EPOCH},
};
use windows::core::Result;

#[derive(Copy, Clone, Eq, PartialEq)]
pub(super) enum ToastBody {
    Skipped,
    Unavailable,
    Read(u64),
}
#[derive(Copy, Clone, Eq, PartialEq)]
pub(super) struct ToastVersion {
    pub(super) created: i64,
    pub(super) client: Option<Messenger>,
    pub(super) body: ToastBody,
}
impl ToastVersion {
    pub(super) fn new(created: i64, client: Option<Messenger>, body: Option<&str>) -> Self {
        let value = body.map_or(ToastBody::Skipped, |text| {
            let mut h = DefaultHasher::new();
            text.hash(&mut h);
            ToastBody::Read(h.finish())
        });
        Self {
            body: value,
            client,
            created,
        }
    }
}
pub(super) struct NotificationBaseline {
    pub(super) started: i64,
    pub(super) primed: bool,
    pub(super) previous: Option<HashMap<u32, ToastVersion>>,
}
impl Default for NotificationBaseline {
    fn default() -> Self {
        const EPOCH: i64 = 116_444_736_000_000_000;
        let ticks = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .and_then(|delta| i64::try_from(delta.as_nanos() / 100).ok())
            .and_then(|t| t.checked_add(EPOCH));
        Self {
            started: ticks.unwrap_or(i64::MAX),
            primed: false,
            previous: None,
        }
    }
}
impl NotificationBaseline {
    pub(super) fn previous(&self, id: u32, ticks: i64) -> Option<ToastVersion> {
        self.previous
            .as_ref()
            .and_then(|map| map.get(&id))
            .filter(|entry| entry.created == ticks)
            .copied()
    }
    pub(super) fn unchanged_other(&self, id: u32, ticks: i64) -> Option<ToastVersion> {
        self.previous(id, ticks)
            .filter(|stamp| matches!((stamp.client, stamp.body), (None, ToastBody::Skipped)))
    }
    pub(super) fn changed(&self, id: u32, next: ToastVersion) -> bool {
        let newer = next.created > self.started;
        let Some(index) = self.previous.as_ref() else {
            return newer;
        };
        let Some(old) = index.get(&id) else {
            return self.primed || newer;
        };
        if next.created != old.created {
            return true;
        }
        match (old.body, next.body) {
            (ToastBody::Read(a), ToastBody::Read(b)) => a != b,
            (ToastBody::Unavailable, ToastBody::Read(_)) => newer,
            _ => false,
        }
    }
    pub(super) fn finish(&mut self, mut items: HashMap<u32, ToastVersion>, complete: bool) {
        self.primed |= complete;
        if !complete {
            if let Some(older) = self.previous.take() {
                for (id, entry) in older {
                    items.entry(id).or_insert(entry);
                }
            }
        }
        self.previous = Some(items);
    }
    pub(super) fn observe(
        &self,
        id: u32,
        created: i64,
        client: Option<Messenger>,
        tracked: bool,
        body: Result<String>,
    ) -> (ToastVersion, Option<String>) {
        let mut stamp = ToastVersion::new(created, client, None);
        let text = match body {
            Ok(contents) => {
                stamp = ToastVersion::new(created, client, tracked.then_some(contents.as_str()));
                if tracked && contents.trim().is_empty() {
                    "有新消息".into()
                } else {
                    contents
                }
            }
            Err(_) => {
                if let Some(previous) = self.previous(id, created).filter(|p| p.client == client) {
                    return (previous, None);
                }
                stamp.body = ToastBody::Unavailable;
                if tracked {
                    "有新消息".into()
                } else {
                    "收到新通知".into()
                }
            }
        };
        (stamp, self.changed(id, stamp).then_some(text))
    }
}
