//! Usage sources, durable user preferences and the asynchronous refresh boundary.
use std::path::PathBuf;

#[path = "antigravity_quota/mod.rs"]
pub(crate) mod antigravity;
#[path = "api_quota.rs"]
pub(crate) mod api;
#[path = "claude_quota.rs"]
pub(crate) mod claude;
mod codex_client;
mod connection;
#[path = "deepseek_quota.rs"]
pub(crate) mod deepseek;
pub(crate) mod kimi_session;
mod metrics;
mod official_usage;
#[path = "plan_quota.rs"]
pub(crate) mod plans;
mod preferences;
mod private_settings;
mod refresh;
mod registry;
#[path = "relay_quota.rs"]
pub(crate) mod relay;
mod source_order;
#[path = "quota/previous_credits.rs"]
pub(crate) mod workbuddy;

pub(crate) use connection::{http_agent, http_agent_with_connect_timeout, system_proxy};
pub(crate) use metrics::{cadence, display_label, reset};
pub use metrics::{parse, Amount, Snapshot, Window};
pub(crate) use official_usage::forget_legacy_account;
pub use preferences::Config;
pub use refresh::{Event, Service};
pub(crate) use registry::RelayIcon;
pub use registry::{Accent, Provider};
pub(crate) use source_order::{QuotaSource, SourceList};

pub(crate) const ZCODE_RECONNECT: &str =
    "请用 GLM Coding Plan 套餐 Key 重新连接。ZCode 体验额度可在官方客户端查看。";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: String,
    pub alias: String,
    pub provider: Provider,
    pub source: PathBuf,
    pub slot: Option<String>,
    pub enabled: bool,
    pub pinned: bool,
}
impl Account {
    pub(crate) fn can_refresh(&self) -> bool {
        self.enabled && self.provider != Provider::ZCode && self.official_usage_page().is_none()
    }
    fn same_binding(&self, other: &Account) -> bool {
        self.id == other.id
            && self.provider == other.provider
            && self.source == other.source
            && self.slot == other.slot
    }
}
pub struct Discovery {
    pub added: usize,
    pub notes: Vec<String>,
}
impl Discovery {
    pub fn message(&self) -> String {
        let headline = match self.added {
            0 => crate::tr!("未发现新的本机账号", "No new local accounts found").to_string(),
            count => crate::tr!("新增 {} 个账号", "Added {} accounts";count),
        };
        std::iter::once(headline.as_str())
            .chain(self.notes.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join("；")
    }
}

fn fetch(agent: &ureq::Agent, account: &Account) -> Result<Snapshot, (String, u64)> {
    use Provider::*;
    if account.official_usage_page().is_some() {
        return Err((official_usage::official_only_message(), 0));
    }
    match account.provider {
        Codex => codex_client::fetch(account),
        Claude => claude::fetch(account).map_err(|message| (message, 0)),
        Kimi => kimi_session::fetch(account),
        WorkBuddy => workbuddy::fetch(agent, account),
        Jimeng => crate::jimeng::fetch_profile(account).map_err(|message|(message,0)),
        DeepSeek => deepseek::fetch(agent, account),
        Antigravity => antigravity::fetch(&account.source),
        ZCode => Err((ZCODE_RECONNECT.to_owned(), 0)),
        candidate if candidate.api_key() => api::fetch(agent, account),
        _ => Err((official_usage::official_only_message(), 0)),
    }
}

#[cfg(test)]
use serde_json::{json, Value};
#[cfg(test)]
use std::{collections::HashMap, fs, path::Path};
#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/quota.rs"
));
