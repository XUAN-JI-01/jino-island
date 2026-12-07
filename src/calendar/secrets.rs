//! Account keys retain their historical service and username for installed users.
use super::Config;
#[cfg(windows)]
fn record(account: &Config) -> Result<keyring::Entry, String> {
    keyring::Entry::new(super::SERVICE, &account.credential_id()).map_err(|_| {
        crate::tr!(
            "无法打开 Windows 凭据管理器。",
            "Windows Credential Manager is unavailable."
        )
        .into()
    })
}
pub fn save(account: &Config, pass: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        record(account)?.set_password(pass).map_err(|_| {
            crate::tr!(
                "无法保存日历密码。",
                "Could not save the calendar password."
            )
            .into()
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (account, pass);
        Err(crate::tr!(
            "需要 Windows 凭据管理器。",
            "Windows Credential Manager is required."
        )
        .into())
    }
}
pub fn load(account: &Config) -> Result<String, String> {
    #[cfg(windows)]
    {
        record(account)?
            .get_password()
            .map_err(|_| crate::tr!("没有保存密码", "No saved password").into())
    }
    #[cfg(not(windows))]
    {
        let _ = account;
        Err(crate::tr!(
            "需要 Windows 凭据管理器。",
            "Windows Credential Manager is required."
        )
        .into())
    }
}
pub fn delete(account: &Config) {
    #[cfg(windows)]
    if let Ok(e) = record(account) {
        let _ = e.delete_credential();
    }
    #[cfg(not(windows))]
    let _ = account;
}
