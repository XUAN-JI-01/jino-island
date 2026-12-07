//! Validate the user's chosen quota endpoint first, then bind its credential to an account.
use super::{
    plans::{self, PlanProvider},
    relay::{self, Kind},
    Account, Config, Provider, Snapshot,
};
use serde::{Deserialize, Serialize};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Instant,
};
#[path = "relay_quota/vault.rs"]
mod vault;
pub use vault::{cleanup_pending, queue_cleanup};
#[cfg(test)]
use vault::{delete_slot, persisted_active_slots, retained_cleanup, script_path};
use vault::{load, save};

#[derive(Serialize, Deserialize)]
struct NewApiUserToken {
    access_token: String,
    user_id: String,
}
fn saved_as<T: serde::de::DeserializeOwned>(account: &Account, provider: Provider) -> Option<T> {
    if account.provider != provider {
        return None;
    }
    let raw = load(account.slot.as_deref()?).ok()?;
    serde_json::from_str(&raw).ok()
}
pub fn new_api_user_id(account: &Account) -> Option<String> {
    saved_as::<NewApiUserToken>(account, Provider::NewApi).map(|user| user.user_id)
}
pub fn custom_credentials(account: &Account) -> Option<relay::script::Credential> {
    saved_as(account, Provider::RelayCustom)
}

fn endpoint(provider: Provider, value: &str) -> Result<String, String> {
    match provider {
        Provider::OpenCodeGo => Ok(String::new()),
        Provider::MiniMax | Provider::Glm => match value {
            "" | "cn" => Ok("cn".into()),
            "global" => Ok("global".into()),
            _ => Err("请先指定账号所属地区".into()),
        },
        other if other.relay() => relay::site_url(value, provider == Provider::RelayCustom),
        _ => Err("该账号使用其他授权方式".into()),
    }
}
fn cancelled(flag: Option<&AtomicBool>) -> bool {
    flag.is_some_and(|f| f.load(Ordering::Acquire))
}
fn relay_kind(provider: Provider) -> Option<Kind> {
    match provider {
        Provider::NewApi => Some(Kind::NewApi),
        Provider::OneApi => Some(Kind::OneApi),
        Provider::Sub2Api => Some(Kind::Sub2Api),
        Provider::RelayGeneral => Some(Kind::General),
        _ => None,
    }
}
fn quota_provider(kind: Kind) -> Provider {
    match kind {
        Kind::NewApi => Provider::NewApi,
        Kind::Sub2Api => Provider::Sub2Api,
        Kind::OneApi => Provider::OneApi,
        Kind::General => Provider::RelayGeneral,
    }
}
type Lookup = Result<Snapshot, (String, u64)>;
fn request(
    agent: &ureq::Agent,
    provider: Provider,
    raw: &str,
    secret: &str,
    flag: Option<&AtomicBool>,
) -> Lookup {
    let stop = || cancelled(flag);
    if stop() {
        return Err(("已取消连接".into(), 0));
    }
    let endpoint = endpoint(provider, raw).map_err(|s| (s, 0))?;
    if provider == Provider::RelayCustom {
        let recipe =
            serde_json::from_str(secret).map_err(|_| ("无法读取已保存的自定义查询".into(), 0))?;
        return relay::script::request(agent, &endpoint, &recipe, stop);
    }
    if provider == Provider::NewApi && secret.starts_with('{') {
        let user: NewApiUserToken = serde_json::from_str(secret)
            .map_err(|_| ("请重新输入用户 Token 和用户 ID".into(), 0))?;
        return relay::request_new_api_user(
            agent,
            &endpoint,
            &user.access_token,
            &user.user_id,
            stop,
        );
    }
    if let Some(kind) = relay_kind(provider) {
        return relay::request_cancellable(agent, kind, &endpoint, secret, stop);
    }
    let plan = match (provider, endpoint.as_str()) {
        (Provider::OpenCodeGo, _) => PlanProvider::OpenCodeGo,
        (Provider::MiniMax, "cn") => PlanProvider::MiniMaxChina,
        (Provider::MiniMax, "global") => PlanProvider::MiniMaxGlobal,
        (Provider::Glm, "cn") => PlanProvider::GlmChina,
        (Provider::Glm, "global") => PlanProvider::GlmGlobal,
        _ => return Err(("暂不支持查询该账号".into(), 0)),
    };
    plans::request(agent, plan, secret)
}
pub fn fetch(agent: &ureq::Agent, account: &Account) -> Lookup {
    let slot = account
        .slot
        .as_deref()
        .ok_or_else(|| ("账号尚未连接".to_owned(), 0))?;
    let secret = load(slot).map_err(|s| (s, 0))?;
    request(
        agent,
        account.provider,
        &account.source.to_string_lossy(),
        &secret,
        None,
    )
}

