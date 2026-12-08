//! Open-Meteo transport has no credentials. Try the user's direct route first. Only a transport
//! failure or an eligible service status gets one attempt on their configured proxy.
use super::{parse, Position, Snapshot, FORECAST_DAYS};
use serde_json::Value;
use std::{
    io::Read,
    time::{Duration, Instant},
};
use url::Url;

pub(super) fn network_proxy() -> Option<String> {
    for key in [
        "HTTPS_PROXY",
        "https_proxy",
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(p) = std::env::var(key) {
            if !p.trim().is_empty() {
                return Some(p);
            }
        }
    }
    crate::quota::system_proxy()
}
pub(super) fn http_agent_for(proxy: Option<&str>) -> ureq::Agent {
    let base = ureq::AgentBuilder::new()
        .try_proxy_from_env(false)
        .timeout_connect(Duration::from_secs(4))
        .timeout(Duration::from_secs(12));
    match proxy.and_then(|p| ureq::Proxy::new(p).ok()) {
        Some(p) => base.proxy(p),
        None => base,
    }
    .build()
}
pub(super) fn http_agent() -> ureq::Agent {
    http_agent_for(None)
}

struct Failure {
    reason: String,
    alternate: bool,
    category: String,
}
fn attempt(agent: &ureq::Agent, url: &Url, stage: &str, route: &str) -> Result<Value, Failure> {
    let start = Instant::now();
    let response = agent
        .get(url.as_str())
        .set(
            "User-Agent",
            concat!("JinoIsland/", env!("CARGO_PKG_VERSION")),
        )
        .set("Accept", "application/json")
        .call();
    let result = match response {
        Ok(response) => {
            const MAX: u64 = 1024 * 1024;
            let reader = response.into_reader();
            let mut input = reader.take(MAX + 1);
            let mut bytes = Vec::new();
            let value = input
                .read_to_end(&mut bytes)
                .ok()
                .filter(|&n| n <= MAX as usize)
                .and_then(|_| serde_json::from_slice(&bytes).ok());
            value.ok_or_else(|| Failure {
                reason: "响应格式无效".into(),
                alternate: true,
                category: "invalid_response".into(),
            })
        }
        Err(ureq::Error::Status(status, _)) => Err(Failure {
            reason: format!("服务返回 {status}"),
            category: format!("http_{status}"),
            alternate: matches!(status, 403 | 408 | 500..=599),
        }),
        Err(ureq::Error::Transport(fault)) => {
            let kind = fault.kind();
            let cause = std::error::Error::source(&fault)
                .and_then(|e| e.downcast_ref::<std::io::Error>())
                .map(std::io::Error::kind);
            let reason = match kind {
                ureq::ErrorKind::Dns => "域名解析失败",
                ureq::ErrorKind::ProxyConnect => "代理连接失败",
                ureq::ErrorKind::ProxyUnauthorized => "代理认证失败",
                _ if matches!(
                    cause,
                    Some(std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock)
                ) =>
                {
                    "请求超时"
                }
                _ => "网络连接失败，请检查网络或代理",
            };
            Err(Failure {
                reason: reason.into(),
                alternate: true,
                category: format!("{kind:?}/{cause:?}"),
            })
        }
    };
    if !cfg!(test) {
        let category = result.as_ref().err().map_or("ok", |e| e.category.as_str());
        let host = url.host_str().unwrap_or_default();
        let message = format!(
            "time={} stage={stage} route={route} host={host} elapsed_ms={} result={category}",
            chrono::Utc::now().timestamp(),
            start.elapsed().as_millis()
        );
        crate::resources::append_log(
            &crate::model::config_dir().join("diagnostics"),
            "weather-network.log",
            &message,
        );
    }
    result
}
pub(super) fn get(agent: &ureq::Agent, url: &Url, stage: &str) -> Result<Value, String> {
    get_with_proxy(agent, url, stage, network_proxy().as_deref())
}
pub(super) fn get_with_proxy(
    agent: &ureq::Agent,
    url: &Url,
    stage: &str,
    proxy: Option<&str>,
) -> Result<Value, String> {
    let direct = match attempt(agent, url, stage, "direct") {
        Ok(v) => return Ok(v),
        Err(e) => e,
    };
    if let Some(proxy) = proxy.filter(|_| direct.alternate) {
        return attempt(&http_agent_for(Some(proxy)), url, stage, "proxy")
            .map_err(|e| format!("{stage}：直连{}；代理{}", direct.reason, e.reason));
    }
    Err(format!("{stage}：{}", direct.reason))
}
pub(super) fn locate_with_sources(
    agent: &ureq::Agent,
    sources: &[(&str, bool)],
    proxy: Option<&str>,
) -> Result<Position, String> {
    let urls = sources
        .iter()
        .map(|&(s, backup)| {
            Url::parse(s)
                .map(|u| (u, backup))
                .map_err(|_| "定位服务地址无效".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut eligible = Vec::new();
    let mut last_error = "自动定位暂不可用，请手动选择城市".to_owned();
    let mut try_location = |client: &ureq::Agent, id: usize, route: &str| {
        let (url, backup) = &urls[id];
        match attempt(client, url, "自动定位", route) {
            Ok(body) => match parse_location(&body, *backup) {
                Ok(p) => (Some(p), false),
                Err(e) => {
                    last_error = e;
                    (None, false)
                }
            },
            Err(e) => {
                last_error = format!("自动定位：{}", e.reason);
                (None, e.alternate)
            }
        }
    };
    for index in 0..urls.len() {
        let (found, retry) = try_location(agent, index, "direct");
        if let Some(p) = found {
            return Ok(p);
        }
        if retry {
            eligible.push(index);
        }
    }
    if let Some(proxy) = proxy.filter(|_| !eligible.is_empty()) {
        let client = http_agent_for(Some(proxy));
        for index in eligible {
            if let (Some(p), _) = try_location(&client, index, "proxy") {
                return Ok(p);
            }
        }
    }
    Err(last_error)
}
pub(super) fn parse_location(body: &Value, backup: bool) -> Result<Position, String> {
    if !backup && body["success"].as_bool() != Some(true) {
        return Err("自动定位失败，请在设置里填写城市".into());
    }
    let fields = if backup {
        ["cityName", "regionName", "countryName"]
    } else {
        ["city", "region", "country"]
    };
    let first = fields
        .iter()
        .find_map(|key| body[*key].as_str().map(str::trim).filter(|s| !s.is_empty()));
    let label = first
        .or_else(|| (!backup).then_some("当地"))
        .ok_or("定位结果缺少地区")?;
    let position = Position {
        lat: body["latitude"].as_f64().ok_or("定位结果缺少坐标")?,
        lon: body["longitude"].as_f64().ok_or("定位结果缺少坐标")?,
        label: label.into(),
        region: body[fields[1]].as_str().unwrap_or_default().into(),
    };
    if position.valid() {
        Ok(position)
    } else {
        Err("定位结果坐标无效".into())
    }
}
pub fn locate(agent: &ureq::Agent) -> Result<Position, String> {
    const SERVICES: [(&str, bool); 2] = [
        ("https://ipwho.is/?lang=zh-CN", false),
        ("https://free.freeipapi.com/api/v1/json", true),
    ];
    locate_with_sources(agent, &SERVICES, network_proxy().as_deref())
}
pub(super) fn fetch_forecast(agent: &ureq::Agent, location: Position) -> Result<Snapshot, String> {
    let mut request =
        Url::parse("https://api.open-meteo.com/v1/forecast").map_err(|_| "天气服务地址无效")?;
    request.query_pairs_mut().extend_pairs([
        ("latitude",format!("{:.4}",location.lat)),("longitude",format!("{:.4}",location.lon)),
        ("current","temperature_2m,relative_humidity_2m,apparent_temperature,is_day,weather_code,wind_speed_10m".into()),
        ("hourly","temperature_2m,weather_code,is_day".into()),("forecast_hours","24".into()),
        ("daily","weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset".into()),
        ("timezone","auto".into()),("forecast_days",FORECAST_DAYS.to_string()),
    ]);
    let mut report = parse(&location.label, &get(agent, &request, "天气预报")?)?;
    report.position = Some(location);
    Ok(report)
}
pub(super) fn fetch_at(
    agent: &ureq::Agent,
    city: &str,
    selected: Option<&Position>,
) -> Result<Snapshot, String> {
    let city = city.trim();
    let point = match selected.filter(|p| p.label == city && !city.is_empty() && p.valid()) {
        Some(p) => p.clone(),
        None if city.is_empty() => locate(agent)?,
        None => super::geocode(agent, city)?,
    };
    fetch_forecast(agent, point)
}
pub fn fetch(agent: &ureq::Agent, city: &str) -> Result<Snapshot, String> {
    fetch_at(agent, city, None)
}
