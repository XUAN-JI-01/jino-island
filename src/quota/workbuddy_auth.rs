//! User-initiated WorkBuddy authorization for the island's own named client.
//! The only on-disk input is a DPAPI record inside the island's profile.
use crate::quota::{Account, Snapshot};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs,
    io::{self, Read},
    path::PathBuf,
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};

const CODEBUDDY: &str = "https://www.codebuddy.cn";
const WORKBUDDY: &str = "https://www.workbuddy.cn";
const CLIENT: &str = "daozai"; // Existing installations use this application identifier.
const NETWORK_LIMIT: usize = 2 * 1024 * 1024;
const STORE_LIMIT: usize = 128 * 1024;
const CANCELLED: &str = "已取消 WorkBuddy 授权";
const WAITING: i64 = 11217;
const TOKEN_STEP: &str = "胶囊未能接收官网授权";
const ACCOUNT_STEP: &str = "官网授权已返回，个人账号确认失败";
const CREDIT_STEP: &str = "个人账号已确认，积分读取失败";
pub const LOGIN_REQUIRED: &str = "需要重新授权 WorkBuddy，请在账号详情中连接";
static STORE_WRITE: Mutex<()> = Mutex::new(());

pub fn valid_slot(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit())
}
fn account_slot(uid: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, uid.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
fn record_path(id: &str) -> Result<PathBuf, Problem> {
    if !valid_slot(id) {
        return Err(Problem::Authorization);
    }
    Ok(crate::model::config_dir()
        .join("credentials")
        .join(format!("workbuddy-{}.bin", id.to_ascii_lowercase())))
}
fn known_origin(s: &str) -> bool {
    matches!(s, CODEBUDDY | WORKBUDDY)
}
fn header_text(s: &str, limit: usize) -> bool {
    !s.is_empty() && s.len() <= limit && s.bytes().all(|c| c.is_ascii_graphic())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Grant {
    #[serde(alias = "access_token", deserialize_with = "access_value")]
    access_token: String,
    #[serde(default, alias = "refresh_token", deserialize_with = "nullable_text")]
    refresh_token: String,
    #[serde(default, deserialize_with = "nullable_text")]
    uid: String,
    #[serde(default, deserialize_with = "nullable_text")]
    domain: String,
}
fn nullable_text<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(input).map(Option::unwrap_or_default)
}
fn access_value<'de, D: serde::Deserializer<'de>>(input: D) -> Result<String, D::Error> {
    let mut token = String::deserialize(input)?;
    // Some responses provide the full Authorization value. The HTTP request
    // adds its own scheme, so store exactly the opaque credential.
    if token
        .get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("bearer "))
    {
        token.drain(..7);
        let spaces = token.bytes().take_while(|&c| c == b' ').count();
        token.drain(..spaces);
    }
    Ok(token)
}
impl Grant {
    fn valid(&self) -> bool {
        header_text(&self.access_token, 24 * 1024)
            && (self.refresh_token.is_empty() || header_text(&self.refresh_token, 24 * 1024))
            && (self.domain.is_empty() || header_text(&self.domain, 256))
            && (self.uid.is_empty() || header_text(&self.uid, 512))
    }
}
#[derive(Deserialize)]
struct Session {
    origin: String,
    auth: Grant,
}
impl Session {
    fn matches(&self, id: &str) -> bool {
        known_origin(&self.origin)
            && self.auth.valid()
            && !self.auth.uid.is_empty()
            && account_slot(&self.auth.uid).eq_ignore_ascii_case(id)
    }
    fn decode(bytes: &[u8], id: &str) -> Result<Self, Problem> {
        // V3.0.5 browser grants used this same auth object. A cookie-only record
        // has auth:null and cannot be upgraded into an application authorization.
        let session: Self = serde_json::from_slice(bytes).map_err(|_| Problem::Authorization)?;
        if session.matches(id) {
            Ok(session)
        } else {
            Err(Problem::Authorization)
        }
    }
    fn encode(&self) -> Result<Vec<u8>, Problem> {
        // Keep empty legacy keys on disk for a downgrade. They are never used as
        // input to any request and new records carry only the island's own grant.
        #[derive(Serialize)]
        struct Wire<'a> {
            origin: &'a str,
            ua: &'static str,
            cookie: &'static str,
            auth: &'a Grant,
        }
        serde_json::to_vec(&Wire {
            origin: &self.origin,
            ua: "",
            cookie: "",
            auth: &self.auth,
        })
        .map_err(|_| Problem::Other("无法编码 WorkBuddy 授权"))
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Problem {
    Authorization,
    Denied(u16),
    Network,
    Rate(u64),
    Other(&'static str),
    Details(String),
}
impl Problem {
    fn report(self) -> (String, u64) {
        match self {
            Self::Authorization | Self::Denied(_) => {
                (LOGIN_REQUIRED.into(), 60)
            }
            Self::Network => ("暂时无法连接 WorkBuddy 官网，请稍后重试".into(), 30),
            Self::Rate(seconds) => (
                format!("WorkBuddy 暂时限流，约 {seconds} 秒后可重试"),
                seconds,
            ),
            Self::Other(message) => (message.into(), 60),
            Self::Details(message) => (message, 60),
        }
    }
    fn text(self) -> String {
        self.report().0
    }
    fn at(self, step: &str) -> Self {
        let reason = match self {
            Self::Denied(status) => format!("腾讯拒绝了这次请求（HTTP {status}）"),
            Self::Authorization => "腾讯未接受此次授权，请重新连接".into(),
            error => error.text(),
        };
        Self::Details(format!("{step}。{reason}"))
    }
}
fn limited(reader: impl Read, limit: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    reader.take((limit + 1) as u64).read_to_end(&mut data)?;
    if data.len() > limit {
        Err(io::Error::other("record exceeds size limit"))
    } else {
        Ok(data)
    }
}
fn read_record(id: &str) -> Result<Vec<u8>, Problem> {
    let path = record_path(id)?;
    match fs::File::open(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(Problem::Authorization),
        opened => limited(
            opened.map_err(|_| Problem::Other("无法打开胶囊保存的 WorkBuddy 授权"))?,
            STORE_LIMIT,
        )
        .map_err(|_| Problem::Other("无法读取胶囊保存的 WorkBuddy 授权")),
    }
}
fn load(id: &str) -> Result<(Vec<u8>, Session), Problem> {
    let encrypted = read_record(id)?;
    let raw = crate::quota::private_settings::protect(&encrypted, false)
        .map_err(|_| Problem::Authorization)?;
    Ok((encrypted, Session::decode(&raw, id)?))
}
// Reauthorization, refresh and removal may overlap. A refresh is only allowed
// to replace the exact grant that its request started with.
fn save(id: &str, expected: Option<&[u8]>, session: &Session) -> Result<bool, Problem> {
    if !session.matches(id) {
        return Err(Problem::Authorization);
    }
    let path = record_path(id)?;
    let raw = session.encode()?;
    let encrypted = crate::quota::private_settings::protect(&raw, true)
        .map_err(|_| Problem::Other("Windows 无法保护 WorkBuddy 授权"))?;
    let _guard = STORE_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(prior) = expected {
        match read_record(id) {
            Ok(current) if current == prior => {}
            Ok(_) | Err(Problem::Authorization) => return Ok(false),
            Err(error) => return Err(error),
        }
    }
    fs::create_dir_all(path.parent().unwrap())
        .and_then(|()| crate::model::atomic_write(&path, &encrypted))
        .map_err(|_| Problem::Other("无法保存 WorkBuddy 授权"))?;
    Ok(true)
}
pub fn forget_slot(id: &str) -> Result<(), String> {
    if !valid_slot(id) {
        return Ok(());
    }
    let path = record_path(id).map_err(Problem::text)?;
    let _guard = STORE_WRITE.lock().unwrap_or_else(|e| e.into_inner());
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("无法移除胶囊保存的 WorkBuddy 授权".into()),
    }
}

enum Operation<'a> {
    Begin,
    Poll(&'a str),
    Accounts(&'a Grant),
    Credits(&'a Grant),
    Renew(&'a Grant),
}
trait Endpoint {
    fn exchange(&self, origin: &str, op: Operation<'_>) -> Result<Value, Problem>;
}
impl Endpoint for ureq::Agent {
    fn exchange(&self, origin: &str, op: Operation<'_>) -> Result<Value, Problem> {
        if !known_origin(origin) {
            return Err(Problem::Authorization);
        }
        let (post, path) = match &op {
            Operation::Begin => (true, "/v2/plugin/auth/state"),
            Operation::Poll(_) => (false, "/v2/plugin/auth/token"),
            Operation::Accounts(_) => (false, "/v2/plugin/accounts"),
            Operation::Credits(_) => (true, "/billing/meter/get-user-resource-summary"),
            Operation::Renew(_) => (true, "/v2/plugin/auth/token/refresh"),
        };
        // Both production callers use quota::http_agent, which disables redirects.
        let mut request = self
            .request(
                if post { "POST" } else { "GET" },
                &format!("{origin}{path}"),
            )
            .set("Accept", "application/json");
        match &op {
            Operation::Begin => {
                request = request
                    .query("platform", CLIENT)
                    .set("X-No-Authorization", "true")
                    .set("X-No-User-Id", "true");
            }
            Operation::Poll(state) => {
                request = request
                    .query("state", state)
                    .set("X-No-Authorization", "true");
            }
            Operation::Credits(grant) => {
                // The island's V3.0 browser authorization used empty UA and cookie fields.
                request = request
                    .set("User-Agent", "")
                    .set("Cookie", "")
                    .set("X-Client-Platform", "web")
                    .set("Authorization", &format!("Bearer {}", grant.access_token))
                    .set("X-User-Id", &grant.uid)
                    .set("X-Domain", &grant.domain);
            }
            Operation::Accounts(grant) => {
                request = request
                    .set("Authorization", &format!("Bearer {}", grant.access_token))
                    .set("X-Client-Platform", "web");
                if !grant.uid.is_empty() {
                    request = request.set("X-User-Id", &grant.uid);
                }
                if !grant.domain.is_empty() {
                    request = request.set("X-Domain", &grant.domain);
                }
            }
            Operation::Renew(grant) => {
                request = request
                    .set("X-Refresh-Token", &grant.refresh_token)
                    .set("X-Auth-Refresh-Source", "plugin");
                if !grant.domain.is_empty() {
                    request = request.set("X-Domain", &grant.domain);
                }
            }
        }
        let sent = if post {
            request
                .set("Content-Type", "application/json")
                .send_string("{}")
        } else {
            request.call()
        };
        let response = match sent {
            Ok(r) | Err(ureq::Error::Status(_, r)) => r,
            Err(ureq::Error::Transport(_)) => return Err(Problem::Network),
        };
        decode_response(response, matches!(op, Operation::Poll(_)))
    }
}

fn service_code(value: &Value) -> Option<i64> {
    let code = value.get("code")?;
    code.as_i64().or_else(|| code.as_str()?.parse().ok())
}
fn decode_response(response: ureq::Response, poll: bool) -> Result<Value, Problem> {
    let status = response.status();
    match status {
        200..=299 => {}
        400 if poll => {}
        401 | 403 => return Err(Problem::Denied(status)),
        429 => {
            return Err(Problem::Rate(
                response
                    .header("Retry-After")
                    .and_then(|v| v.parse::<u64>().ok())
                    .unwrap_or(90)
                    .clamp(1, 3600),
            ))
        }
        _ => {
            return Err(Problem::Details(format!(
                "WorkBuddy 官网暂时无法完成请求（HTTP {status}）"
            )))
        }
    }
    let raw = limited(response.into_reader(), NETWORK_LIMIT)
        .map_err(|_| Problem::Other("WorkBuddy 响应过大或不完整"))?;
    let mut value: Value =
        serde_json::from_slice(&raw).map_err(|_| Problem::Other("WorkBuddy 官网返回的数据无效"))?;
    let code = service_code(&value);
    if poll && code == Some(WAITING) {
        return Ok(value);
    }
    if status == 400 || code != Some(0) {
        let label = code.map_or_else(|| "未返回服务码".into(), |n| format!("服务码 {n}"));
        return Err(Problem::Details(format!(
            "WorkBuddy 官网未完成请求（HTTP {status}，{label}）"
        )));
    }
    value["code"] = Value::from(0);
    Ok(value)
}

fn grant(value: &Value) -> Result<Grant, Problem> {
    let body = &value["data"];
    if !body.is_object() {
        return Err(Problem::Other("官网回复中没有授权数据"));
    }
    let access = body.get("accessToken").or_else(|| body.get("access_token"));
    if access.is_none_or(|v| v.is_null() || v.as_str() == Some("")) {
        return Err(Problem::Other("官网回复缺少访问凭据（accessToken）"));
    }
    let grant =
        Grant::deserialize(body).map_err(|_| Problem::Other("官网回复中的授权字段格式无效"))?;
    if grant.valid() {
        Ok(grant)
    } else {
        Err(Problem::Other("官网返回的授权字段为空或含有无效字符"))
    }
}
fn read_balance(service: &impl Endpoint, session: &Session) -> Result<Snapshot, Problem> {
    let body = service.exchange(&session.origin, Operation::Credits(&session.auth))?;
    super::parse(&body).map_err(Problem::Details)
}
fn saved_balance(service: &impl Endpoint, session: &Session) -> Result<Snapshot, Problem> {
    read_balance(service, session).map_err(|error| match error {
        Problem::Denied(401) => Problem::Authorization,
        Problem::Denied(status) => Problem::Denied(status).at("WorkBuddy 积分读取失败"),
        other => other,
    })
}
fn latest_balance(
    service: &impl Endpoint,
    id: &str,
    mut session: Session,
    replace: impl FnOnce(&Session) -> Result<bool, Problem>,
    reload: impl FnOnce() -> Result<Session, Problem>,
) -> Result<Snapshot, Problem> {
    if !session.matches(id) {
        return Err(Problem::Authorization);
    }
    match saved_balance(service, &session) {
        Err(Problem::Authorization) if !session.auth.refresh_token.is_empty() => {}
        result => return result,
    }
    let mut next = grant(&service.exchange(&session.origin, Operation::Renew(&session.auth))?)
        .map_err(|_| Problem::Authorization)?;
    if !next.uid.is_empty() && next.uid != session.auth.uid {
        return Err(Problem::Authorization);
    }
    next.uid = session.auth.uid;
    if next.refresh_token.is_empty() {
        next.refresh_token = session.auth.refresh_token;
    }
    if next.domain.is_empty() {
        next.domain = session.auth.domain;
    }
    session.auth = next;
    if !replace(&session)? {
        session = reload()?;
    }
    if !session.matches(id) {
        return Err(Problem::Authorization);
    }
    saved_balance(service, &session)
}
pub(super) fn fetch(agent: &ureq::Agent, account: &Account) -> Result<Snapshot, (String, u64)> {
    let result = (|| {
        if account.provider != crate::quota::Provider::WorkBuddy {
            return Err(Problem::Authorization);
        }
        let id = account
            .slot
            .as_deref()
            .filter(|s| valid_slot(s))
            .ok_or(Problem::Authorization)?;
        let (revision, session) = load(id)?;
        latest_balance(
            agent,
            id,
            session,
            |s| save(id, Some(&revision), s),
            || load(id).map(|(_, s)| s),
        )
    })();
    result.map_err(Problem::report)
}

struct Invitation {
    state: String,
    login: url::Url,
}
fn invitation(value: &Value) -> Result<Invitation, Problem> {
    const INVALID: Problem = Problem::Other("WorkBuddy 返回的官网登录地址无效");
    let data = &value["data"];
    let state = data["state"]
        .as_str()
        .filter(|s| header_text(s, 2048))
        .ok_or(INVALID)?;
    let uri = url::Url::parse(data["authUrl"].as_str().ok_or(INVALID)?).map_err(|_| INVALID)?;
    if uri.origin().ascii_serialization() != CODEBUDDY
        || uri.username() != ""
        || uri.password().is_some()
        || uri.path() != "/login"
        || uri.fragment().is_some()
    {
        return Err(INVALID);
    }
    let mut bound = false;
    let mut has_client = false;
    for (name, value) in uri.query_pairs() {
        match name.as_ref() {
            "state" if !bound && value == state => bound = true,
            "platform" if !has_client && value == CLIENT => has_client = true,
            "lang" | "locale" | "theme" => {}
            _ => return Err(INVALID),
        }
    }
    if !bound {
        return Err(INVALID);
    }
    // State was created specifically for the island. Older portal versions omitted
    // its display identifier from the returned browser URL.
    let mut login = uri;
    if !has_client {
        login.query_pairs_mut().append_pair("platform", CLIENT);
    }
    Ok(Invitation {
        state: state.into(),
        login,
    })
}

fn personal_account(list: &Value, expected: Option<&str>, given: &str) -> Result<String, Problem> {
    let accounts = list
        .pointer("/data/accounts")
        .and_then(Value::as_array)
        .ok_or(Problem::Other("WorkBuddy 官网未返回账号列表"))?;
    let mut selected = None;
    for row in accounts {
        let personal = (row["enterpriseId"].is_null() || row["enterpriseId"].as_str() == Some(""))
            && row["isCurrentOneIdEnterprise"] != true;
        let Some(uid) = row["uid"]
            .as_str()
            .filter(|uid| personal && header_text(uid, 512))
        else {
            continue;
        };
        if expected.is_some_and(|id| !account_slot(uid).eq_ignore_ascii_case(id))
            || (!given.is_empty() && given != uid)
        {
            continue;
        }
        if selected.is_some_and(|other| other != uid) {
            return Err(Problem::Other("请先在官网选定要连接的 WorkBuddy 个人账号"));
        }
        selected = Some(uid);
    }
    selected
        .map(str::to_owned)
        .ok_or(Problem::Other("请在 WorkBuddy 官网授权原来绑定的个人账号"))
}

#[cfg(windows)]
fn show_login(url: &url::Url) -> Result<(), Problem> {
    use windows::{
        core::{w, PCWSTR},
        Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    };
    let wide = url
        .as_str()
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let handle = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (handle.0 as isize) <= 32 {
        Err(Problem::Other(
            "无法打开默认浏览器，请检查 Windows 默认应用设置",
        ))
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
fn show_login(_: &url::Url) -> Result<(), Problem> {
    Err(Problem::Other("WorkBuddy 授权需要 Windows"))
}

pub struct Connected {
    pub slot: String,
    pub label: String,
    pub snapshot: Result<Snapshot, String>,
}
struct Approved {
    result: Connected,
    session: Session,
}

fn authorize(
    service: &impl Endpoint,
    alias: String,
    expected: Option<&str>,
    mut wait: impl FnMut(Duration) -> Result<(), Problem>,
    open: impl FnOnce(&url::Url) -> Result<(), Problem>,
) -> Result<Approved, Problem> {
    if expected.is_some_and(|id| !valid_slot(id)) {
        return Err(Problem::Other("保存的账号标识无效，请添加新账号"));
    }
    wait(Duration::ZERO)?;
    let invite = invitation(&service.exchange(CODEBUDDY, Operation::Begin)?)?;
    wait(Duration::ZERO)?;
    open(&invite.login)?;
    let until = Instant::now() + Duration::from_secs(600);
    let normal = Duration::from_secs(2);
    let mut delay = normal;
    while Instant::now() < until {
        wait(delay.min(until.saturating_duration_since(Instant::now())))?;
        if Instant::now() >= until {
            break;
        }
        let answer = match service.exchange(CODEBUDDY, Operation::Poll(&invite.state)) {
            Err(Problem::Network) => {
                delay = Duration::from_secs(5);
                continue;
            }
            result => result.map_err(|e| e.at(TOKEN_STEP))?,
        };
        delay = normal;
        if service_code(&answer) == Some(WAITING) {
            continue;
        }
        wait(Duration::ZERO)?;
        let mut auth = grant(&answer).map_err(|e| e.at(TOKEN_STEP))?;
        let list = service
            .exchange(CODEBUDDY, Operation::Accounts(&auth))
            .map_err(|e| e.at(ACCOUNT_STEP))?;
        auth.uid = personal_account(&list, expected, &auth.uid).map_err(|e| e.at(ACCOUNT_STEP))?;
        let slot = account_slot(&auth.uid);
        let session = Session {
            origin: CODEBUDDY.into(),
            auth,
        };
        wait(Duration::ZERO)?;
        // This grant already proved the bound account. A billing outage should
        // leave the user able to retry the balance without repeating the login.
        let snapshot = read_balance(service, &session).map_err(|e| e.at(CREDIT_STEP).text());
        wait(Duration::ZERO)?;
        let label = if alias.trim().is_empty() {
            "WorkBuddy".into()
        } else {
            alias.trim().to_owned()
        };
        return Ok(Approved {
            result: Connected {
                slot,
                label,
                snapshot,
            },
            session,
        });
    }
    Err(Problem::Other("胶囊等待腾讯回传授权已超时，请重新连接"))
}

pub struct Connect {
    events: mpsc::Receiver<Result<Approved, Problem>>,
    // Dropping this handle wakes a pending login immediately.
    _alive: mpsc::Sender<()>,
    done: bool,
}
impl Connect {
    pub fn start(alias: String, expected: Option<String>) -> Self {
        let (sender, events) = mpsc::sync_channel(1);
        let (alive, stop) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("workbuddy-connect".into())
            .spawn(move || {
                let wait = |duration| match stop.recv_timeout(duration) {
                    Err(mpsc::RecvTimeoutError::Timeout) => Ok(()),
                    _ => Err(Problem::Other(CANCELLED)),
                };
                let result = authorize(
                    &crate::quota::http_agent(),
                    alias,
                    expected.as_deref(),
                    wait,
                    show_login,
                );
                let _ = sender.send(result);
            });
        Self {
            events,
            _alive: alive,
            done: false,
        }
    }
    pub fn poll(&mut self) -> Option<Result<Connected, String>> {
        self.poll_with(|id, s| save(id, None, s).map(|_| ()))
    }
    fn poll_with(
        &mut self,
        store: impl FnOnce(&str, &Session) -> Result<(), Problem>,
    ) -> Option<Result<Connected, String>> {
        if self.done {
            return None;
        }
        let result = match self.events.try_recv() {
            Ok(done) => done,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(Problem::Other("WorkBuddy 授权任务未完成，请重试"))
            }
        };
        self.done = true;
        // The worker only returns an in-memory grant. Closing the dialog before
        // the result is accepted drops it, even when the browser just finished.
        Some(
            result
                .and_then(|approved| {
                    store(&approved.result.slot, &approved.session)?;
                    Ok(approved.result)
                })
                .map_err(Problem::text),
        )
    }
}

#[cfg(test)]
#[path = "workbuddy_auth_tests.rs"]
mod tests;
