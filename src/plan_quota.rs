//! Normalizes the account endpoints documented by OpenCode, MiniMax and Z.ai.
use super::{Snapshot, Window};
use serde_json::Value;
use std::io::Read;

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum PlanProvider {
    OpenCodeGo,
    MiniMaxChina,
    MiniMaxGlobal,
    GlmChina,
    GlmGlobal,
}

impl PlanProvider {
    pub fn endpoint(self) -> &'static str {
        use PlanProvider::*;
        match self {
            OpenCodeGo => "https://opencode.ai/inference/go/v1/usage",
            MiniMaxChina => "https://api.minimax.cn/v1/token_plan/remains",
            MiniMaxGlobal => "https://api.minimax.io/v1/token_plan/remains",
            GlmChina => "https://open.bigmodel.cn/api/monitor/usage/quota/limit",
            GlmGlobal => "https://api.z.ai/api/monitor/usage/quota/limit",
        }
    }
    fn glm(self) -> bool {
        matches!(self, Self::GlmChina | Self::GlmGlobal)
    }
    fn authorization(self, key: &str) -> String {
        if self.glm() {
            key.to_owned()
        } else {
            format!("Bearer {key}")
        }
    }
}

type Status = (String, u64);
fn status_error(code: u16) -> Status {
    let (hint, delay) = match code {
        300..=399 => ("地址重定向，请核对服务地区", 0),
        401 => ("密钥认证失败，请检查密钥及地区", 0),
        403 => ("查询被拒绝，请检查套餐权限", 60),
        429 => ("查询过于频繁", 180),
        _ => ("服务暂时不可用", 30),
    };
    (format!("套餐额度{hint}（{code}）"), delay)
}
fn failure_glm(data: &Value, http: Option<u16>) -> Status {
    let code = data
        .pointer("/error/code")
        .or_else(|| data.get("code"))
        .and_then(|n| n.as_u64().or_else(|| n.as_str()?.parse().ok()));
    let server_text = data
        .get("msg")
        .and_then(Value::as_str)
        .or_else(|| data["message"].as_str())
        .or_else(|| data.pointer("/error/message")?.as_str())
        .unwrap_or("")
        .to_lowercase();
    let (hint, retry) = match code {
        Some(1003) => ("密钥已过期，请在控制台生成新密钥", 0),
        Some(401 | 1000 | 1001) => ("密钥认证失败，请核对服务地区", 0),
        Some(1005) => ("账号需要二次认证", 60),
        Some(403 | 1220 | 1311) => ("套餐权限不足，请核对所选地区", 60),
        Some(1309 | 1314) => ("套餐已到期，请在控制台检查订阅", 60),
        Some(1315) => ("请使用所选地区的 Coding Plan 套餐 Key", 60),
        Some(1113) => ("账号欠费，请查看账户状态", 60),
        Some(429 | 1302) => ("额度查询过于频繁，请稍后再试", 180),
        Some(1305) => ("服务繁忙", 180),
        Some(1308 | 1310 | 1316..=1321) => ("额度已用尽，请在控制台查看恢复时间", 180),
        _ if [
            "不存在coding plan",
            "不存在 coding plan",
            "套餐不存在",
            "未开通coding plan",
            "no coding plan",
            "coding plan not found",
        ]
        .iter()
        .any(|s| server_text.contains(s)) =>
        {
            ("未查询到有效的 Coding Plan，请确认已开通订阅", 60)
        }
        _ if server_text.contains("invalid api key") || server_text.contains("token expired") => {
            ("密钥无效或已过期", 0)
        }
        _ => {
            if let Some(status) = http {
                return status_error(status);
            }
            let text = code
                .filter(|n| *n < 10000)
                .map(|n| format!("GLM 额度请求失败（业务码 {n}）"))
                .unwrap_or_else(|| "暂时无法读取 GLM 额度".to_owned());
            return (text, 30);
        }
    };
    (format!("GLM {hint}"), retry)
}

pub fn request(agent: &ureq::Agent, provider: PlanProvider, key: &str) -> Result<Snapshot, Status> {
    let key = key.trim();
    if key.is_empty()
        || key.len() > 8192
        || key.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(("请输入有效的套餐 API Key".into(), 0));
    }
    let response = match agent
        .get(provider.endpoint())
        .set("Accept", "application/json")
        .set("Authorization", &provider.authorization(key))
        .call()
    {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(_) => return Err(("连接额度服务失败，请检查网络、代理和所选地区".into(), 30)),
    };
    let status = response.status();
    let success = (200..300).contains(&status);
    if !success && (!provider.glm() || (300..400).contains(&status)) {
        return Err(status_error(status));
    }
    const LIMIT: usize = 1024 * 1024;
    let mut raw = Vec::new();
    response
        .into_reader()
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| ("额度数据读取失败".to_owned(), 30))?;
    if raw.len() > LIMIT {
        return Err(("额度服务响应过大".into(), 30));
    }
    let body = serde_json::from_slice(&raw);
    if !success {
        return Err(failure_glm(
            body.as_ref().unwrap_or(&Value::Null),
            Some(status),
        ));
    }
    let body = body.map_err(|_| ("服务未返回 JSON 额度数据".to_owned(), 30))?;
    parse(provider, &body).map_err(|msg| {
        (
            msg,
            if provider.glm() {
                failure_glm(&body, None).1
            } else {
                30
            },
        )
    })
}

