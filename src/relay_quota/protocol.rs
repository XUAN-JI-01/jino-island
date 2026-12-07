//! Translate each site's balance contract into independent display and limit records.
use super::{amount, numeric, script, window, Amount, Kind, Scope, Snapshot, Value, Window};
type Parsed = Result<Snapshot, String>;

fn field(value: &Value, key: &str) -> Result<f64, String> {
    numeric(&value[key]).ok_or_else(|| format!("额度字段 {key} 缺失或不是数字"))
}
fn positive_or_zero(value: &Value, key: &str) -> Result<f64, String> {
    field(value, key).and_then(|v| {
        if v >= 0.0 {
            Ok(v)
        } else {
            Err(format!("额度字段 {key} 不能小于零"))
        }
    })
}
fn timestamp(v: &Value) -> Option<i64> {
    let seconds = match v.as_str() {
        Some(iso) => chrono::DateTime::parse_from_rfc3339(iso).ok()?.timestamp(),
        None => v.as_i64()?,
    };
    (seconds > 0).then_some(seconds)
}
pub(super) fn denied(v: &Value) -> bool {
    ["code", "success", "isValid", "is_active"]
        .iter()
        .any(|key| v[*key] == false)
        || !v["error"].is_null()
}
fn check_unit(row: &Value, unit: &str, required: bool) -> Result<(), String> {
    match &row["unit"] {
        Value::Null if !required => Ok(()),
        value if value.as_str() == Some(unit) => Ok(()),
        _ => Err("站点返回的额度单位不兼容".to_owned()),
    }
}

pub fn parse_general(data: &Value) -> Parsed {
    if denied(data) {
        return Err("站点未授权查询余额".into());
    }
    let unit = data["unit"].as_str().unwrap_or("USD");
    script::validate_unit(unit)?;
    let wallet = amount(
        "账户余额",
        unit,
        Some(field(data, "balance")?),
        None,
        None,
        false,
        Scope::Account,
    );
    Ok(Kind::General.snapshot(vec![wallet], Vec::new(), None))
}
pub fn parse_new_api(data: &Value) -> Parsed {
    if denied(data) {
        return Err("令牌额度查询未通过".into());
    }
    let token = if data["object"] == "token_usage" {
        data
    } else if data["code"] == true {
        &data["data"]
    } else {
        return Err("未找到令牌用量".into());
    };
    if token["object"] != "token_usage" {
        return Err("站点不支持令牌额度查询".into());
    }
    check_unit(token, "quota", false)?;
    let unlimited = token["unlimited_quota"]
        .as_bool()
        .ok_or("站点未报告令牌限额状态")?;
    let used = positive_or_zero(token, "total_used")?;
    let (limit, left) = if unlimited {
        (None, None)
    } else {
        (
            Some(positive_or_zero(token, "total_granted")?),
            Some(field(token, "total_available")?),
        )
    };
    let mut measurements = vec![amount(
        "令牌额度",
        "站点配额",
        left,
        limit,
        Some(used),
        unlimited,
        Scope::Key,
    )];
    let windows = limit
        .zip(left)
        .and_then(|(cap, rest)| window("令牌额度", cap, rest, None, None))
        .into_iter()
        .collect();
    if let Some(wallet) = token.get("user_quota").filter(|v| v.is_object()) {
        check_unit(wallet, "quota", false)?;
        measurements.push(amount(
            "账户额度",
            "站点配额",
            Some(field(wallet, "total_available")?),
            None,
            Some(positive_or_zero(wallet, "total_used")?),
            false,
            Scope::Account,
        ));
    }
    Ok(Kind::NewApi.snapshot(measurements, windows, timestamp(&token["expires_at"])))
}

