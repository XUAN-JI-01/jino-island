//! A user can lend this process a running Kimi web instance's temporary endpoint.
//! Each credential belongs to one explicit connection, and lives in memory only.
use super::{Account, Config, Provider, Snapshot, Window};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashMap,
    io::Read,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use url::{Host, Url};

pub(crate) const SITE: &str = "https://www.kimi.com/code/console";
const EMPTY: &str = "请运行 kimi web --json，并重新连接当前本机会话";
const USAGE: &str = "/api/v1/oauth/usage";

#[derive(Deserialize)]
pub(crate) struct Connection {
    origin: String,
    token: String,
}

fn sessions() -> &'static Mutex<HashMap<String, Arc<Connection>>> {
    static TABLE: OnceLock<Mutex<HashMap<String, Arc<Connection>>>> = OnceLock::new();
    TABLE.get_or_init(Mutex::default)
}

impl Connection {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        if text.len() > 16_384 {
            return Err(EMPTY.into());
        }
        let mut link: Self = serde_json::from_str(text.trim()).map_err(|_| EMPTY.to_owned())?;
        let origin = Url::parse(&link.origin).map_err(|_| EMPTY.to_owned())?;
        if origin.scheme() != "http"
            || origin.port().is_none()
            || origin.path() != "/"
            || origin.query().is_some()
            || origin.fragment().is_some()
            || !origin.username().is_empty()
            || origin.password().is_some()
            || !matches!(origin.host(), Some(Host::Ipv4(ip)) if ip.is_loopback())
                && !matches!(origin.host(), Some(Host::Ipv6(ip)) if ip.is_loopback())
        {
            return Err("请选择 Kimi 本机回环地址和临时授权".into());
        }
        if !(8..=4096).contains(&link.token.len())
            || !link.token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(EMPTY.into());
        }
        link.origin = origin.origin().ascii_serialization();
        Ok(link)
    }
    fn slot(&self) -> String {
        let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
        hash.update(self.origin.as_bytes());
        hash.update(&[0]);
        hash.update(self.token.as_bytes());
        format!(
            "kimi-web-{}",
            hash.finish()
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        )
    }
    fn read(&self) -> Result<Snapshot, (String, u64)> {
        let agent = ureq::AgentBuilder::new()
            .try_proxy_from_env(false)
            .redirects(0)
            .timeout(Duration::from_secs(4))
            .build();
        let response = agent
            .get(&format!("{}{USAGE}", self.origin))
            .set("Authorization", &format!("Bearer {}", self.token))
            .set("Accept", "application/json")
            .call()
            .map_err(|error| match error {
                ureq::Error::Status(401 | 403, _) => (EMPTY.into(), 0),
                ureq::Error::Status(404, _) => {
                    ("当前 Kimi 版本未提供额度接口，请前往官方查看".into(), 180)
                }
                ureq::Error::Status(429, r) => (
                    "Kimi 正在限流，请稍后刷新".into(),
                    r.header("Retry-After")
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(180)
                        .clamp(30, 3600),
                ),
                _ => (
                    "无法连接已授权的 Kimi 本机会话，请检查服务是否仍在运行".into(),
                    30,
                ),
            })?;
        if response.status() != 200 {
            return Err(("Kimi 本地服务未返回额度".into(), 60));
        }
        let mut body = Vec::new();
        response
            .into_reader()
            .take(65_537)
            .read_to_end(&mut body)
            .map_err(|_| ("Kimi 额度响应读取失败".into(), 30))?;
        if body.len() > 65_536 {
            return Err(("Kimi 额度响应过大".into(), 60));
        }
        let value: Value =
            serde_json::from_slice(&body).map_err(|_| ("Kimi 额度格式不可用".into(), 60))?;
        snapshot(&value).map_err(|e| (e, 60))
    }
}

pub(crate) fn connect(
    config: &mut Config,
    target: Option<&str>,
    alias: &str,
    link: Connection,
) -> Result<String, String> {
    let slot = link.slot();
    let duplicate = config
        .accounts
        .iter()
        .find(|a| a.provider == Provider::Kimi && a.slot.as_ref() == Some(&slot));
    if let (Some(target), Some(old)) = (target, duplicate) {
        if old.id != target {
            return Err("此 Kimi 会话已连接到另一个条目".into());
        }
    }
    let target = target
        .map(str::to_owned)
        .or_else(|| duplicate.map(|a| a.id.clone()));
    let mut next = config.clone();
    let id = if let Some(target) = target {
        let account = next
            .accounts
            .iter_mut()
            .find(|a| a.id == target && a.provider == Provider::Kimi)
            .ok_or("原 Kimi 条目已移除")?;
        account.slot = Some(slot.clone());
        account.source.clear();
        if !alias.trim().is_empty() {
            account.alias = alias.trim().into();
        }
        account.id.clone()
    } else {
        let clock = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let id = format!("Kimi-session-{clock}");
        if next.accounts.iter().any(|a| a.id == id) {
            return Err("请再试一次以添加独立条目".into());
        }
        next.accounts.push(Account {
            id: id.clone(),
            provider: Provider::Kimi,
            alias: if alias.trim().is_empty() {
                "Kimi 本机会话".into()
            } else {
                alias.trim().into()
            },
            source: Default::default(),
            slot: Some(slot.clone()),
            enabled: true,
            pinned: false,
        });
        id
    };
    next.selected = id.clone();
    let mut table = sessions().lock().map_err(|_| "Kimi 会话暂不可用")?;
    next.save_checked()?;
    if let Some(old) = config
        .accounts
        .iter()
        .find(|a| a.id == id)
        .and_then(|a| a.slot.as_deref())
    {
        table.remove(old);
    }
    table.insert(slot, Arc::new(link));
    *config = next;
    Ok(id)
}