pub struct Validated {
    provider: Provider,
    source: String,
    alias: String,
    key: String,
    snapshot: Snapshot,
}
pub struct Connected {
    pub snapshot: Snapshot,
    pub provider: Provider,
    pub alias: String,
    pub source: String,
    pub slot: String,
}
impl Validated {
    pub fn finish(self) -> Result<Connected, String> {
        use ring::rand::{SecureRandom, SystemRandom};
        use std::fmt::Write;
        let mut nonce = [0u8; 24];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| "Windows 未能生成凭据引用")?;
        let mut slot = String::with_capacity(55);
        if self.provider == Provider::RelayCustom {
            slot.push_str("script-");
        }
        for byte in nonce {
            write!(slot, "{byte:02x}").expect("writing into a String");
        }
        // If the app exits between the vault write and saving the account, this reference can be retired.
        queue_cleanup(&slot)?;
        save(&slot, &self.key)?;
        Ok(Connected {
            provider: self.provider,
            source: self.source,
            alias: self.alias,
            snapshot: self.snapshot,
            slot,
        })
    }
}

static VALIDATING: AtomicBool = AtomicBool::new(false);
struct ValidationSlot;
impl Drop for ValidationSlot {
    fn drop(&mut self) {
        VALIDATING.store(false, Ordering::Release);
    }
}
struct Candidate {
    provider: Provider,
    source: String,
    alias: String,
    key: String,
    auto: bool,
}
impl Candidate {
    fn verify(self, flag: &AtomicBool) -> Result<Validated, String> {
        if cancelled(Some(flag)) {
            return Err("已取消连接".into());
        }
        let source = endpoint(self.provider, &self.source)?;
        let key = self.key.trim();
        let structured = self.provider == Provider::RelayCustom
            || (self.provider == Provider::NewApi && !self.auto && key.starts_with('{'));
        if !structured
            && (key.is_empty()
                || key.len() > 8192
                || key.chars().any(|c| c.is_control() || c.is_whitespace()))
        {
            return Err("请输入有效的 API Key".into());
        }
        let (provider, snapshot) = if self.auto {
            let (kind, result) = relay::detect_cancellable(
                super::http_agent_with_connect_timeout,
                &source,
                key,
                || cancelled(Some(flag)),
            )
            .map_err(|e| e.0)?;
            (quota_provider(kind), result)
        } else {
            (
                self.provider,
                request(
                    &super::http_agent(),
                    self.provider,
                    &source,
                    key,
                    Some(flag),
                )
                .map_err(|e| e.0)?,
            )
        };
        if cancelled(Some(flag)) {
            return Err("已取消连接".into());
        }
        let requested = self.alias.trim();
        let alias = if !requested.is_empty() {
            requested.to_owned()
        } else if self.auto {
            url::Url::parse(&source)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_else(|| "中转站".into())
        } else {
            provider.name().to_owned()
        };
        Ok(Validated {
            source,
            provider,
            alias,
            key: key.to_owned(),
            snapshot,
        })
    }
}
pub struct Connect {
    rx: mpsc::Receiver<Result<Validated, String>>,
    cancel: Arc<AtomicBool>,
    deadline: Option<Instant>,
}
impl Drop for Connect {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Connect {
    fn submit(task: Candidate) -> Self {
        let (sender, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let deadline = task.auto.then(|| Instant::now() + relay::AUTO_TIMEOUT);
        if VALIDATING
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let flag = Arc::clone(&cancel);
            let permit = ValidationSlot;
            // The permit is also released if OS thread creation fails.
            let _ = std::thread::Builder::new()
                .name("dabai-quota-validation".into())
                .spawn(move || {
                    let result = task.verify(&flag);
                    drop(permit);
                    let _ = sender.send(result);
                });
        } else {
            let _ = sender.send(Err("上一次账号验证仍在进行".into()));
        }
        Self {
            rx,
            cancel,
            deadline,
        }
    }
    pub fn start(provider: Provider, source: String, alias: String, key: String) -> Self {
        Self::submit(Candidate {
            provider,
            source,
            alias,
            key,
            auto: false,
        })
    }
    pub fn start_auto(source: String, alias: String, key: String) -> Self {
        Self::submit(Candidate {
            provider: Provider::NewApi,
            source,
            alias,
            key,
            auto: true,
        })
    }
    pub fn start_new_api_user(
        source: String,
        alias: String,
        token: String,
        user_id: String,
    ) -> Self {
        let user = NewApiUserToken {
            access_token: token.trim().to_owned(),
            user_id: user_id.trim().to_owned(),
        };
        Self::start(
            Provider::NewApi,
            source,
            alias,
            serde_json::to_string(&user).expect("user fields are strings"),
        )
    }
    pub fn start_custom(source: String, alias: String, recipe: relay::script::Credential) -> Self {
        Self::start(
            Provider::RelayCustom,
            source,
            alias,
            serde_json::to_string(&recipe).expect("recipe fields are strings"),
        )
    }
    pub fn poll(&self) -> Option<Result<Validated, String>> {
        if self.deadline.is_some_and(|end| end <= Instant::now()) {
            self.cancel.store(true, Ordering::Release);
            return Some(Err("自动识别超时，请检查站点或选择协议".into()));
        }
        match self.rx.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("账号验证已中断，请重试".into())),
        }
    }
    #[cfg(test)]
    pub(crate) fn pending_test() -> (Self, Arc<AtomicBool>) {
        let (_tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        (
            Self {
                rx,
                deadline: None,
                cancel: cancel.clone(),
            },
            cancel,
        )
    }
}
impl Config {
    pub fn connect_api(
        &mut self,
        connected: &Connected,
        target: Option<&str>,
    ) -> Result<String, String> {
        let new_entry = || Account {
            id: format!("api-{}", connected.slot),
            provider: connected.provider,
            alias: connected.alias.clone(),
            source: PathBuf::from(&connected.source),
            slot: Some(connected.slot.clone()),
            enabled: true,
            pinned: false,
        };
        let Some(id) = target else {
            let account = new_entry();
            if !self.accounts.iter().any(|a| a.id == account.id) {
                self.accounts.push(account);
            }
            self.selected = format!("api-{}", connected.slot);
            return Ok(self.selected.clone());
        };
        let existing = self
            .accounts
            .iter_mut()
            .find(|a| a.id == id)
            .ok_or("原账号已移除，请重新添加")?;
        let migrate = existing.provider == Provider::ZCode && connected.provider == Provider::Glm;
        if existing.provider != connected.provider
            && !(existing.provider.relay() && connected.provider.relay())
            && !migrate
        {
            return Err("该账号不能切换至此服务".into());
        }
        if let Some(old) = existing
            .slot
            .as_deref()
            .filter(|slot| existing.provider.api_key() && *slot != connected.slot)
        {
            queue_cleanup(old)?;
        }
        existing.provider = connected.provider;
        existing.slot = Some(connected.slot.clone());
        existing.source = PathBuf::from(&connected.source);
        existing.alias.clone_from(&connected.alias);
        if !migrate {
            existing.enabled = true;
            self.selected = id.to_owned();
        }
        Ok(id.to_owned())
    }
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/api_quota.rs"
));
