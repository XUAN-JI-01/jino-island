use super::{Account, Provider};

impl Provider {
    /// Account pages for personal plans without a supported external balance reader.
    pub(crate) fn official_usage_page(self) -> Option<&'static str> {
        match self {
            Self::Kiro => Some("https://app.kiro.dev/settings/account"),
            Self::Gemini => Some("https://gemini.google.com/usage"),
            Self::Doubao => Some("https://www.doubao.com/member/quota-management"),
            // Historical GrokBot accounts in this app used Cursor accounts and billing.
            Self::GrokBot => Some("https://cursor.com/dashboard?tab=usage"),
            _ => None,
        }
    }
}

impl Account {
    pub(crate) fn official_usage_page(&self) -> Option<&'static str> {
        match self.provider {
            Provider::Claude if !super::claude::supports(self) => Some(super::claude::SITE),
            Provider::Kimi if !super::kimi_session::supports(self) => Some(super::kimi_session::SITE),
            provider => provider.official_usage_page(),
        }
    }
}

pub(super) fn official_only_message() -> String {
    crate::tr!("此来源请前往官方查看额度", "View usage on this provider’s official site").into()
}

/// Removal applies only to records the island itself saved for this account.
/// Neither opening a provider's website nor migrating old settings reads a session.
pub(crate) fn forget_legacy_account(account: &Account) -> Result<(), String> {
    let Some(id) = account.slot.as_deref() else { return Ok(()) };
    if id.len() != 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Ok(());
    }
    let prefix = match account.provider {
        Provider::Gemini => "gemini",
        Provider::Doubao => "doubao",
        Provider::WorkBuddy => return super::workbuddy::forget_slot(id),
        Provider::GrokBot => {
            #[cfg(windows)]
            if account.source.as_os_str().is_empty() {
                let entry = keyring::Entry::new("Daozai.GrokBot", id).map_err(|error| error.to_string())?;
                match entry.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => {}
                    Err(error) => return Err(error.to_string()),
                }
            }
            return Ok(());
        }
        _ => return Ok(()),
    };
    let path = crate::model::config_dir().join("credentials").join(format!("{prefix}-{id}.bin"));
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrated_personal_accounts_keep_separate_ids_aliases_and_pins() {
        use super::super::Config;
        let persisted=serde_json::json!({"accounts":[
            {"id":"a","provider":"Claude","alias":"工作 Claude","slot":"old-hash","source":"legacy/config.json","pinned":true},
            {"id":"b","provider":"Kimi","alias":"个人 Kimi","source":"old/saved.json","enabled":false},
            {"id":"c","provider":"Kiro","alias":"工作 Kiro","source":"other/unknown.json"},
            {"id":"d","provider":"Kimi","alias":"家里的 Kimi","source":"other/backup.json","pinned":true},
            {"id":"e","provider":"Claude","alias":"笔记本","slot":"code-old","source":"old/daozai-usage.json"}],
            "selected":"d","jimeng_position":1});
        let config=Config::from_json(&persisted);
        assert_eq!(config.accounts.iter().map(|a|a.id.as_str()).collect::<Vec<_>>(),["a","b","c","d","e"]);
        assert_eq!((&config.selected,config.jimeng_position),(&"d".to_owned(),Some(1)));
        for account in &config.accounts{
            assert!(account.official_usage_page().is_some());
            assert!(!account.can_refresh());
        }
        assert_eq!(config.accounts[3].alias,"家里的 Kimi");
        assert!(!config.accounts[1].enabled && config.accounts[0].pinned);
        assert_eq!(Config::from_json(&config.json()),config);
    }

    #[test]
    fn browser_plan_accounts_keep_preferences_without_background_reads() {
        for provider in [Provider::Gemini, Provider::Doubao, Provider::GrokBot, Provider::Kiro] {
            let account = Account {
                id: "previous-account".into(), provider, alias: "个人".into(),
                source: "example-old-provider-file".into(), slot: None, enabled: true, pinned: true,
            };
            assert!(provider.official_usage_page().unwrap().starts_with("https://"));
            assert!(!account.can_refresh());
            assert!(account.cached_snapshot(&serde_json::json!({})).is_none());
            assert!(super::super::fetch(&super::super::http_agent(), &account).is_err());
        }
        assert!(Provider::DeepSeek.official_usage_page().is_none());
    }
}
