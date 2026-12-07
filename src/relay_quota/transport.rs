use super::{
    protocol, validate_base_url, Duration, Kind, Snapshot, Value, AUTO_TIMEOUT, MAX_PROBE_REQUESTS,
    PROBE_TIMEOUT,
};
use std::{io::Read, time::Instant};
type Failure = (String, u64);
type Lookup<T> = Result<T, Failure>;
const BILLING_USAGE: &str = "/dashboard/billing/usage";
const MAX_BODY: u64 = 1 << 20;

#[derive(Debug)]
pub(super) enum ProbeError {
    Unsupported(Failure),
    Stop(Failure),
}
impl ProbeError {
    pub(super) fn detail(self) -> Failure {
        match self {
            Self::Stop(f) | Self::Unsupported(f) => f,
        }
    }
}
pub(super) fn response_error(status: u16) -> Failure {
    let (message, seconds) = match status {
        300..400 => ("查询地址发生重定向，请填写最终地址", 0),
        401 => ("认证失败，请核对 API Key（401）", 0),
        403 => ("此账号无查询权限（403）", 60),
        404 | 405 => ("该地址不支持额度查询", 60),
        429 => ("站点限制了查询频率，请稍后重试", 180),
        code => return (format!("额度站点暂时无法响应（{code}）"), 30),
    };
    (message.to_owned(), seconds)
}
fn http_failure(status: u16) -> ProbeError {
    if matches!(status, 404 | 405) {
        ProbeError::Unsupported(response_error(status))
    } else {
        ProbeError::Stop(response_error(status))
    }
}
pub(super) fn read_response(r: ureq::Request) -> Result<Value, ProbeError> {
    read_response_result(r.call())
}
pub(super) fn read_response_result(
    r: Result<ureq::Response, ureq::Error>,
) -> Result<Value, ProbeError> {
    let response = match r {
        Ok(success) if (200..300).contains(&success.status()) => success,
        Ok(other) => return Err(http_failure(other.status())),
        Err(ureq::Error::Status(status, _)) => return Err(http_failure(status)),
        Err(_) => return Err(ProbeError::Stop(("额度站点连接失败".into(), 30))),
    };
    let too_large = || ProbeError::Stop(("站点返回的数据过大".into(), 60));
    if response
        .header("Content-Length")
        .and_then(|s| s.parse::<u64>().ok())
        .is_some_and(|n| n > MAX_BODY)
    {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_BODY + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| ProbeError::Stop(("用量数据读取失败".into(), 30)))?;
    if bytes.len() as u64 > MAX_BODY {
        return Err(too_large());
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| ProbeError::Unsupported(("额度接口没有返回 JSON".into(), 30)))
}
fn auth_request(agent: &ureq::Agent, url: &str, secret: &str) -> ureq::Request {
    agent
        .get(url)
        .set("Accept", "application/json")
        .set("Authorization", &format!("Bearer {secret}"))
}
pub(super) fn query(
    agent: &ureq::Agent,
    url: &str,
    key: &str,
    timeout: Option<Duration>,
) -> Result<Value, ProbeError> {
    let request = auth_request(agent, url, key);
    read_response(match timeout {
        Some(time) => request.timeout(time),
        None => request,
    })
}
pub(super) fn get(agent: &ureq::Agent, url: &str, key: &str) -> Lookup<Value> {
    query(agent, url, key, None).map_err(ProbeError::detail)
}
fn active(cancelled: &impl Fn() -> bool) -> Lookup<()> {
    if cancelled() {
        Err(("已取消连接".into(), 0))
    } else {
        Ok(())
    }
}
fn inputs<'a>(raw: &str, token: &'a str) -> Lookup<(String, &'a str)> {
    let site = validate_base_url(raw).map_err(|s| (s, 0))?;
    let key = token.trim();
    if key.is_empty()
        || key.len() > 8192
        || key.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(("请输入有效的访问凭据".into(), 0));
    }
    Ok((site, key))
}
fn address(base: &str, path: &str) -> String {
    // A Sub2API user may supply its public /v1 endpoint as the site URL.
    if path == Kind::Sub2Api.path() && base.ends_with("/v1") {
        format!("{base}/usage")
    } else {
        format!("{base}{path}")
    }
}
pub fn request_new_api_user(
    agent: &ureq::Agent,
    base_url: &str,
    token: &str,
    user_id: &str,
    cancelled: impl Fn() -> bool,
) -> Lookup<Snapshot> {
    active(&cancelled)?;
    let (site, token) = inputs(base_url, token)?;
    let id = user_id
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|i| *i > 0)
        .ok_or_else(|| ("请输入正整数用户 ID".to_owned(), 0))?;
    let request = auth_request(agent, &format!("{site}/api/user/self"), token)
        .set("New-Api-User", &id.to_string());
    let user = read_response(request).map_err(|error| {
        let (reason, wait) = error.detail();
        if reason.contains("401") {
            (
                "用户认证失败（401），请核对用户 ID 和 Access Token".into(),
                wait,
            )
        } else {
            (reason.replace("API Key", "用户 Token"), wait)
        }
    })?;
    let raw = protocol::parse_new_api_user(&user, &Value::Null).map_err(|s| (s, 60))?;
    if user["data"]["id"]
        .as_u64()
        .is_some_and(|returned| id != returned)
    {
        return Err(("返回的用户 ID 与配置不一致".into(), 0));
    }
    active(&cancelled)?;
    // Exchange and display rates are public. Do not forward the user's access token.
    let public = read_response(
        agent
            .get(&format!("{site}/api/status"))
            .set("Accept", "application/json")
            .timeout(PROBE_TIMEOUT),
    );
    active(&cancelled)?;
    match public {
        Ok(rates) => protocol::parse_new_api_user(&user, &rates).map_err(|s| (s, 60)),
        Err(_) => Ok(raw),
    }
}