pub(crate) fn supports(account: &Account) -> bool {
    account
        .slot
        .as_deref()
        .and_then(|slot| slot.strip_prefix("kimi-web-"))
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}
pub(crate) fn forget(account: &Account) {
    if let (Some(key), Ok(mut table)) = (account.slot.as_ref(), sessions().lock()) {
        table.remove(key);
    }
}
pub(super) fn fetch(account: &Account) -> Result<Snapshot, (String, u64)> {
    let link = account
        .slot
        .as_ref()
        .and_then(|key| sessions().lock().ok()?.get(key).cloned())
        .ok_or((EMPTY.into(), 0))?;
    link.read()
}
pub(super) fn snapshot(value: &Value) -> Result<Snapshot, String> {
    let data = &value["data"];
    let usages = data
        .pointer("/quota/usages")
        .filter(|_| data["kind"].as_str() == Some("ok"))
        .ok_or("Kimi 暂未提供额度，请前往官方查看")?;
    let mut result = Snapshot {
        at: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    for (key, label, seconds) in [
        ("limit5h", "5 小时", Some(18_000)),
        ("limit7d", "本周", Some(604_800)),
        ("monthTotal", "本月总额度", None),
        ("monthCode", "本月编程", None),
    ] {
        let item = &usages[key];
        if let Some(used) = item["usedRatio"]
            .as_f64()
            .filter(|r| (0.0..=1.0).contains(r))
        {
            result.windows.push(Window {
                label: label.into(),
                seconds,
                remaining: ((1.0 - used) * 100.) as f32,
                reset: super::reset(&item["resetAt"]),
                amount: None,
            });
        }
    }
    if result.windows.is_empty() {
        Err("Kimi 暂未返回有效额度".into())
    } else {
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn session_origin_and_temporary_token_are_bound_together() {
        let connect = |url: &str, key: &str| {
            Connection::parse(&json!({"origin":url,"token":key}).to_string())
        };
        let a = connect("http://127.0.0.1:6262", "account-a-demo").unwrap();
        let b = connect("http://127.0.0.1:6262", "account-b-demo").unwrap();
        assert_ne!(a.slot(), b.slot());
        for url in [
            "http://example.org:5432",
            "http://127.0.0.1:1234/usage",
            "http://user@127.0.0.1:1234",
            "https://127.0.0.1:1234",
            "http://127.0.0.1:9090?q=1",
        ] {
            assert!(connect(url, "fixture-token").is_err());
        }
    }
    #[test]
    fn authorized_session_reads_only_usage_and_ignores_missing_windows() {
        use std::{
            io::{BufRead, BufReader, Write},
            net::TcpListener,
        };
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        let fixture = std::thread::spawn(move || {
            let (mut stream, _) = socket.accept().unwrap();
            let headers: Vec<_> = BufReader::new(stream.try_clone().unwrap())
                .lines()
                .map(Result::unwrap)
                .take_while(|s| !s.is_empty())
                .collect();
            assert!(headers[0].starts_with("GET /api/v1/oauth/usage "));
            assert!(headers
                .iter()
                .any(|h| h == "Authorization: Bearer session-demo"));
            let body=json!({"data":{"kind":"ok","quota":{"usages":{"limit5h":{"usedRatio":0.25,"resetAt":"2031-01-04T00:00:00Z"},"monthCode":{"usedRatio":-1}}}}}).to_string();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let result =
            Connection::parse(&json!({"origin":origin,"token":"session-demo"}).to_string())
                .unwrap()
                .read()
                .unwrap();
        assert_eq!(result.windows.len(), 1);
        assert_eq!(result.windows[0].remaining, 75.);
        assert!(result.windows[0].reset.is_some());
        fixture.join().unwrap();
        assert!(snapshot(&json!({"data":{"kind":"unauthenticated","quota":{"usages":{"limit5h":{"usedRatio":0.0}}}}})).is_err());
    }
}
