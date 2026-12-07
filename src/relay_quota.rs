//! Site quotas keep the issuer's units and authority (wallet, subscription or token).
use super::{Snapshot, Window};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[path = "relay_quota/protocol.rs"]
mod protocol;
#[path = "relay_script.rs"]
pub mod script;
#[path = "relay_quota/transport.rs"]
mod transport;

pub use protocol::{
    parse_general, parse_new_api, parse_new_api_user, parse_one_api, parse_sub2api,
};
pub use transport::{detect_cancellable, request_cancellable, request_new_api_user};
#[cfg(test)]
use transport::{detect_with, get, query, response_error, ProbeError};
use transport::{read_response, read_response_result};
pub const AUTO_TIMEOUT: Duration = Duration::from_secs(15);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_PROBE_REQUESTS: usize = 5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    General,
    Sub2Api,
    NewApi,
    OneApi,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::General => "通用余额",
            Self::Sub2Api => "Sub2API",
            Self::NewApi => "New API",
            Self::OneApi => "兼容计费接口",
        }
    }
    fn path(self) -> &'static str {
        match self {
            Self::General => "/user/balance",
            Self::Sub2Api => "/v1/usage",
            Self::NewApi => "/api/usage/token/",
            Self::OneApi => "/dashboard/billing/subscription",
        }
    }
    fn snapshot(
        self,
        amounts: Vec<Amount>,
        windows: Vec<Window>,
        expires_at: Option<i64>,
    ) -> Snapshot {
        let name = self.name().to_owned();
        let relay = Quota {
            source: name.clone(),
            amounts,
            expires_at,
        };
        Snapshot {
            at: chrono::Utc::now().timestamp(),
            plan: name,
            relay: Some(relay),
            windows,
            ..Snapshot::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    #[default]
    Unknown,
    Reported,
    Key,
    Account,
    Subscription,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Amount {
    pub label: String,
    #[serde(default)]
    pub scope: Scope,
    pub unit: String,
    pub limit: Option<f64>,
    pub used: Option<f64>,
    pub remaining: Option<f64>,
    pub unlimited: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Quota {
    pub amounts: Vec<Amount>,
    pub expires_at: Option<i64>,
    pub source: String,
}

impl Amount {
    fn displayed_value(&self) -> Option<f64> {
        let value = self.remaining.filter(|v| v.is_finite())?;
        if self.unlimited {
            return None;
        }
        match self.scope {
            Scope::Reported | Scope::Account => Some(value),
            Scope::Subscription => self
                .limit
                .filter(|limit| limit.is_finite() && *limit > 0.0)
                .map(|limit| (value / limit).clamp(0.0, 1.0) * 100.0),
            Scope::Key | Scope::Unknown => None,
        }
    }
    pub fn remaining_text(&self) -> String {
        match (self.displayed_value(), self.scope) {
            (Some(n), Scope::Subscription) => format!("{n:.0}%"),
            (Some(n), _) => format!("{} {}", number(n), self.unit),
            (None, _) => "额度暂不可查询".to_owned(),
        }
    }
}
impl Quota {
    pub fn primary(&self) -> Option<&Amount> {
        let mut selected: Option<&Amount> = None;
        for item in &self.amounts {
            let Some(remaining) = item.remaining.filter(|_| item.displayed_value().is_some())
            else {
                continue;
            };
            if item.scope == Scope::Account {
                return Some(item);
            }
            if selected
                .and_then(|previous| previous.remaining)
                .is_none_or(|previous| remaining < previous)
            {
                selected = Some(item);
            }
        }
        selected
    }
    pub fn unavailable_text(&self) -> &'static str {
        match self.amounts.iter().any(|a| a.scope == Scope::Subscription) {
            true => "额度暂不可查询",
            false => "余额暂不可查询",
        }
    }
    pub fn compact(&self) -> String {
        match self.primary() {
            Some(a) if a.scope == Scope::Subscription => {
                format!("{}剩余 {}", a.label, a.remaining_text())
            }
            Some(a) => a.remaining_text(),
            None => self.unavailable_text().into(),
        }
    }
    pub fn full(&self) -> String {
        let mut parts = vec![self.source.clone()];
        let mut show_expiry = false;
        for a in self
            .amounts
            .iter()
            .filter(|a| a.displayed_value().is_some())
        {
            let mut line = format!("{}：剩余 {}", a.label, a.remaining_text());
            if let Some(used) = a.used.filter(|v| v.is_finite()) {
                line.push_str(&format!("，已用 {} {}", number(used), a.unit));
            }
            parts.push(line);
            show_expiry |= a.scope == Scope::Subscription;
        }
        if parts.len() == 1 {
            parts.push(self.unavailable_text().to_owned());
        }
        if let Some(dt) = self
            .expires_at
            .filter(|_| show_expiry)
            .and_then(|s| chrono::DateTime::from_timestamp(s, 0))
        {
            parts.push(format!("到期 {} UTC", dt.format("%Y-%m-%d %H:%M")));
        }
        parts.join("\n")
    }
}

fn number(value: f64) -> String {
    if value == 0.0 {
        return String::from("0");
    }
    if !(1e-4..1e12).contains(&value.abs()) {
        return format!("{value:.3e}");
    }
    let fixed = format!("{value:.4}");
    fixed
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}
fn amount(
    label: &str,
    unit: &str,
    remaining: Option<f64>,
    limit: Option<f64>,
    used: Option<f64>,
    unlimited: bool,
    scope: Scope,
) -> Amount {
    Amount {
        label: label.to_owned(),
        unit: unit.to_owned(),
        scope,
        limit,
        used,
        unlimited,
        remaining,
    }
}
fn window(
    label: &str,
    limit: f64,
    remaining: f64,
    seconds: Option<i64>,
    reset: Option<i64>,
) -> Option<Window> {
    if !limit.is_finite() || limit <= 0.0 || !remaining.is_finite() {
        return None;
    }
    let percent = ((remaining / limit).clamp(0., 1.) * 100.) as f32;
    Some(Window {
        amount: None,
        label: label.into(),
        remaining: percent,
        seconds,
        reset,
    })
}
fn numeric(value: &Value) -> Option<f64> {
    value.as_f64().filter(|v| v.is_finite())
}
pub fn validate_base_url(raw: &str) -> Result<String, String> {
    site_url(raw, false)
}
pub fn normalize_base_url(raw: &str) -> Result<String, String> {
    validate_base_url(raw)
}
pub(super) fn site_url(raw: &str, local_allowed: bool) -> Result<String, String> {
    let input = raw.trim();
    if input
        .chars()
        .any(|c| c == '\\' || c.is_control() || c.is_whitespace())
    {
        return Err("站点地址含有无效字符".into());
    }
    let site = url::Url::parse(input).map_err(|_| "请输入站点的完整地址")?;
    if site.host().is_none()
        || site.password().is_some()
        || !site.username().is_empty()
        || site.fragment().is_some()
        || site.query().is_some()
    {
        return Err("请输入不含账号、参数或片段的站点地址".into());
    }
    match site.scheme() {
        "https" => (),
        "http" if local_allowed && !script::loopback_ips(&site).is_empty() => (),
        _ => return Err("请使用 HTTPS 地址；自定义查询可连接本机 HTTP 回环地址".into()),
    }
    Ok(site.as_str().trim_end_matches('/').to_owned())
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/relay_quota.rs"
));