struct Budget<F, C> {
    fetch: F,
    cancelled: C,
    started: Instant,
    total: Duration,
    sent: usize,
}
impl<F, C> Budget<F, C>
where
    F: FnMut(&str, Duration) -> Result<Value, ProbeError>,
    C: Fn() -> bool,
{
    fn remaining(&self) -> Lookup<Duration> {
        active(&self.cancelled)?;
        self.total
            .checked_sub(self.started.elapsed())
            .filter(|t| !t.is_zero())
            .ok_or_else(|| ("自动识别超时，请稍后再试".into(), 30))
    }
    fn next(&mut self, path: &str) -> Lookup<Option<Value>> {
        let limit = self.remaining()?.min(PROBE_TIMEOUT);
        if self.sent == MAX_PROBE_REQUESTS {
            return Err(("额度探测达到请求上限".into(), 60));
        }
        self.sent += 1;
        let response = (self.fetch)(path, limit);
        self.remaining()?;
        match response {
            Ok(data) if protocol::denied(&data) => {
                Err(("站点拒绝查询，请检查凭据和权限".into(), 60))
            }
            Ok(data) => Ok(Some(data)),
            Err(ProbeError::Unsupported(_)) => Ok(None),
            Err(ProbeError::Stop(reason)) => Err(reason),
        }
    }
}
fn decode(kind: Kind, value: &Value, usage: impl FnOnce() -> Lookup<Value>) -> Lookup<Snapshot> {
    let parsed = match kind {
        Kind::General => protocol::parse_general(value),
        Kind::NewApi => protocol::parse_new_api(value),
        Kind::Sub2Api => protocol::parse_sub2api(value),
        Kind::OneApi => protocol::parse_one_api(value, &usage()?),
    };
    parsed.map_err(|s| (s, 60))
}
fn recognizes(kind: Kind, value: &Value) -> bool {
    match kind {
        Kind::General => value.get("balance").is_some(),
        Kind::NewApi => [value, &value["data"]]
            .iter()
            .any(|row| row["object"] == "token_usage"),
        Kind::Sub2Api => ["remaining", "mode", "quota"]
            .iter()
            .any(|k| value.get(*k).is_some()),
        Kind::OneApi => value["object"] == "billing_subscription",
    }
}
pub(super) fn detect_with(
    fetch: impl FnMut(&str, Duration) -> Result<Value, ProbeError>,
    cancelled: impl Fn() -> bool,
    budget: Duration,
) -> Lookup<(Kind, Snapshot)> {
    let mut session = Budget {
        fetch,
        cancelled,
        started: Instant::now(),
        total: budget,
        sent: 0,
    };
    for kind in [Kind::General, Kind::NewApi, Kind::Sub2Api, Kind::OneApi] {
        let Some(data) = session.next(kind.path())? else {
            continue;
        };
        if recognizes(kind, &data) {
            let get_usage = || {
                session
                    .next(BILLING_USAGE)?
                    .ok_or_else(|| ("计费明细不完整，请检查站点的用量接口".to_owned(), 60))
            };
            return Ok((kind, decode(kind, &data, get_usage)?));
        }
    }
    Err((
        "未找到可识别的用量接口，请在高级设置中选择协议".to_owned(),
        60,
    ))
}
pub fn detect_cancellable(
    agent: impl Fn(Duration) -> ureq::Agent,
    base_url: &str,
    key: &str,
    cancelled: impl Fn() -> bool,
) -> Lookup<(Kind, Snapshot)> {
    active(&cancelled)?;
    let (base, key) = inputs(base_url, key)?;
    detect_with(
        |path, timeout| query(&agent(timeout), &address(&base, path), key, Some(timeout)),
        cancelled,
        AUTO_TIMEOUT,
    )
}
pub fn request_cancellable(
    agent: &ureq::Agent,
    kind: Kind,
    base_url: &str,
    key: &str,
    cancelled: impl Fn() -> bool,
) -> Lookup<Snapshot> {
    active(&cancelled)?;
    let (base, key) = inputs(base_url, key)?;
    let fetch = |path: &str| {
        active(&cancelled)?;
        let result = get(agent, &address(&base, path), key)?;
        active(&cancelled)?;
        Ok(result)
    };
    decode(kind, &fetch(kind.path())?, || fetch(BILLING_USAGE))
}