fn positive(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|n| n.is_finite() && *n >= 0.)
}
fn percentage(v: &Value) -> Option<f64> {
    positive(v).filter(|n| *n <= 100.)
}
fn seconds_from_ms(v: &Value) -> Option<i64> {
    positive(v)
        .filter(|n| (1_000_000_000_000.0..=253_402_300_799_000.0).contains(n))
        .map(|m| (m / 1000.) as i64)
}
fn row(
    title: impl Into<String>,
    remaining: f64,
    reset: Option<i64>,
    seconds: Option<i64>,
) -> Window {
    Window {
        label: title.into(),
        remaining: remaining as f32,
        reset,
        seconds,
        amount: None,
    }
}
fn go(data: &Value, s: &mut Snapshot) -> Result<(), String> {
    if !data["error"].is_null() {
        return Err("暂时无法读取 OpenCode Go 订阅额度".into());
    }
    s.plan = "订阅额度".into();
    for (name, label) in [("rolling", "滚动"), ("weekly", "本周"), ("monthly", "本月")] {
        let item = &data["usage"][name];
        if let Some(used) = percentage(&item["percent"]) {
            let reset = item["resetsAt"]
                .as_str()
                .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                .map(|t| t.timestamp());
            s.windows.push(row(label, 100. - used, reset, None));
        }
    }
    Ok(())
}
fn minimax(data: &Value, s: &mut Snapshot) -> Result<(), String> {
    if data
        .pointer("/base_resp/status_code")
        .is_some_and(|c| positive(c) != Some(0.))
    {
        return Err("MiniMax 拒绝了本次查询，请检查套餐密钥及服务地区".into());
    }
    let list = data["model_remains"]
        .as_array()
        .ok_or("MiniMax 没有返回模型额度")?;
    let pool = ["general", "MiniMax-M*"]
        .into_iter()
        .find_map(|name| list.iter().find(|v| v["model_name"] == name))
        .ok_or("MiniMax 没有返回编程套餐")?;
    s.plan = "编程套餐".into();
    for (name, title, begin, end) in [
        ("current_interval", "当前周期", "start_time", "end_time"),
        (
            "current_weekly",
            "本周",
            "weekly_start_time",
            "weekly_end_time",
        ),
    ] {
        let field = |suffix: &str| &pool[format!("{name}_{suffix}")];
        if !field("status").is_null() && !matches!(field("status").as_u64(), Some(1 | 2)) {
            continue;
        }
        let pct = if field("remaining_percent").is_null() {
            positive(field("total_count"))
                .filter(|n| *n > 0.)
                .zip(positive(field("usage_count")))
                .filter(|(total, left)| left <= total)
                .map(|(total, left)| 100. * left / total)
        } else {
            percentage(field("remaining_percent"))
        };
        let Some(mut pct) = pct else { continue };
        if name == "current_weekly" && !pool["weekly_boost_permille"].is_null() {
            let multiplier = positive(&pool["weekly_boost_permille"])
                .filter(|n| *n > 0. && *n <= 10_000.)
                .ok_or("MiniMax 周额度倍率无效")?;
            pct *= multiplier / 1000.;
        }
        let reset = seconds_from_ms(&pool[end]);
        let seconds = reset
            .zip(seconds_from_ms(&pool[begin]))
            .map(|(end, begin)| end - begin)
            .filter(|n| *n > 0);
        s.windows.push(row(title, pct, reset, seconds));
    }
    Ok(())
}
fn glm(data: &Value, s: &mut Snapshot) -> Result<(), String> {
    if !data["error"].is_null()
        || data["success"] == false
        || (!data["code"].is_null() && !matches!(positive(&data["code"]), Some(0. | 200.)))
    {
        return Err(failure_glm(data, None).0);
    }
    let payload = data.get("data").filter(|v| v.is_object()).unwrap_or(data);
    let quotas = payload["limits"]
        .as_array()
        .ok_or("GLM 没有返回套餐用量周期")?;
    if quotas.len() > 16 {
        return Err("GLM 返回的额度周期过多".into());
    }
    s.plan = payload["level"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.len() <= 64 && !s.chars().any(char::is_control))
        .unwrap_or("Coding Plan")
        .to_owned();
    for limit in quotas {
        let Some(used) = percentage(&limit["percentage"]) else {
            continue;
        };
        let unit = match limit["unit"].as_i64() {
            Some(1) => Some(86400_i64),
            Some(3) => Some(3600),
            Some(5) => Some(60),
            Some(6) => Some(604800),
            _ => None,
        };
        let seconds = unit
            .zip(limit["number"].as_i64())
            .filter(|(_, n)| *n > 0)
            .and_then(|(unit, n)| unit.checked_mul(n));
        let reset = limit["nextResetTime"].as_i64().filter(|t| *t > 0).map(|t| {
            if t > 10_000_000_000 {
                t / 1000
            } else {
                t
            }
        });
        match limit["type"].as_str() {
            Some("TIME_LIMIT") => s.extra.push(row("工具调用", 100. - used, reset, seconds)),
            Some("TOKENS_LIMIT" | "CREDIT_LIMIT") => {
                s.windows
                    .push(row(super::cadence(seconds), 100. - used, reset, seconds))
            }
            _ => {}
        }
    }
    if s.windows.is_empty() {
        return Err("GLM 没有返回编程额度".into());
    }
    Ok(())
}
pub fn parse(provider: PlanProvider, json: &Value) -> Result<Snapshot, String> {
    let mut snapshot = Snapshot {
        at: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    match provider {
        PlanProvider::OpenCodeGo => go(json, &mut snapshot)?,
        PlanProvider::MiniMaxGlobal | PlanProvider::MiniMaxChina => minimax(json, &mut snapshot)?,
        _ => glm(json, &mut snapshot)?,
    }
    if snapshot.windows.is_empty() && snapshot.extra.is_empty() {
        return Err("服务未提供可用的有限额度".into());
    }
    Ok(snapshot)
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/plan_quota.rs"
));
