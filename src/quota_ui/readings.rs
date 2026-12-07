//! Persist confirmed readings without expanding or duplicating the whole cache as a JSON tree.
use super::{quota, resident_points, Account, Config, Provider, Snapshot, State};
use serde::{
    de::{self, DeserializeSeed, IgnoredAny, MapAccess, Visitor},
    ser::SerializeMap,
    Deserialize, Serialize, Serializer,
};
use std::{
    collections::HashMap,
    fmt,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
};
type History = HashMap<String, Result<Snapshot, String>>;

#[derive(Deserialize, Serialize)]
pub(super) struct WalletRecord {
    source: PathBuf,
    slot: Option<String>,
    snapshot: Snapshot,
}
impl WalletRecord {
    fn valid_for(&self, row: &Account) -> bool {
        self.slot == row.slot && self.snapshot.at > 0 && self.snapshot.credits.is_some()
            && (self.source.as_os_str().is_empty() || self.source == Path::new(quota::workbuddy::DISPLAY_SOURCE))
    }
}
#[derive(Default)]
struct Restored {
    rows: History,
    other: HashMap<String, WalletRecord>,
}
impl Restored {
    fn read_wallet(&mut self, account: &Account, value: &serde_json::Value) {
        let Ok(record) = WalletRecord::deserialize(value) else { return };
        if !record.valid_for(account) { return; }
        if record.source == account.source {
            self.rows.insert(account.id.clone(), Ok(record.snapshot));
        } else {
            self.other.insert(account.id.clone(), record);
        }
    }
}
fn can_store(a: &Account) -> bool {
    a.official_usage_page().is_none()
        && !matches!(
            a.provider,
            Provider::Kimi | Provider::Antigravity | Provider::ZCode
        )
}
struct Previous<'a>(&'a Config);
impl<'de> Visitor<'de> for Previous<'_> {
    type Value = Restored;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("readings keyed by saved account id")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut input: A) -> Result<Restored, A::Error> {
        let accounts: HashMap<_, _> = self
            .0
            .accounts
            .iter()
            .filter(|a| can_store(a))
            .map(|a| (a.id.as_str(), a))
            .collect();
        let mut accepted = Restored::default();
        while let Some(id) = input.next_key::<String>()? {
            if let Some(row) = accounts.get(id.as_str()) {
                let raw = input.next_value::<serde_json::Value>()?;
                if row.provider == Provider::WorkBuddy {
                    if raw.get("provider").and_then(|v| v.as_str()) == Some(row.provider.name()) {
                        accepted.read_wallet(row, &raw);
                        if let Some(other) = raw.get("other_workbuddy_source") { accepted.read_wallet(row, other); }
                    }
                } else if let Some(snapshot) = row.cached_entry(&raw) {
                    accepted.rows.insert(id, Ok(snapshot));
                }
            } else {
                input.next_value::<IgnoredAny>()?;
            }
        }
        Ok(accepted)
    }
}
impl<'de> DeserializeSeed<'de> for Previous<'_> {
    type Value = Restored;
    fn deserialize<D: de::Deserializer<'de>>(self, input: D) -> Result<Self::Value, D::Error> {
        input.deserialize_map(self)
    }
}
#[derive(Serialize)]
struct Record<'a> {
    provider: &'static str,
    source: &'a Path,
    slot: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<&'a Snapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    other_workbuddy_source: Option<&'a WalletRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    local_identity_checked: Option<&'static str>,
}
struct Confirmed<'a>(&'a State);
impl Serialize for Confirmed<'_> {
    fn serialize<S: Serializer>(&self, writer: S) -> Result<S::Ok, S::Error> {
        let state = self.0;
        let mut rows = writer.serialize_map(None)?;
        for account in state.config.accounts.iter().filter(|a| can_store(a)) {
            let snapshot = state.latest(&account.id);
            let other = state.workbuddy_other.get(&account.id).filter(|r|
                account.provider == Provider::WorkBuddy && r.valid_for(account) && r.source != account.source);
            if snapshot.is_some() || other.is_some() {
                let entry = Record {
                    provider: account.provider.name(),
                    source: &account.source,
                    slot: account.slot.as_deref(),
                    snapshot,
                    other_workbuddy_source: other,
                    local_identity_checked: (account.provider == Provider::Claude)
                        .then_some("statusline-v2"),
                };
                rows.serialize_entry(&account.id, &entry)?;
            }
        }
        rows.end()
    }
}
impl State {
    pub(super) fn change_workbuddy_readings(&mut self, next: &Config) -> Vec<String> {
        let mut changed = Vec::new();
        for row in next.accounts.iter().filter(|a| a.provider == Provider::WorkBuddy) {
            let Some(old) = self.config.accounts.iter().find(|a| a.id == row.id) else { continue };
            if old.source == row.source && old.slot == row.slot { continue; }
            let id = &row.id;
            changed.push(id.clone());
            self.busy.remove(id);
            self.stale.remove(id);
            let saved = self.workbuddy_other.remove(id).filter(|v| v.valid_for(row) && v.source == row.source);
            if let Some(Ok(snapshot)) = self.rows.remove(id) {
                let old = WalletRecord { source: old.source.clone(), slot: old.slot.clone(), snapshot };
                if old.valid_for(row) && old.source != row.source {
                    self.workbuddy_other.insert(id.clone(), old);
                }
            }
            if let Some(saved) = saved {
                self.rows.insert(id.clone(), Ok(saved.snapshot));
                self.stale.insert(id.clone(), crate::tr!("上次记录，等待刷新", "Last record · waiting to refresh").into());
            }
        }
        changed
    }
    fn latest(&self, id: &str) -> Option<&Snapshot> {
        self.rows.get(id)?.as_ref().ok()
    }
    pub(crate) fn balance_text(&self, id: &str) -> Option<String> {
        let snap = self.latest(id)?;
        if let Some(wallet) = &snap.wallet {
            return Some(wallet.primary().compact());
        }
        if let Some(credits) = &snap.credits {
            return Some(credits.compact());
        }
        snap.relay.as_ref().map(|q| q.compact())
    }
    pub(super) fn balance_loading(&self, account: &Account) -> bool {
        let waiting = !self.rows.contains_key(&account.id)
            || self.busy.contains(&account.id) && self.balance_text(&account.id).is_none();
        waiting && (account.provider != Provider::WorkBuddy || self.workbuddy_login_action(account).is_none())
    }
    pub(super) fn resident_balance(&self, id: &str) -> Option<String> {
        let s = self.latest(id)?;
        match &s.credits {
            Some(c) => Some(resident_points(c.remaining)),
            None => self.balance_text(id),
        }
    }
    pub(super) fn ring_tail_text(&self, id: &str) -> Option<String> {
        self.latest(id)?
            .rings()
            .first()?
            .amount
            .as_ref()
            .map(|a| resident_points(a.remaining))
    }
    pub(super) fn tail_text(&self, id: &str) -> Option<String> {
        self.resident_balance(id)
            .or_else(|| self.ring_tail_text(id))
    }
    pub fn load() -> Self {
        #[cfg(test)]
        {
            Self::default()
        }
        #[cfg(not(test))]
        {
            let mut state = Self::restore(
                Config::load(),
                crate::model::config_dir().join("ai-quota-cache.json"),
            );
            if let Err(error) = quota::api::cleanup_pending(&state.config) {
                state.note = error;
            }
            state
        }
    }
    pub(super) fn restore(config: Config, path: PathBuf) -> Self {
        let Restored { mut rows, other } = File::open(&path)
            .ok()
            .and_then(|f| {
                let mut stream = serde_json::Deserializer::from_reader(BufReader::new(f));
                let recovered = Previous(&config).deserialize(&mut stream).ok()?;
                stream.end().ok()?;
                Some(recovered)
            })
            .unwrap_or_default();
        let stale = rows
            .keys()
            .map(|id| {
                (
                    id.clone(),
                    crate::tr!("上次记录，等待刷新", "Last record · waiting to refresh").to_owned(),
                )
            })
            .collect();
        for a in config
            .accounts
            .iter()
            .filter(|a| a.provider == Provider::ZCode)
        {
            rows.insert(a.id.clone(), Err(quota::ZCODE_RECONNECT.into()));
        }
        Self {
            rows,
            stale,
            workbuddy_other: other,
            config,
            rules: super::alerts::Rules::load(),
            cache_path: Some(path),
            ..Default::default()
        }
    }
    pub(super) fn save_snapshots(&self) {
        let Some(path) = &self.cache_path else {
            return;
        };
        if let Ok(bytes) = serde_json::to_vec(&Confirmed(self)) {
            let _ = crate::model::atomic_write(path, &bytes);
        }
    }
    pub fn receive(&mut self, event: quota::Event) {
        let quota::Event { id, result } = event;
        self.busy.remove(&id);
        let Some(row) = self
            .config
            .accounts
            .iter()
            .find(|a| a.id == id && a.can_refresh())
        else {
            return;
        };
        let durable = can_store(row);
        if let Err(error) = &result {
            if durable && self.latest(&id).is_some() {
                self.stale.insert(id, error.clone());
                return;
            }
        }
        let old = matches!(row.provider, Provider::Claude)
            && result
                .as_ref()
                .is_ok_and(|r| chrono::Utc::now().timestamp().saturating_sub(r.at) > 1800);
        self.stale.remove(&id);
        if old {
            self.stale.insert(
                id.clone(),
                crate::tr!(
                    "本地记录较旧，等待 Claude 更新",
                    "Local record is old. Waiting for Claude to update."
                )
                .into(),
            );
        }
        let persist = result.is_ok() && durable;
        self.rows.insert(id, result);
        if persist {
            self.save_snapshots();
        }
    }
}