fn currency(settings: &Value) -> Option<(&str, f64)> {
    if settings["success"] != true {
        return None;
    }
    let config = &settings["data"];
    let divisor = numeric(&config["quota_per_unit"]).filter(|n| *n > 0.0)?;
    let style = config["quota_display_type"]
        .as_str()
        .or_else(|| (config["display_in_currency"] == true).then_some("USD"))?;
    let (unit, per_dollar) = match style {
        "USD" => ("USD", 1.0),
        "CNY" => ("CNY", numeric(&config["usd_exchange_rate"])?),
        "CUSTOM" => {
            let symbol = config["custom_currency_symbol"].as_str()?;
            if symbol.is_empty()
                || symbol.chars().count() > 12
                || symbol.chars().any(char::is_control)
            {
                return None;
            }
            (symbol, numeric(&config["custom_currency_exchange_rate"])?)
        }
        _ => return None,
    };
    let factor = per_dollar / divisor;
    (factor.is_finite() && factor > 0.0).then_some((unit, factor))
}
pub fn parse_new_api_user(user: &Value, status: &Value) -> Parsed {
    if user["success"] != true || denied(user) {
        return Err("账户余额查询失败，请检查用户 Token 和用户 ID".into());
    }
    let item = &user["data"];
    let raw_left = field(item, "quota")?;
    let raw_used = positive_or_zero(item, "used_quota")?;
    let (label, unit, left, used) = currency(status)
        .map(|(symbol, rate)| ("账户余额", symbol, raw_left * rate, raw_used * rate))
        .filter(|(_, _, l, u)| l.is_finite() && u.is_finite())
        .unwrap_or(("账户额度", "站点配额", raw_left, raw_used));
    Ok(Kind::NewApi.snapshot(
        vec![amount(
            label,
            unit,
            Some(left),
            None,
            Some(used),
            false,
            Scope::Account,
        )],
        Vec::new(),
        None,
    ))
}
pub fn parse_one_api(contract: &Value, meter: &Value) -> Parsed {
    if denied(contract)
        || denied(meter)
        || contract["object"] != "billing_subscription"
        || meter["object"] != "list"
    {
        return Err("站点返回的计费信息不完整".into());
    }
    let cap = positive_or_zero(contract, "hard_limit_usd")?;
    let used = positive_or_zero(meter, "total_usage")? * 0.01;
    // The protocol reuses 100 million for unlimited. It does not identify a wallet.
    let cap = (cap != 100_000_000.).then_some(cap);
    let left = cap.map(|value| value - used);
    let periods = cap
        .zip(left)
        .and_then(|(limit, value)| window("计费额度", limit, value, None, None))
        .into_iter()
        .collect();
    Ok(Kind::OneApi.snapshot(
        vec![amount(
            "计费额度",
            "站点单位",
            left,
            cap,
            Some(used),
            false,
            Scope::Unknown,
        )],
        periods,
        timestamp(&contract["access_until"]),
    ))
}

#[derive(Default)]
struct SubUsage {
    amounts: Vec<Amount>,
    periods: Vec<Window>,
}

