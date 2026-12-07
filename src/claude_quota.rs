//! Claude Code publishes subscription windows to a user-configured status line.
use super::{Account, Snapshot, Window};
use serde_json::{json, Value};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const EXPORT: &str = "daozai-usage.json";
const HOOK: &str = "daozai-statusline.ps1";
const PREFIX: &str = "statusline-v2-";
pub(crate) const SITE: &str = "https://claude.ai/settings/usage";

pub(super) fn code_path() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(".claude")
        })
        .join(EXPORT)
}
pub(super) fn supports(account: &Account) -> bool {
    account.source.file_name().is_some_and(|n| n == EXPORT)
        && account
            .slot
            .as_deref()
            .and_then(|s| s.strip_prefix(PREFIX))
            .is_some_and(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
}
fn read(path: &Path, max: u64) -> Result<Value, String> {
    let file = fs::File::open(path)
        .map_err(|_| "尚未收到 Claude Code 状态栏的额度，请在 Claude Code 中完成一次对话")?;
    let mut data = Vec::new();
    file.take(max + 1)
        .read_to_end(&mut data)
        .map_err(|_| "读取 Claude Code 数据失败")?;
    if data.len() as u64 > max {
        return Err("Claude Code 输出超出限制".into());
    }
    serde_json::from_slice(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data))
        .map_err(|_| "Claude Code JSON 暂不可用".into())
}
pub(super) fn record(path: &Path) -> Result<(String, Snapshot), String> {
    if !path.file_name().is_some_and(|n| n == EXPORT) {
        return Err("请选择由 Claude Code 状态栏导出的 daozai-usage.json".into());
    }
    let data = read(path, 32 * 1024)?;
    let identity = data["identity"]
        .as_str()
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .filter(|_| data["version"].as_u64() == Some(2))
        .ok_or("尚无已核验身份的 Claude Code 状态栏记录")?;
    let now = chrono::Utc::now().timestamp();
    let at = data["at"]
        .as_i64()
        .filter(|&t| t > 0 && t <= now + 60)
        .ok_or("Claude Code 的记录时间无效")?;
    let mut result = Snapshot {
        at,
        ..Default::default()
    };
    for (key, label, seconds) in [
        ("five_hour", "5 小时", 18_000),
        ("seven_day", "本周", 604_800),
    ] {
        let item = &data["rate_limits"][key];
        let Some(used) = item["used_percentage"]
            .as_f64()
            .filter(|p| (0.0..=100.0).contains(p))
        else {
            continue;
        };
        let reset = item["resets_at"].as_i64().filter(|t| *t > 0);
        if reset.is_some_and(|t| t <= now) {
            continue;
        }
        result.windows.push(Window {
            label: label.into(),
            seconds: Some(seconds),
            remaining: (100.0 - used) as f32,
            reset,
            amount: None,
        });
    }
    if result.windows.is_empty() {
        return Err("等待 Claude Code 状态栏提供有效额度，可前往官方查看".into());
    }
    Ok((format!("{PREFIX}{}", identity.to_ascii_lowercase()), result))
}
pub(super) fn fetch(account: &Account) -> Result<Snapshot, String> {
    if !supports(account) {
        return Err(super::official_usage::official_only_message());
    }
    let (slot, reading) = record(&account.source)?;
    if account.slot.as_ref() != Some(&slot) {
        return Err("当前 Claude Code 的记录属于另一个账号".into());
    }
    Ok(reading)
}

