//! Keep an account's display identity separate from its connection and from its list position.
use super::{
    antigravity, claude, Accent, Account, Discovery, Provider, RelayIcon, ZCODE_RECONNECT,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub enabled: bool,
    pub compact: bool,
    pub selected: String,
    pub accounts: Vec<Account>,
    pub colors: HashMap<String, Accent>,
    pub(crate) relay_icons: HashMap<String, RelayIcon>,
    pub(crate) jimeng_position: Option<usize>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: true,
            compact: true,
            selected: String::new(),
            accounts: Vec::new(),
            colors: HashMap::new(),
            relay_icons: HashMap::new(),
            jimeng_position: None,
        }
    }
}

#[derive(Deserialize)]
struct SavedRow<'a> {
    id: &'a str,
    provider: &'a str,
    alias: &'a str,
    source: &'a str,
    #[serde(default)]
    slot: Value,
    #[serde(default)]
    enabled: Value,
    #[serde(default)]
    pinned: Value,
}
#[derive(Serialize)]
struct SavedRowRef<'a> {
    id: &'a str,
    provider: &'a str,
    alias: &'a str,
    source: &'a Path,
    slot: Option<&'a str>,
    enabled: bool,
    pinned: bool,
}
impl<'a> From<&'a Account> for SavedRowRef<'a> {
    fn from(row: &'a Account) -> Self {
        Self {
            id: &row.id,
            provider: row.provider.name(),
            alias: &row.alias,
            source: &row.source,
            slot: row.slot.as_deref(),
            enabled: row.enabled,
            pinned: row.pinned,
        }
    }
}
fn load_row(input: &Value) -> Option<Account> {
    let row = SavedRow::deserialize(input).ok()?;
    Some(Account {
        id: row.id.into(),
        provider: Provider::parse(row.provider)?,
        alias: row.alias.into(),
        source: row.source.into(),
        slot: row.slot.as_str().map(str::to_owned),
        enabled: row.enabled.as_bool().unwrap_or(true),
        pinned: row.pinned.as_bool().unwrap_or(false),
    })
}
fn flag(field: Option<&Value>, fallback: bool) -> bool {
    field.and_then(Value::as_bool).unwrap_or(fallback)
}
fn exceptions<T: PartialEq + Default>(
    wire: Option<&Value>,
    lookup: fn(&str) -> Option<T>,
) -> HashMap<String, T> {
    let Some(entries) = wire.and_then(Value::as_object) else {
        return HashMap::new();
    };
    entries
        .iter()
        .filter_map(|(id, raw)| {
            let value = lookup(raw.as_str()?)?;
            (value != T::default()).then(|| (id.clone(), value))
        })
        .collect()
}
const FILE: &str = "ai-quota.json";