impl SubUsage {
    fn metered(
        &mut self,
        row: &Value,
        label: &str,
        period_label: &str,
        seconds: Option<i64>,
    ) -> Result<(), String> {
        check_unit(row, "USD", seconds.is_none())?;
        let cap = positive_or_zero(row, "limit")?;
        let spent = positive_or_zero(row, "used")?;
        let left = field(row, "remaining")?;
        self.amounts.push(amount(
            label,
            "USD",
            Some(left),
            Some(cap),
            Some(spent),
            false,
            Scope::Key,
        ));
        self.periods.extend(window(
            period_label,
            cap,
            left,
            seconds,
            seconds.and_then(|_| timestamp(&row["reset_at"])),
        ));
        Ok(())
    }
    fn capped(data: &Value) -> Result<Self, String> {
        let mut result = Self::default();
        if !data["quota"].is_null() {
            result.metered(&data["quota"], "API Key 总额度", "总额度", None)?;
        }
        let mut seen = 0;
        if let Some(limits) = data["rate_limits"].as_array() {
            for row in limits {
                let (index, name, seconds) = match row["window"].as_str() {
                    Some("5h") => (1, "5 小时", 18000),
                    Some("1d") => (2, "每日", 86400),
                    Some("7d") => (4, "每周", 604800),
                    _ => return Err("额度周期无法识别".into()),
                };
                if seen & index != 0 {
                    return Err("站点重复返回了同一个额度周期".into());
                }
                seen |= index;
                result.metered(row, name, name, Some(seconds))?;
            }
        }
        if result.amounts.is_empty() {
            return Err("缺少可验证的额度明细".into());
        }
        if let Some(rest) = numeric(&data["remaining"]).filter(|v| *v >= 0.) {
            result.amounts.insert(
                0,
                amount(
                    "API Key 剩余额度",
                    "USD",
                    Some(rest),
                    None,
                    None,
                    false,
                    Scope::Reported,
                ),
            );
        }
        Ok(result)
    }
    fn unrestricted(data: &Value) -> Result<Self, String> {
        check_unit(data, "USD", true)?;
        let mut result = Self::default();
        let sub = &data["subscription"];
        if !sub.is_object() {
            result.amounts.push(amount(
                "账户余额",
                "USD",
                Some(field(data, "balance")?),
                None,
                None,
                false,
                Scope::Account,
            ));
            return Ok(result);
        }
        for (prefix, label, span) in [
            ("daily", "每日", 86400),
            ("weekly", "每周", 604800),
            ("monthly", "每月", 2592000),
        ] {
            let key = format!("{prefix}_limit_usd");
            if sub[&key].is_null() {
                continue;
            }
            let cap = positive_or_zero(sub, &key)?;
            if cap == 0.0 {
                continue;
            }
            let used = positive_or_zero(sub, &format!("{prefix}_usage_usd"))?;
            let left = (cap - used).max(0.);
            result
                .periods
                .extend(window(label, cap, left, Some(span), None));
            result.amounts.push(amount(
                label,
                "USD",
                Some(left),
                Some(cap),
                Some(used),
                false,
                Scope::Subscription,
            ));
        }
        if result.amounts.is_empty() {
            if numeric(&data["remaining"]) != Some(-1.) {
                return Err("没有可核实的订阅额度".into());
            }
            result.amounts.push(amount(
                "订阅额度",
                "USD",
                None,
                None,
                None,
                true,
                Scope::Subscription,
            ));
        }
        Ok(result)
    }
}
pub fn parse_sub2api(data: &Value) -> Parsed {
    if denied(data) || !(data["isValid"].is_null() || data["isValid"].is_boolean()) {
        return Err("站点拒绝提供额度".into());
    }
    if data["mode"].is_null() {
        let budget = &data["quota"];
        if data["remaining"].is_null() && budget.is_null() {
            return Err("站点未提供用量字段".into());
        }
        let unit = data["unit"]
            .as_str()
            .or_else(|| budget["unit"].as_str())
            .unwrap_or("USD");
        let mut row = serde_json::json!({"planName":"API Key 额度","unit":unit});
        if let Some(left) = numeric(&data["remaining"]).filter(|n| *n >= 0.) {
            row["remaining"] = left.into();
        }
        if let Some(cap) = numeric(&budget["limit"]).filter(|n| *n > 0.) {
            row["total"] = cap.into();
            row["used"] = budget["used"].clone();
        }
        return script::parse_result(&row, "Sub2API");
    }
    check_unit(data, "USD", false)?;
    let usage = match data["mode"].as_str() {
        Some("quota_limited") => SubUsage::capped(data)?,
        Some("unrestricted") => SubUsage::unrestricted(data)?,
        _ => return Err("不支持该站点的额度类型".into()),
    };
    let end =
        timestamp(&data["expires_at"]).or_else(|| timestamp(&data["subscription"]["expires_at"]));
    Ok(Kind::Sub2Api.snapshot(usage.amounts, usage.periods, end))
}
