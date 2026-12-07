//! State persisted by this app only. Quota account records contain a slot reference.
use super::{Config, Provider};
use std::{fs, io::ErrorKind, path::PathBuf, sync::Mutex};
static JOURNAL: Mutex<()> = Mutex::new(());

pub(super) fn script_path(slot: &str) -> Result<PathBuf, String> {
    let token = slot.strip_prefix("script-").ok_or("脚本引用无效")?;
    if token.len() != 48 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("脚本引用无效".into());
    }
    Ok(crate::model::config_dir()
        .join("credentials")
        .join(format!("relay-script-{token}.bin")))
}
#[cfg(windows)]
fn entry(slot: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("Daozai.ApiQuota", slot).map_err(|_| "无法连接 Windows 凭据管理器".into())
}
#[cfg(windows)]
pub(super) fn load(slot: &str) -> Result<String, String> {
    if !slot.starts_with("script-") {
        return entry(slot)?
            .get_password()
            .map_err(|_| "请重新连接账号以读取额度".into());
    }
    let bytes = fs::read(script_path(slot)?).map_err(|_| "找不到保存的查询配置")?;
    let bytes = super::super::private_settings::protect(&bytes, false)?;
    String::from_utf8(bytes).map_err(|_| "无法还原查询配置".into())
}
#[cfg(windows)]
pub(super) fn save(slot: &str, plain: &str) -> Result<(), String> {
    if !slot.starts_with("script-") {
        return entry(slot)?
            .set_password(plain)
            .map_err(|_| "Windows 未能保存凭据".into());
    }
    let path = script_path(slot)?;
    let cipher = super::super::private_settings::protect(plain.as_bytes(), true)?;
    write(&path, &cipher)
}
#[cfg(not(windows))]
pub(super) fn save(_: &str, _: &str) -> Result<(), String> {
    Err("保存账号凭据需要 Windows".into())
}
#[cfg(not(windows))]
pub(super) fn load(_: &str) -> Result<String, String> {
    Err("读取账号凭据需要 Windows".into())
}
fn write(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|_| "无法创建本地凭据目录")?;
    }
    crate::model::atomic_write(path, bytes).map_err(|_| "本地凭据记录未能保存".into())
}
pub(super) fn delete_slot(slot: &str) -> Result<(), String> {
    if slot.starts_with("script-") {
        return match fs::remove_file(script_path(slot)?) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err("下次启动会重试清理查询配置".into()),
            _ => Ok(()),
        };
    }
    #[cfg(windows)]
    {
        return match entry(slot)?.delete_credential() {
            Err(keyring::Error::NoEntry) | Ok(()) => Ok(()),
            Err(_) => Err("Windows 凭据暂时无法移除".into()),
        };
    }
    #[cfg(not(windows))]
    Err("清理凭据需要 Windows".into())
}
fn journal() -> PathBuf {
    crate::model::config_dir().join("ai-quota-vault-cleanup.json")
}
fn pending() -> Result<Vec<String>, String> {
    match fs::read(journal()) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| "凭据清理记录损坏".into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(_) => Err("无法读取凭据清理记录".into()),
    }
}
fn persist(slots: &[String]) -> Result<(), String> {
    write(
        &journal(),
        &serde_json::to_vec(slots).map_err(|_| "无法编码凭据引用")?,
    )
}
pub fn queue_cleanup(slot: &str) -> Result<(), String> {
    let _lock = JOURNAL.lock().unwrap_or_else(|p| p.into_inner());
    let mut actions = pending()?;
    if actions.iter().all(|s| s != slot) {
        actions.push(slot.to_owned());
        persist(&actions)?;
    }
    Ok(())
}
pub(super) fn retained_cleanup(
    slots: Vec<String>,
    active: &[&str],
    mut remove: impl FnMut(&str) -> Result<(), String>,
) -> Vec<String> {
    let mut retry = Vec::new();
    for slot in slots {
        if !active.contains(&slot.as_str()) && remove(&slot).is_err() {
            retry.push(slot);
        }
    }
    retry
}
pub(super) fn persisted_active_slots(doc: &serde_json::Value) -> Result<Vec<String>, String> {
    #[derive(serde::Deserialize)]
    struct References<'a> {
        #[serde(borrow)]
        accounts: Vec<Ref<'a>>,
    }
    #[derive(serde::Deserialize)]
    struct Ref<'a> {
        #[serde(rename = "id")]
        _id: &'a str,
        #[serde(rename = "alias")]
        _alias: &'a str,
        #[serde(rename = "source")]
        _source: &'a str,
        provider: &'a str,
        slot: Option<&'a str>,
    }
    let saved: References =
        serde::Deserialize::deserialize(doc).map_err(|_| "账号配置不完整，凭据清理已暂停")?;
    let mut slots = Vec::new();
    for account in saved.accounts {
        // Require the complete persisted identity even when that provider uses an external page.
        let provider = Provider::parse(account.provider).ok_or("未知账号类型，凭据清理已暂停")?;
        if provider.api_key() {
            slots.push(
                account
                    .slot
                    .filter(|id| !id.is_empty())
                    .ok_or("账号没有凭据引用，清理已暂停")?
                    .to_owned(),
            );
        }
    }
    Ok(slots)
}
pub fn cleanup_pending(config: &Config) -> Result<(), String> {
    let _lock = JOURNAL.lock().unwrap_or_else(|p| p.into_inner());
    let queued = pending()?;
    if queued.is_empty() {
        return Ok(());
    }
    let file = fs::File::open(crate::model::config_dir().join("ai-quota.json"))
        .map_err(|_| "尚无法确认磁盘上的账号")?;
    let saved = serde_json::from_reader(file).map_err(|_| "无法验证磁盘上的额度设置")?;
    let on_disk = persisted_active_slots(&saved)?;
    let active: Vec<&str> = on_disk
        .iter()
        .map(String::as_str)
        .chain(
            config
                .accounts
                .iter()
                .filter(|a| a.provider.api_key())
                .filter_map(|a| a.slot.as_deref()),
        )
        .collect();
    let left = retained_cleanup(queued, &active, delete_slot);
    persist(&left)?;
    if left.is_empty() {
        Ok(())
    } else {
        Err("部分过期凭据将于下次启动时继续清理".into())
    }
}