impl Config {
    pub fn load() -> Self {
        let path = crate::model::config_dir().join(FILE);
        let config = fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .map(|doc| Self::from_json(&doc))
            .unwrap_or_default();
        for row in &config.accounts {
            claude::update_prior_collector(row);
        }
        config
    }
    pub(super) fn from_json(doc: &Value) -> Self {
        let mut config = Self::default();
        if let Some(rows) = doc.get("accounts").and_then(Value::as_array) {
            config.accounts = rows.iter().filter_map(load_row).collect();
        }
        config.enabled = flag(doc.get("enabled"), true);
        config.compact = flag(doc.get("compact"), true);
        if let Some(id) = doc.get("selected").and_then(Value::as_str) {
            config.selected.push_str(id);
        }
        config.colors = exceptions(doc.get("colors"), Accent::lookup);
        config.relay_icons = exceptions(doc.get("relay_icons"), RelayIcon::lookup);
        let relay_ids: HashSet<_> = config
            .accounts
            .iter()
            .filter(|row| row.provider.relay())
            .map(|row| row.id.as_str())
            .collect();
        config
            .relay_icons
            .retain(|id, _| relay_ids.contains(id.as_str()));
        config.separate_repeated_ids();
        config.jimeng_position = doc
            .get("jimeng_position")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .map(|n| n.min(config.accounts.len()));
        config
    }
    pub(super) fn json(&self) -> Value {
        let rows: Vec<_> = self.accounts.iter().map(SavedRowRef::from).collect();
        let colors: Map<_, _> = self
            .colors
            .iter()
            .map(|(key, v)| (key.clone(), Value::from(v.key())))
            .collect();
        let icons: Map<_, _> = self
            .relay_icons
            .iter()
            .map(|(key, v)| (key.clone(), Value::from(v.key())))
            .collect();
        let mut doc = json!({"selected":self.selected,"enabled":self.enabled,"compact":self.compact,
            "accounts":rows,"colors":colors,"relay_icons":icons});
        if let Some(slot) = self.jimeng_position {
            doc["jimeng_position"] = slot.into();
        }
        doc
    }
    // Combined profiles sometimes carry the same id. Keep the first selection and
    // copy only appearance settings when giving the later row its own identity.
    fn separate_repeated_ids(&mut self) {
        let mut reserved: HashSet<_> = self.accounts.iter().map(|a| a.id.clone()).collect();
        if reserved.len() == self.accounts.len() {
            return;
        }
        let mut seen = HashSet::new();
        for row in &mut self.accounts {
            if seen.insert(row.id.clone()) {
                continue;
            }
            let old = &row.id;
            let new = (2..)
                .map(|suffix| format!("{old}-{suffix}"))
                .find(|id| reserved.insert(id.clone()))
                .expect("account id suffix");
            if let Some(accent) = self.colors.get(old).copied() {
                self.colors.insert(new.clone(), accent);
            }
            if row.provider.relay() {
                if let Some(icon) = self.relay_icons.get(old).copied() {
                    self.relay_icons.insert(new.clone(), icon);
                }
            }
            row.id = new;
        }
    }
    pub fn save(&self) {
        let _ = self.save_checked();
    }
    pub(crate) fn save_checked(&self) -> Result<(), String> {
        let root = crate::model::config_dir();
        let data = serde_json::to_vec_pretty(&self.json()).map_err(|_| "无法生成额度配置")?;
        fs::create_dir_all(&root).map_err(|_| "无法创建额度配置目录")?;
        crate::model::atomic_write(&root.join(FILE), &data)
            .map_err(|_| "无法保存额度配置，原账号未变更".to_owned())
    }
    pub(crate) fn relay_icon(&self, row: &Account) -> RelayIcon {
        self.relay_icons
            .get(&row.id)
            .filter(|_| row.provider.relay())
            .copied()
            .unwrap_or_default()
    }
    pub(crate) fn set_relay_icon(&mut self, row: &Account, icon: RelayIcon) {
        if row.provider.relay() {
            match icon {
                RelayIcon::Key => {
                    self.relay_icons.remove(&row.id);
                }
                style => {
                    self.relay_icons.insert(row.id.clone(), style);
                }
            }
        }
    }
    pub fn selected_index(&self) -> Option<usize> {
        self.accounts
            .iter()
            .enumerate()
            .filter(|(_, row)| row.enabled)
            .min_by_key(|(_, row)| row.id != self.selected)
            .map(|(index, _)| index)
    }

