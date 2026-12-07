//! Custom, read-only balance recipes. QuickJS receives data but has no I/O bindings.
use super::{Quota, Scope, Snapshot};
use serde_json::Value;
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    time::{Duration, Instant},
};

pub const DEFAULT_SCRIPT: &str = r#"({
  request: { method: "GET", url: '{{baseUrl}}/user/balance', headers: { Authorization: 'Bearer {{apiKey}}' } },
  extractor(response) { return { remaining: response.balance, unit: "USD" }; }
})"#;
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct Credential {
    pub script: String,
    pub api_key: String,
    pub access_token: String,
    pub user_id: String,
}

fn evaluate(source: &str, payload: Option<&Value>, limit: Duration) -> Result<Value, String> {
    let vm = rquickjs::Runtime::new().map_err(|_| "无法启动自定义查询")?;
    vm.set_memory_limit(16 << 20);
    vm.set_max_stack_size(256 << 10);
    let deadline = Instant::now() + limit;
    vm.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let context = rquickjs::Context::full(&vm).map_err(|_| "无法创建查询环境")?;
    let encoded = context
        .with(|js| -> rquickjs::Result<String> {
            let recipe: rquickjs::Object = js.eval(source)?;
            let result = match payload {
                Some(data) => {
                    let decode: rquickjs::Function = recipe.get("extractor")?;
                    decode.call((js.json_parse(data.to_string())?,))?
                }
                None => recipe.get::<_, rquickjs::Value>("request")?,
            };
            js.json_stringify(result)?
                .ok_or(rquickjs::Error::Unknown)?
                .get()
        })
        .map_err(|_| "自定义查询失败、超时或达到内存上限")?;
    serde_json::from_str(&encoded).map_err(|_| "查询结果不是有效 JSON".into())
}