/// Upgrade only the unmodified helper that this product installed in older versions.
/// A stale hook should never continue to harvest old login files after an upgrade.
pub(super) fn update_prior_collector(account: &Account) {
    if account.provider != super::Provider::Claude
        || !account.source.file_name().is_some_and(|n| n == EXPORT)
        || !account
            .slot
            .as_deref()
            .is_some_and(|s| s.starts_with("code-"))
    {
        return;
    }
    let helper = account.source.with_file_name(HOOK);
    let Ok(file) = fs::File::open(&helper) else {
        return;
    };
    let mut raw = Vec::new();
    if file.take(8193).read_to_end(&mut raw).is_err() || raw.len() > 8192 {
        return;
    }
    let Ok(script) = std::str::from_utf8(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw)) else {
        return;
    };
    let digest = ring::digest::digest(
        &ring::digest::SHA256,
        script.replace("\r\n", "\n").as_bytes(),
    );
    const PRIOR: [u8; 32] = [
        0x3e, 0xd0, 0xb3, 0x4d, 0x74, 0x72, 0xc9, 0xb0, 0x13, 0x0d, 0x46, 0xca, 0xab, 0x72, 0xe3,
        0x20, 0x6d, 0xc4, 0x0b, 0x03, 0xb5, 0xce, 0xd3, 0x83, 0x3f, 0x8b, 0xb5, 0x7f, 0x80, 0x71,
        0x4a, 0x16,
    ];
    if digest.as_ref() == PRIOR {
        let body = format!(
            "\u{feff}{}",
            include_str!("../scripts/claude-statusline.ps1")
        );
        let _ = crate::model::atomic_write(&helper, body.as_bytes());
    }
}
pub(super) fn install_code_collector(path: &Path) -> Result<(), String> {
    let dir = path
        .parent()
        .filter(|dir| dir.is_dir())
        .ok_or("请先配置 Claude Code")?;
    let settings_path = dir.join("settings.json");
    let mut settings = if settings_path.exists() {
        read(&settings_path, 1024 * 1024)?
    } else {
        json!({})
    };
    if !settings.is_object() {
        return Err("Claude Code 设置应为 JSON 对象".into());
    }
    let helper = dir.join(HOOK);
    let shared = helper.to_string_lossy().replace('\\', "/");
    if shared.contains(['"', '\r', '\n']) {
        return Err("此 Claude Code 目录无法用于设置状态栏命令".into());
    }
    let command=format!("powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy RemoteSigned -File \"{shared}\"");
    let old=format!("powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -File \"{shared}\"");
    let installed = settings["statusLine"]["command"].as_str();
    if !settings["statusLine"].is_null() && installed != Some(&command) && installed != Some(&old) {
        return Err("已保留自定义状态栏。可单独导入它生成的额度文件，或前往官方查看。".into());
    }
    let script = format!(
        "\u{feff}{}",
        include_str!("../scripts/claude-statusline.ps1")
    );
    crate::model::atomic_write(&helper, script.as_bytes()).map_err(|_| "保存额度采集脚本失败")?;
    if installed != Some(&command) {
        settings["statusLine"] = json!({"type":"command","command":command});
        crate::model::atomic_write(
            &settings_path,
            &serde_json::to_vec_pretty(&settings).map_err(|_| "序列化 Claude Code 设置失败")?,
        )
        .map_err(|_| "保存 Claude Code 状态栏设置失败")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn isolated(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("dabai-statusline-{name}-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        path
    }
    #[test]
    fn exports_cannot_be_reused_for_another_account_or_read_from_client_storage() {
        let path = isolated("export").join(EXPORT);
        let identity = "a".repeat(64);
        fs::write(&path,json!({"version":2,"identity":identity,"at":chrono::Utc::now().timestamp(),"rate_limits":{"five_hour":{"used_percentage":25.0}}}).to_string()).unwrap();
        let (slot, s) = record(&path).unwrap();
        assert_eq!(s.windows[0].remaining, 75.);
        let mut a = Account {
            id: "my-row".into(),
            provider: super::super::Provider::Claude,
            alias: "mine".into(),
            source: path.clone(),
            slot: Some(slot),
            enabled: true,
            pinned: false,
        };
        assert!(fetch(&a).is_ok());
        a.slot = Some(format!("{PREFIX}{}", "b".repeat(64)));
        assert!(fetch(&a).is_err());
        assert!(record(&path.with_file_name("config.json")).is_err());
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn opt_in_preserves_user_status_line_and_unrelated_preferences() {
        let dir = isolated("install");
        let path = dir.join(EXPORT);
        let settings = dir.join("settings.json");
        let original = br#"{"statusLine":{"command":"custom-status.exe"},"theme":"dark"}"#;
        fs::write(&settings, original).unwrap();
        assert!(install_code_collector(&path).is_err());
        assert_eq!(fs::read(&settings).unwrap(), original);
        fs::write(&settings, br#"{"theme":"dark"}"#).unwrap();
        install_code_collector(&path).unwrap();
        let new = read(&settings, 8192).unwrap();
        assert_eq!(new["theme"], "dark");
        assert_eq!(new["statusLine"]["type"], "command");
        fs::remove_file(dir.join(HOOK)).unwrap();
        fs::remove_file(settings).unwrap();
    }
}
