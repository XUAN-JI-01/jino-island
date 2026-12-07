//! Balance from DeepSeek's user-authorised GET /user/balance.
//! https://api-docs.deepseek.com/api/get-user-balance
use super::{Account, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::Read;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Balance {
    pub currency: String,
    pub total: f64,
    pub granted: f64,
    pub topped_up: f64,
}

pub(super) fn two_decimals(value: f64) -> String {
    if !value.is_finite() {
        return "—".into();
    }
    let raw = format!("{:.2}", value.abs());
    let (whole, cents) = raw
        .split_once('.')
        .expect("finite amount with fixed precision");
    let mut output = String::with_capacity(raw.len() + whole.len() / 3 + 1);
    if value < 0.0 {
        output.push('-');
    }
    for (i, digit) in whole.bytes().enumerate() {
        if i != 0 && (whole.len() - i).is_multiple_of(3) {
            output.push(',');
        }
        output.push(char::from(digit));
    }
    output.push('.');
    output.push_str(cents);
    output
}

impl Balance {
    pub fn symbol(&self) -> &str {
        if self.currency == "CNY" {
            "¥"
        } else {
            "$"
        }
    }
    pub fn full(&self, value: f64) -> String {
        format!("{}{}", self.symbol(), two_decimals(value))
    }
    pub fn compact(&self) -> String {
        let magnitude = self.total.abs();
        if !magnitude.is_finite() {
            return "—".into();
        }
        let (unit, suffix) = [(1e8, "亿"), (1e4, "万"), (1e3, "k"), (1.0, "")]
            .into_iter()
            .find(|(cutoff, _)| magnitude >= *cutoff)
            .unwrap_or((1.0, ""));
        let scaled = self.total / unit;
        let digits = if unit == 1.0 {
            usize::from(magnitude < 100.0)
        } else if scaled.abs() < 10.0 {
            2
        } else {
            1
        };
        let scale = [1.0, 10.0, 100.0][digits];
        let text = format!("{:.*}", digits, (scaled * scale).trunc() / scale);
        let display = if digits > 0 {
            text.trim_end_matches('0').trim_end_matches('.')
        } else {
            &text
        };
        format!("{}{display}{suffix}", self.symbol())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Wallet {
    pub available: bool,
    pub balances: Vec<Balance>,
}
impl Wallet {
    pub fn primary(&self) -> &Balance {
        self.balances
            .iter()
            .find(|v| v.currency == "CNY")
            .unwrap_or_else(|| &self.balances[0])
    }
}

pub fn parse(body: &Value) -> Result<Snapshot, String> {
    let available = body
        .get("is_available")
        .and_then(|v| v.as_bool())
        .ok_or("余额响应缺少账户状态")?;
    let rows = body
        .get("balance_infos")
        .and_then(|v| v.as_array())
        .filter(|v| !v.is_empty())
        .ok_or("服务未返回余额")?;
    let mut balances = Vec::with_capacity(2);
    for row in rows {
        let name = row["currency"]
            .as_str()
            .filter(|c| ["CNY", "USD"].contains(c))
            .ok_or("暂不支持该余额币种")?;
        if balances
            .iter()
            .any(|existing: &Balance| existing.currency == name)
        {
            return Err("余额币种重复".into());
        }
        let read = |field: &str| {
            row[field]
                .as_str()
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|n| n.is_finite())
                .ok_or("余额金额无效")
        };
        balances.push(Balance {
            currency: name.to_owned(),
            total: read("total_balance")?,
            granted: read("granted_balance")?,
            topped_up: read("topped_up_balance")?,
        });
    }
    Ok(Snapshot {
        at: chrono::Utc::now().timestamp(),
        wallet: Some(Wallet {
            available,
            balances,
        }),
        ..Default::default()
    })
}

#[cfg(windows)]
fn entry(slot: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new("JinoIsland.DeepSeek", slot)
        .map_err(|_| "无法打开 Windows 凭据管理器".to_owned())
}
#[cfg(windows)]
fn load(slot: &str) -> Result<String, String> {
    entry(slot)?.get_password().map_err(|error| match error {
        keyring::Error::NoEntry => "请重新连接 DeepSeek API Key".into(),
        _ => "暂时无法读取 Windows 凭据".into(),
    })
}
#[cfg(not(windows))]
fn load(_: &str) -> Result<String, String> {
    Err("当前平台不支持此凭据存储".into())
}
pub(super) fn forget_slot(slot: &str) -> Result<(), String> {
    #[cfg(windows)]
    match entry(slot)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err("此前的 DeepSeek 凭据尚未清理".into()),
    }
    #[cfg(not(windows))]
    {
        let _ = slot;
        Ok(())
    }
}
// Return true only if this transaction created the credential. A failed config
// write must leave an entry that already existed for another profile intact.
fn remember(slot: &str, key: &str) -> Result<bool, String> {
    #[cfg(windows)]
    {
        let item = entry(slot)?;
        let new = match item.get_attributes() {
            Ok(_) => false,
            Err(keyring::Error::NoEntry) => true,
            Err(_) => return Err("无法确认已有的 DeepSeek 凭据".into()),
        };
        item.set_password(key)
            .map_err(|_| "无法保存 API Key".to_string())?;
        Ok(new)
    }
    #[cfg(not(windows))]
    {
        let _ = (slot, key);
        Err("当前平台不支持此凭据存储".into())
    }
}

fn response_error(status: u16) -> (String, u64) {
    let (reason, delay) = match status {
        401 => ("认证失败，请重试", 0),
        403 => ("没有查看余额的权限", 60),
        429 => ("请求频繁，请稍后刷新", 180),
        _ => ("服务暂不可用", 30),
    };
    (format!("{reason}（{status}）"), delay)
}

fn request(agent: &ureq::Agent, key: &str) -> Result<Snapshot, (String, u64)> {
    const BODY_LIMIT: u64 = 64 * 1024;
    let response = agent
        .get("https://api.deepseek.com/user/balance")
        .set("Accept", "application/json")
        .set("Authorization", &format!("Bearer {key}"))
        .call()
        .map_err(|err| match err {
            ureq::Error::Status(code, _) => response_error(code),
            _ => ("连接 DeepSeek 余额服务失败".to_owned(), 30),
        })?;
    let mut body = Vec::new();
    response
        .into_reader()
        .take(BODY_LIMIT + 1)
        .read_to_end(&mut body)
        .map_err(|_| ("读取余额失败".to_owned(), 30))?;
    if body.len() as u64 > BODY_LIMIT {
        return Err(("余额响应过大".into(), 30));
    }
    let value = serde_json::from_slice(&body).map_err(|_| ("余额响应格式无效".to_owned(), 30))?;
    parse(&value).map_err(|message| (message, 30))
}

pub fn fetch(agent: &ureq::Agent, account: &Account) -> Result<Snapshot, (String, u64)> {
    let slot = account
        .slot
        .as_deref()
        .ok_or_else(|| ("请连接 DeepSeek API Key".to_owned(), 0))?;
    request(agent, &load(slot).map_err(|e| (e, 0))?)
}

#[path = "quota/deepseek_connect.rs"]
mod connect;
pub(crate) use connect::forget_detached;
pub use connect::Connect;

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/deepseek_quota.rs"
));