fn expand(text: &str, values: [(&str, &str); 4]) -> String {
    // Substitute once, escaping characters that carry syntax in JS, so a
    // user-entered value stays a value in single, double and template strings.
    use std::fmt::Write;
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("{{") {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some((key, value)) = values.iter().find(|(key, _)| rest.starts_with(key)) else {
            out.push_str("{{");
            rest = &rest[2..];
            continue;
        };
        for ch in value.chars() {
            if ch.is_control()
                || matches!(ch, '\'' | '"' | '\\' | '`' | '$' | '\u{2028}' | '\u{2029}')
            {
                for word in ch.encode_utf16(&mut [0; 2]) {
                    let _ = write!(out, "\\u{word:04x}");
                }
            } else {
                out.push(ch);
            }
        }
        rest = &rest[key.len()..];
    }
    out.push_str(rest);
    out
}
pub fn validate_unit(text: &str) -> Result<(), String> {
    if text.is_empty() || text.chars().count() > 16 || text.chars().any(char::is_control) {
        Err("请输入 1 至 16 个字符的额度单位".into())
    } else {
        Ok(())
    }
}
pub fn parse_result(data: &Value, source: &str) -> Result<Snapshot, String> {
    let rows = match data.as_array() {
        Some(list) if (1..=32).contains(&list.len()) => list.as_slice(),
        Some(_) => return Err("额度列表为空或超过 32 项".into()),
        None => std::slice::from_ref(data),
    };
    let mut result = Snapshot {
        at: chrono::Utc::now().timestamp(),
        plan: source.into(),
        ..Default::default()
    };
    let mut amounts = Vec::with_capacity(rows.len());
    for item in rows {
        if !item.is_object() || (!item["isValid"].is_null() && item["isValid"] != true) {
            return Err("站点未返回有效的账号额度".into());
        }
        let number = |name: &str| {
            if item[name].is_null() {
                Ok(None)
            } else {
                super::numeric(&item[name])
                    .map(Some)
                    .ok_or("额度字段需要有限数值")
            }
        };
        if ["unit", "planName", "extra", "invalidMessage"]
            .iter()
            .any(|&key| !item[key].is_null() && !item[key].is_string())
        {
            return Err("额度说明需要文本".into());
        }
        let label = item["planName"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("剩余额度");
        if label.chars().count() > 128 || label.chars().any(char::is_control) {
            return Err("套餐名称无效".into());
        }
        let unit = item["unit"].as_str().unwrap_or("站点单位");
        validate_unit(unit)?;
        let total = number("total")?;
        let used = number("used")?;
        let left = number("remaining")?
            .or_else(|| total.zip(used).map(|(max, spent)| max - spent))
            .filter(|n| n.is_finite());
        if let Some(w) = total
            .zip(left)
            .and_then(|(max, left)| super::window(label, max, left, None, None))
        {
            result.windows.push(w);
        }
        amounts.push(super::amount(
            label,
            unit,
            left,
            total,
            used,
            false,
            Scope::Reported,
        ));
    }
    result.relay = Some(Quota {
        source: source.into(),
        amounts,
        expires_at: None,
    });
    Ok(result)
}
pub(super) fn loopback_ips(url: &url::Url) -> &'static [IpAddr] {
    const LOCAL4: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
    const LOCAL6: IpAddr = IpAddr::V6(Ipv6Addr::LOCALHOST);
    match url.host() {
        Some(url::Host::Domain("localhost")) => &[LOCAL4, LOCAL6],
        Some(url::Host::Ipv4(ip)) if ip == Ipv4Addr::LOCALHOST => &[LOCAL4],
        Some(url::Host::Ipv6(ip)) if ip == Ipv6Addr::LOCALHOST => &[LOCAL6],
        _ => &[],
    }
}
type Failure = (String, u64);
fn invalid(msg: &str) -> Failure {
    (msg.to_owned(), 0)
}
fn within_origin(base: &str, config: &Value) -> Result<url::Url, Failure> {
    let origin = url::Url::parse(base).map_err(|_| invalid("站点地址无效"))?;
    let target = config["url"]
        .as_str()
        .and_then(|raw| url::Url::parse(raw).ok())
        .ok_or_else(|| invalid("查询地址无效"))?;
    if target.origin() != origin.origin()
        || !target.username().is_empty()
        || target.password().is_some()
        || target.fragment().is_some()
    {
        return Err(invalid("请让查询地址使用所填站点的同源接口"));
    }
    Ok(target)
}
fn build_request(
    agent: &ureq::Agent,
    url: &url::Url,
    config: &Value,
) -> Result<ureq::Request, Failure> {
    let method = config["method"].as_str().unwrap_or("GET");
    if !matches!(method, "GET" | "POST") {
        return Err(invalid("额度查询仅支持 GET 和 POST"));
    }
    let mut req = agent
        .request(method, url.as_str())
        .timeout(Duration::from_secs(15))
        .set("Accept", "application/json");
    if !config["headers"].is_null() {
        let headers = config["headers"]
            .as_object()
            .ok_or_else(|| invalid("请求头需要键值对象"))?;
        for (name, val) in headers {
            let ascii_name = !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
            let val = val
                .as_str()
                .filter(|s| !s.chars().any(char::is_control))
                .ok_or_else(|| invalid("请求头需要有效文本"))?;
            if !ascii_name
                || ["host", "content-length", "transfer-encoding", "connection"]
                    .iter()
                    .any(|d| name.eq_ignore_ascii_case(d))
            {
                return Err(invalid("请求头无效"));
            }
            req = req.set(name, val);
        }
    }
    Ok(req)
}
pub fn request(
    agent: &ureq::Agent,
    base: &str,
    credential: &Credential,
    cancelled: impl Fn() -> bool,
) -> Result<Snapshot, Failure> {
    let active = || {
        if cancelled() {
            Err(invalid("已取消连接"))
        } else {
            Ok(())
        }
    };
    active()?;
    let base = super::site_url(base, true).map_err(|e| (e, 0))?;
    if credential.script.trim().is_empty() || credential.script.len() > 65536 {
        return Err(invalid("请输入 64 KB 以内的查询脚本"));
    }
    let code = expand(
        &credential.script,
        [
            ("{{baseUrl}}", &base),
            ("{{apiKey}}", &credential.api_key),
            ("{{accessToken}}", &credential.access_token),
            ("{{userId}}", &credential.user_id),
        ],
    );
    let limit = Duration::from_secs(5);
    let config = evaluate(&code, None, limit).map_err(|e| (e, 0))?;
    let dest = within_origin(&base, &config)?;
    let direct = if dest.scheme() == "http" {
        let port = dest.port_or_known_default().unwrap_or(80);
        let ips = loopback_ips(&dest);
        if ips.is_empty() {
            return Err(invalid("本机 HTTP 仅可使用回环地址"));
        }
        Some(
            ureq::AgentBuilder::new()
                .redirects(0)
                .try_proxy_from_env(false)
                .resolver(move |_: &str| {
                    Ok(ips
                        .iter()
                        .map(|ip| std::net::SocketAddr::new(*ip, port))
                        .collect())
                })
                .build(),
        )
    } else {
        None
    };
    let query = build_request(direct.as_ref().unwrap_or(agent), &dest, &config)?;
    active()?;
    let response = if config["method"] == "POST" {
        let body = config["body"]
            .as_str()
            .ok_or_else(|| invalid("POST 查询需要字符串 body"))?;
        super::read_response_result(query.send_string(body))
    } else {
        super::read_response(query)
    }
    .map_err(|e| e.detail())?;
    active()?;
    let result = evaluate(&code, Some(&response), limit).map_err(|e| (e, 60))?;
    active()?;
    parse_result(&result, "自定义查询").map_err(|e| (e, 60))
}

#[cfg(test)]
#[test]
fn literal_account_key_survives_template_substitution_once() {
    let value = r#"team'a"$x\x-{{userId}}"#;
    let agent = ureq::AgentBuilder::new()
        .middleware(move |request: ureq::Request, _: ureq::MiddlewareNext| {
            assert_eq!(
                request.header("Authorization"),
                Some(format!("Bearer {value}").as_str())
            );
            ureq::Response::new(200, "OK", r#"{"balance":5}"#)
        })
        .build();
    let recipe = Credential {
        script: DEFAULT_SCRIPT.to_owned(),
        api_key: value.to_owned(),
        access_token: String::new(),
        user_id: "42".to_owned(),
    };
    let result = request(&agent, "https://example.invalid", &recipe, || false).unwrap();
    assert_eq!(result.relay.unwrap().compact(), "5 USD");
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/relay_script.rs"
));
