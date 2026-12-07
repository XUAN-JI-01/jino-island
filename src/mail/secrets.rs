//! An account's existing credential ID survives application upgrades.
#[cfg(test)]
mod fixtures {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Mutex},
    };
    pub(super) static STORE: LazyLock<Mutex<HashMap<String, Option<String>>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));
    pub(crate) struct Temporary(pub(super) String);
    impl Drop for Temporary {
        fn drop(&mut self) {
            STORE.lock().unwrap().remove(&self.0);
        }
    }
}
#[cfg(test)]
pub(super) fn temporary_account(id: &str) -> fixtures::Temporary {
    let key = id.to_ascii_lowercase();
    fixtures::STORE.lock().unwrap().insert(key.clone(), None);
    fixtures::Temporary(key)
}
#[cfg(windows)]
fn entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(super::SERVICE, &id.to_ascii_lowercase()).map_err(|_| {
        crate::tr!(
            "无法访问 Windows 凭据管理器。",
            "Windows Credential Manager is unavailable."
        )
        .to_owned()
    })
}
pub fn save(id: &str, password: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(value) = fixtures::STORE
        .lock()
        .unwrap()
        .get_mut(&id.to_ascii_lowercase())
    {
        *value = Some(password.into());
        return Ok(());
    }
    #[cfg(windows)]
    {
        entry(id)?.set_password(password).map_err(|_| {
            crate::tr!("未能保存邮箱授权码。", "Could not save the app password.").into()
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (id, password);
        Err(crate::tr!(
            "需要 Windows 凭据管理器。",
            "Windows Credential Manager is required."
        )
        .into())
    }
}
pub fn load(id: &str) -> Result<String, String> {
    let missing = || crate::tr!("没有保存授权码", "No app password saved").to_owned();
    #[cfg(test)]
    if let Some(value) = fixtures::STORE
        .lock()
        .unwrap()
        .get(&id.to_ascii_lowercase())
    {
        return value.clone().ok_or_else(missing);
    }
    #[cfg(windows)]
    {
        entry(id)?.get_password().map_err(|_| missing())
    }
    #[cfg(not(windows))]
    {
        let _ = id;
        Err(missing())
    }
}
pub fn delete(id: &str) {
    #[cfg(test)]
    if let Some(value) = fixtures::STORE
        .lock()
        .unwrap()
        .get_mut(&id.to_ascii_lowercase())
    {
        *value = None;
        return;
    }
    #[cfg(windows)]
    if let Ok(secret) = entry(id) {
        let _ = secret.delete_credential();
    }
    #[cfg(not(windows))]
    let _ = id;
}