    pub fn add(
        &mut self,
        provider: Provider,
        alias: String,
        source: PathBuf,
    ) -> Result<(), String> {
        use Provider::*;
        match provider {
            Codex => self.add_codex_profile(source, alias),
            Claude => self.import_claude(&source, &alias).map(|_| ()),
            ZCode => Err(ZCODE_RECONNECT.into()),
            Antigravity => Err("请从当前 Antigravity CLI 登录连接".into()),
            web if web.official_usage_page().is_some() => {
                Err(super::official_usage::official_only_message())
            }
            keyed if keyed.api_key() => Err("请使用 API Key 连接，无需登录 JSON".into()),
            _ => Err("请使用此来源的官方连接方式".into()),
        }
    }
    /// Rebind an explicitly selected local source in place. The row identity, pin,
    /// position and accent belong to the user's account row and survive the repair.
    pub(crate) fn reconnect_local_source(
        &mut self,
        id: &str,
        provider: Provider,
        alias: &str,
        path: PathBuf,
    ) -> Result<(), String> {
        if !matches!(provider, Provider::Claude | Provider::Codex) {
            return Err("此来源不支持导入本地额度".into());
        }
        let index = self
            .accounts
            .iter()
            .position(|row| row.id == id && row.provider == provider)
            .ok_or("原账号已移除，请重新添加")?;
        let mut verified = Self::default();
        verified.add(provider, alias.to_owned(), path)?;
        let binding = verified.accounts.pop().ok_or("没有找到可连接的官方来源")?;
        let profile = |path: &Path| {
            super::codex_client::profile(path).and_then(|p| std::fs::canonicalize(p).ok())
        };
        let canonical = (provider == Provider::Codex)
            .then(|| profile(&binding.source))
            .flatten();
        let duplicate = self.accounts.iter().enumerate().any(|(i, row)| {
            i != index
                && row.provider == provider
                && match provider {
                    Provider::Codex => canonical.is_some() && profile(&row.source) == canonical,
                    _ => binding.slot.is_some() && row.slot == binding.slot,
                }
        });
        if duplicate {
            return Err("这个来源已连接到另一个账号".into());
        }
        let row = &mut self.accounts[index];
        row.source = binding.source;
        row.slot = binding.slot;
        if !alias.trim().is_empty() {
            row.alias = alias.trim().into();
        }
        Ok(())
    }
    fn id_for_slot(&self, provider: Provider, slot: &str) -> Option<usize> {
        self.accounts
            .iter()
            .position(|row| row.provider == provider && row.slot.as_deref() == Some(slot))
    }
    fn available_id(&self, base: String) -> String {
        if self.accounts.iter().all(|row| row.id != base) {
            return base;
        }
        (2..)
            .map(|suffix| format!("{base}-{suffix}"))
            .find(|id| self.accounts.iter().all(|row| row.id != *id))
            .unwrap()
    }
    fn add_bound_row(&mut self, row: Account) -> String {
        let id = self.available_id(row.id);
        self.accounts.push(Account {
            id: id.clone(),
            ..row
        });
        id
    }
    fn import_claude(&mut self, path: &Path, alias: &str) -> Result<usize, String> {
        let (slot, _) = claude::record(path)?;
        if self.id_for_slot(Provider::Claude, &slot).is_some() {
            return Ok(0);
        }
        let alias = match alias.trim() {
            "" => "Claude Code",
            name => name,
        };
        let id = self.add_bound_row(Account {
            id: format!("Claude-{slot}"),
            provider: Provider::Claude,
            alias: alias.into(),
            source: path.into(),
            slot: Some(slot),
            pinned: false,
            enabled: true,
        });
        if self.selected.is_empty() {
            self.selected = id;
        }
        Ok(1)
    }
    pub(crate) fn connect_claude_code(&mut self, alias: &str) -> Result<usize, String> {
        let export = claude::code_path();
        claude::install_code_collector(&export)?;
        if claude::record(&export).is_err() {
            return Ok(0);
        }
        self.import_claude(&export, alias)
    }
    pub fn discover(&mut self) -> Discovery {
        let mut candidates = vec![(Provider::Claude, claude::code_path())];
        if let Some(root) = std::env::var_os("CODEX_HOME").filter(|v| !v.is_empty()) {
            candidates.push((Provider::Codex, PathBuf::from(root).join("auth.json")));
        }
        if let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
            candidates.push((
                Provider::Codex,
                PathBuf::from(home).join(".codex/auth.json"),
            ));
        }
        candidates.extend(
            self.accounts
                .iter()
                .filter(|row| row.provider == Provider::Codex)
                .map(|row| (row.provider, row.source.clone())),
        );
        let before = self.accounts.len();
        let notes = self.discover_files(&candidates);
        Discovery {
            added: self.accounts.len() - before,
            notes,
        }
    }
    pub(super) fn discover_files(&mut self, candidates: &[(Provider, PathBuf)]) -> Vec<String> {
        let mut visited = HashSet::new();
        let mut failures = std::collections::BTreeSet::new();
        for (provider, path) in candidates {
            if !visited.insert((provider, path)) || !path.is_file() {
                continue;
            }
            let result = match provider {
                Provider::Codex => self.add_codex_profile(path.clone(), String::new()),
                Provider::Claude if path.file_name().is_some_and(|n| n == "daozai-usage.json") => {
                    self.import_claude(path, "").map(|_| ())
                }
                _ => continue,
            };
            if let Err(reason) = result {
                failures.insert(reason);
            }
        }
        failures.into_iter().collect()
    }

    pub fn connect_deepseek(&mut self, slot: String, alias: String) -> String {
        let id = if let Some(i) = self.id_for_slot(Provider::DeepSeek, &slot) {
            let row = &mut self.accounts[i];
            row.alias = alias;
            row.enabled = true;
            row.id.clone()
        } else {
            self.add_bound_row(Account {
                id: format!("DeepSeek-{slot}"),
                provider: Provider::DeepSeek,
                alias,
                source: PathBuf::new(),
                slot: Some(slot),
                enabled: true,
                pinned: true,
            })
        };
        self.selected.clone_from(&id);
        id
    }
    pub fn reconnect_deepseek(
        &mut self,
        id: &str,
        slot: String,
        alias: String,
    ) -> Result<String, String> {
        if let Some(i) = self.id_for_slot(Provider::DeepSeek, &slot) {
            if self.accounts[i].id != id {
                return Err("这把 API Key 已连接到另一个账号".into());
            }
        }
        let row = self
            .accounts
            .iter_mut()
            .find(|row| row.provider == Provider::DeepSeek && row.id == id)
            .ok_or("原账号已移除，请重新添加")?;
        row.alias = alias;
        row.slot = Some(slot);
        self.selected = id.to_owned();
        Ok(id.to_owned())
    }

    pub(crate) fn connect_antigravity(&mut self, alias: &str) -> Result<String, String> {
        let source = antigravity::discover().ok_or(antigravity::CLI_MISSING)?;
        Ok(self.bind_antigravity(alias, source))
    }
    pub(super) fn bind_antigravity(&mut self, alias: &str, source: PathBuf) -> String {
        let canonical = "Antigravity-CLI";
        let version = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let slot = Some(format!("cli-{version}"));
        let name = alias.trim();
        let id = if let Some(row) = self
            .accounts
            .iter_mut()
            .find(|row| row.provider == Provider::Antigravity && row.id == canonical)
        {
            row.source = source;
            row.slot = slot;
            if !name.is_empty() {
                row.alias = name.into();
            }
            row.id.clone()
        } else {
            self.add_bound_row(Account {
                id: canonical.into(),
                provider: Provider::Antigravity,
                alias: if name.is_empty() { "Antigravity" } else { name }.into(),
                source,
                slot,
                enabled: true,
                pinned: false,
            })
        };
        self.selected.clone_from(&id);
        id
    }

    pub(crate) fn set_workbuddy_source(&mut self, target: Option<&str>, display: bool, label: &str) -> Result<String, String> {
        let workbuddy = Provider::WorkBuddy;
        let id = if let Some(target) = target {
            self.accounts.iter().find(|a| a.id == target && a.provider == workbuddy)
                .ok_or_else(|| crate::tr!("找不到这个 WorkBuddy 账号", "This WorkBuddy account was removed").to_owned())?.id.clone()
        } else {
            let selected = self.accounts.iter().find(|a| a.provider == workbuddy && a.id == self.selected);
            let mut matching = self.accounts.iter().filter(|a| a.provider == workbuddy);
            let first = matching.next();
            let only = first.filter(|_| matching.next().is_none());
            let known = self.accounts.iter().find(|a| super::workbuddy::uses_display(a)).or(selected).or(only);
            if let Some(row) = known {
                row.id.clone()
            } else {
                let alias = label.trim();
                self.add_bound_row(Account {
                    id: "WorkBuddy-local".into(), provider: workbuddy,
                    alias: if alias.is_empty() { crate::tr!("本机 WorkBuddy", "Local WorkBuddy") } else { alias }.into(),
                    source: PathBuf::new(), slot: None, enabled: true, pinned: true,
                })
            }
        };
        for row in &mut self.accounts {
            if row.id == id && row.provider == workbuddy {
                row.source = if display { super::workbuddy::DISPLAY_SOURCE.into() } else { PathBuf::new() };
            } else if display && super::workbuddy::uses_display(row) {
                // There is only one current wallet window, regardless of how many
                // separately authorized WorkBuddy accounts the user has saved.
                row.source.clear();
            }
        }
        Ok(id)
    }

    pub(crate) fn bind_workbuddy(&mut self, id: &str, slot: String, alias: String) -> Result<String, String> {
        if !super::workbuddy::valid_slot(&slot) {
            return Err("WorkBuddy 授权账号标识无效".into());
        }
        let provider = Provider::WorkBuddy;
        if self.id_for_slot(provider, &slot).is_some_and(|i| self.accounts[i].id != id) {
            return Err("这个 WorkBuddy 账号已在列表中".into());
        }
        let row = self.accounts.iter_mut().find(|row| row.provider == provider && row.id == id)
            .ok_or("原账号已移除，请重新添加")?;
        if row.slot.as_deref().is_some_and(|old| super::workbuddy::valid_slot(old) && old != slot) {
            return Err("请使用原先绑定的 WorkBuddy 账号".into());
        }
        row.slot = Some(slot);
        if super::workbuddy::uses_display(row) { row.source.clear(); }
        if !alias.is_empty() {
            row.alias = alias;
        }
        self.selected = id.to_owned();
        Ok(id.to_owned())
    }

    pub(crate) fn connect_workbuddy(&mut self, slot: String, alias: String) -> String {
        let provider = Provider::WorkBuddy;
        let id = if let Some(i) = self.id_for_slot(provider, &slot) {
            let row = &mut self.accounts[i];
            row.enabled = true;
            if super::workbuddy::uses_display(row) { row.source.clear(); }
            if !alias.is_empty() {
                row.alias = alias;
            }
            row.id.clone()
        } else {
            self.add_bound_row(Account {
                id: format!("WorkBuddy-{slot}"),
                provider,
                alias,
                source: PathBuf::new(),
                slot: Some(slot),
                enabled: true,
                pinned: true,
            })
        };
        self.selected.clone_from(&id);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workbuddy_only_one_row_follows_the_wallet_and_transferring_it_keeps_both_accounts() {
        let row = |id: &str, ch: &str| Account { id:id.into(), provider:Provider::WorkBuddy,
            alias:format!("我的{id}"), source:PathBuf::new(), slot:Some(ch.repeat(64)), enabled:id!="A", pinned:id=="A" };
        let a = row("A","a");
        let b = row("B","b");
        let mut cfg = Config { accounts: vec![a.clone(),b.clone()], selected:b.id.clone(), ..Config::default() };
        assert_eq!(cfg.set_workbuddy_source(None,true,"").unwrap(),b.id);
        assert!(super::super::workbuddy::uses_display(&cfg.accounts[1]));
        assert_eq!(cfg.set_workbuddy_source(Some(&a.id),true,"").unwrap(),a.id);
        assert!(super::super::workbuddy::uses_display(&cfg.accounts[0]));
        assert_eq!(cfg.accounts[1],b);
        assert!(!cfg.accounts[0].enabled && cfg.accounts[0].pinned);
        assert_eq!(cfg.set_workbuddy_source(None,true,"").unwrap(),a.id);
        assert_eq!(cfg.accounts.len(),2);
        cfg.set_workbuddy_source(Some(&a.id),false,"").unwrap();
        assert_eq!(cfg.accounts,[a,b]);
    }
    #[test]
    fn changing_local_profile_preserves_row_and_rejects_another_existing_account() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("dabai-binding-{}-{unique}", std::process::id()));
        let locations = ["personal", "team", "moved"].map(|name| dir.join(name));
        for path in &locations {
            std::fs::create_dir_all(path).unwrap();
        }
        let mut config = Config::default();
        for path in &locations[..2] {
            config
                .add(Provider::Codex, String::new(), path.clone())
                .unwrap();
        }
        let id = config.accounts[0].id.clone();
        config.accounts[0].enabled = false;
        config.accounts[0].pinned = true;
        config.colors.insert(id.clone(), Accent::Blue);
        let snapshot = config.clone();
        assert!(config
            .reconnect_local_source(&id, Provider::Codex, "", locations[1].clone())
            .is_err());
        assert_eq!(config, snapshot);
        config
            .reconnect_local_source(&id, Provider::Codex, "new name", locations[2].clone())
            .unwrap();
        assert_eq!(config.accounts.len(), 2);
        assert_eq!(config.accounts[1], snapshot.accounts[1]);
        assert_eq!(config.accounts[0].id, id);
        assert_eq!(config.accounts[0].alias, "new name");
        assert!(config.accounts[0].pinned && !config.accounts[0].enabled);
        assert_eq!(config.colors, snapshot.colors);
        assert_eq!(config.selected, snapshot.selected);
        assert_eq!(
            config.accounts[0].source,
            std::fs::canonicalize(&locations[2])
                .unwrap()
                .join("auth.json")
        );
        for path in locations {
            std::fs::remove_dir(path).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn mixed_generations_preserve_separate_profiles_and_saved_order() {
        let doc = json!({"selected":"home","jimeng_position":2,"colors":{"home":"blue"},"accounts":[
            {"id":"home","provider":"Codex","source":"A/auth.json","alias":"home","pinned":true},
            {"id":"home","provider":"Codex","source":"B/auth.json","alias":"work","enabled":false},
            {"id":"unknown","provider":"not-a-service","source":"ignore","alias":"x"},
            {"id":"home-2","provider":"Gemini","source":"","alias":"mobile","slot":"ref"},
            {"id":"laptop","provider":"grokbot","source":"","alias":"backup","slot":17,"pinned":null}
        ]});
        let config = Config::from_json(&doc);
        assert_eq!(
            config
                .accounts
                .iter()
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            ["home", "home-3", "home-2", "laptop"]
        );
        assert_eq!(config.accounts[1].source, PathBuf::from("B/auth.json"));
        assert_eq!(
            (config.selected.as_str(), config.jimeng_position),
            ("home", Some(2))
        );
        assert_eq!(config.colors["home-3"], Accent::Blue);
        assert_eq!(config.accounts[0].pinned, true);
        assert!(!config.accounts[1].enabled);
        assert!(config.accounts[2].official_usage_page().is_some());
        assert_eq!(config.accounts[3].slot, None);
        assert_eq!(config, Config::from_json(&config.json()));
        let payload = super::super::Snapshot {
            at: 17,
            ..Default::default()
        };
        let stale = json!({"home":{"provider":"Codex","slot":null,"source":"B/auth.json","snapshot":payload}});
        assert!(config.accounts[0].cached_snapshot(&stale).is_none());
    }
}
