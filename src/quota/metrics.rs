//! Normalized quota units and saved readings.
use super::{antigravity, deepseek, relay, workbuddy, Account, Provider};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{borrow::Cow, cmp::Ordering};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub label: String,
    pub seconds: Option<i64>,
    pub remaining: f32,
    pub reset: Option<i64>,
    #[serde(default)]
    pub amount: Option<Amount>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Amount {
    pub remaining: f64,
    pub limit: f64,
}
impl Amount {
    pub fn new(remaining: f64, limit: f64) -> Self {
        let limit = if limit.is_finite() {
            limit.max(0.0)
        } else {
            0.0
        };
        let remaining = if remaining.is_finite() {
            remaining.clamp(0.0, limit)
        } else {
            0.0
        };
        Self { remaining, limit }
    }
    pub fn short(&self) -> String {
        if self.remaining < 100.0 {
            credit_text(self.remaining)
        } else {
            format!("{:.0}", self.remaining)
        }
    }
    pub fn full(&self) -> String {
        format!(
            "{} / {}",
            credit_text(self.remaining),
            credit_text(self.limit)
        )
    }
}
fn credit_text(value: f64) -> String {
    let digits = if value < 1.0 { 2 } else { 1 };
    let scale = if digits == 2 { 100.0 } else { 10.0 };
    let rounded = (value * scale).round() / scale;
    if rounded.fract() == 0.0 || rounded >= 1000.0 {
        return format!("{rounded:.0}");
    }
    format!("{rounded:.digits$}")
}
impl Window {
    pub(crate) fn display_label(&self) -> Cow<'_, str> {
        display_label(&self.label)
    }
    pub fn value_text(&self) -> String {
        match self.amount.as_ref() {
            Some(value) => value.full(),
            None if self.remaining > 0.0 && self.remaining < 1.0 => "<1%".into(),
            _ => format!("{:.0}%", self.remaining),
        }
    }
    pub fn summary(&self) -> String {
        crate::tr!("{}剩余 {}", "{} · {} left";self.display_label(),self.value_text())
    }
}
const TITLES: &[(&str, &str)] = &[
    ("今天", "Today"),
    ("今日", "Today"),
    ("本周", "Weekly"),
    ("每周", "Weekly"),
    ("每月", "Monthly"),
    ("本月", "Monthly"),
    ("滚动", "Rolling"),
    ("订阅额度", "Plan quota"),
    ("额度周期", "Quota period"),
    ("当前周期", "Current period"),
    ("本月总额度", "Monthly total"),
    ("本月编程", "Monthly coding"),
    ("月度额度", "Monthly quota"),
    ("共享周额度", "Shared weekly quota"),
    ("活动额度", "Event quota"),
    ("其他额度", "Other quota"),
    ("额外额度", "Additional quota"),
    ("可用点数", "Available credits"),
    ("试用额度", "Trial credits"),
    ("赠送 / 加购额度", "Bonus / purchased credits"),
    ("超额上限余量", "Overage left"),
    ("工具调用", "Tool quota"),
    ("工具额度", "Tool quota"),
    ("账户余额", "Account balance"),
    ("余额", "Balance"),
    ("剩余额度", "Remaining quota"),
    ("令牌额度", "Token quota"),
    ("计费额度", "Billing quota"),
    ("总额度", "Total quota"),
];
fn english_title(title: &str) -> Option<Cow<'_, str>> {
    if let Some((_, en)) = TITLES.iter().find(|(zh, _)| *zh == title) {
        return Some(Cow::Borrowed(en));
    }
    for (unit, english) in [
        ("分钟", "m"),
        ("小时", "h"),
        ("天", "d"),
        ("本周", " Weekly"),
        ("每周", " Weekly"),
    ] {
        let Some(stem) = title.strip_suffix(unit).and_then(|s| s.strip_suffix(' ')) else {
            continue;
        };
        if english.starts_with(' ')
            || stem
                .split_whitespace()
                .next_back()
                .is_some_and(|w| w.parse::<u64>().is_ok())
        {
            return Some(Cow::Owned(format!("{stem}{english}")));
        }
    }
    None
}
pub(crate) fn display_label(label: &str) -> Cow<'_, str> {
    if !crate::locale::is_english() {
        return Cow::Borrowed(label);
    }
    let (prefix, title) = label.rsplit_once(" · ").unwrap_or(("", label));
    let Some(english) = english_title(title) else {
        return Cow::Borrowed(label);
    };
    match prefix {
        "" => english,
        "活动" => format!("Event · {english}").into(),
        "额外额度" => format!("Additional · {english}").into(),
        other => format!("{other} · {english}").into(),
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub at: i64,
    pub plan: String,
    pub windows: Vec<Window>,
    pub extra: Vec<Window>,
    pub wallet: Option<deepseek::Wallet>,
    pub credits: Option<workbuddy::Credits>,
    #[serde(default)]
    pub relay: Option<relay::Quota>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub antigravity: Option<antigravity::Details>,
}

impl Account {
    pub(crate) fn cache_identity_marker(&self) -> Value {
        match self.provider {
            Provider::Claude => Value::from("statusline-v2"),
            _ => Value::Bool(true),
        }
    }
    pub(crate) fn cached_snapshot(&self, cache: &Value) -> Option<Snapshot> {
        self.cached_entry(cache.get(&self.id)?)
    }
    pub(crate) fn cached_entry(&self, record: &Value) -> Option<Snapshot> {
        if matches!(
            self.provider,
            Provider::ZCode | Provider::Kimi | Provider::Antigravity
        ) || self.official_usage_page().is_some()
        {
            return None;
        }
        let same_source = record.get("source").and_then(Value::as_str) == self.source.to_str();
        if record.get("provider")?.as_str() != Some(self.provider.name())
            || record.get("slot").and_then(Value::as_str) != self.slot.as_deref()
        {
            return None;
        }
        if (self.provider.api_key() || matches!(self.provider, Provider::Codex | Provider::Claude | Provider::WorkBuddy))
            && !same_source
        {
            return None;
        }
        if self.provider == Provider::Claude
            && record.get("local_identity_checked") != Some(&self.cache_identity_marker())
        {
            return None;
        }
        let snapshot = Snapshot::deserialize(record.get("snapshot")?).ok()?;
        if snapshot.at <= 0
            || snapshot
                .wallet
                .as_ref()
                .is_some_and(|wallet| wallet.balances.is_empty())
        {
            None
        } else {
            Some(snapshot)
        }
    }
}
fn sooner(left: &Window, right: &Window) -> Ordering {
    left.seconds
        .unwrap_or(i64::MAX)
        .cmp(&right.seconds.unwrap_or(i64::MAX))
}
fn scarcer(left: &Window, right: &Window) -> Ordering {
    left.remaining
        .total_cmp(&right.remaining)
        .then_with(|| sooner(left, right))
}
impl Snapshot {
    pub(crate) fn antigravity_windows(&self) -> Vec<&Window> {
        let mut rows: Vec<_> = self.windows.iter().chain(&self.extra).collect();
        rows.sort_by(|a, b| scarcer(a, b));
        rows
    }
    pub fn rings(&self) -> Vec<&Window> {
        let anti = self.antigravity.is_some();
        let mut first = None;
        let mut second = None;
        let less = if anti { scarcer } else { sooner };
        for row in self
            .windows
            .iter()
            .chain(self.extra.iter().filter(|_| anti))
        {
            if first.is_none_or(|old| less(row, old).is_lt()) {
                second = first;
                first = Some(row);
            } else if second.is_none_or(|old| less(row, old).is_lt()) {
                second = Some(row);
            }
        }
        first.into_iter().chain(second).collect()
    }
}
fn real(input: &Value) -> Option<f64> {
    let n = match input {
        Value::Number(n) => n.as_f64()?,
        Value::String(s) => s.parse().ok()?,
        _ => return None,
    };
    n.is_finite().then_some(n)
}
pub(crate) fn reset(input: &Value) -> Option<i64> {
    match input {
        Value::Number(n) => n.as_i64().filter(|n| *n > 0),
        Value::String(s) => chrono::DateTime::parse_from_rfc3339(s)
            .ok()
            .map(|d| d.timestamp()),
        _ => None,
    }
}
pub(crate) fn cadence(seconds: Option<i64>) -> String {
    let Some(seconds) = seconds.filter(|n| *n > 0) else {
        return "额度周期".to_owned();
    };
    match seconds {
        86_400 => "今日".to_owned(),
        604_800 => "本周".to_owned(),
        n => {
            let (divisor, unit) = [(86_400, "天"), (3_600, "小时")]
                .into_iter()
                .find(|(unit, _)| n % unit == 0)
                .unwrap_or((60, "分钟"));
            format!("{} {unit}", n / divisor)
        }
    }
}
fn normalized(used: f64, period: Option<i64>, until: Option<i64>) -> Window {
    Window {
        label: cadence(period),
        seconds: period,
        remaining: (100.0 - used).clamp(0.0, 100.0) as f32,
        reset: until,
        amount: None,
    }
}
fn codex_period(value: &Value) -> Option<Window> {
    let used = real(value.get("used_percent")?)?;
    let period = value
        .get("limit_window_seconds")
        .and_then(Value::as_i64)
        .filter(|v| *v > 0);
    Some(normalized(
        used,
        period,
        value.get("reset_at").and_then(reset),
    ))
}
const PERIODS: [&str; 2] = ["primary_window", "secondary_window"];
fn codex_snapshot(snapshot: &mut Snapshot, doc: &Value) -> Result<(), String> {
    let plan = doc
        .get("rate_limit")
        .and_then(Value::as_object)
        .ok_or("服务没有返回额度信息")?;
    for sample in PERIODS
        .iter()
        .filter_map(|key| plan.get(*key))
        .filter(|v| !v.is_null())
    {
        snapshot
            .windows
            .push(codex_period(sample).ok_or("额度字段不完整，暂时无法判断周期")?);
    }
    if let Some(groups) = doc.get("additional_rate_limits").and_then(Value::as_array) {
        for group in groups {
            let label = ["limit_name", "limit_id"]
                .into_iter()
                .find_map(|k| group.get(k).and_then(Value::as_str))
                .unwrap_or("额外额度");
            for mut row in PERIODS
                .into_iter()
                .filter_map(|name| codex_period(group.get("rate_limit")?.get(name)?))
            {
                row.label.insert_str(0, " · ");
                row.label.insert_str(0, label);
                snapshot.extra.push(row);
            }
        }
    }
    Ok(())
}
pub fn parse(provider: Provider, doc: &Value) -> Result<Snapshot, String> {
    let mut snapshot = Snapshot {
        plan: doc
            .get("plan_type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .into(),
        at: chrono::Utc::now().timestamp(),
        ..Snapshot::default()
    };
    match provider {
        Provider::Codex => codex_snapshot(&mut snapshot, doc)?,
        Provider::Claude => {
            for (name, period) in [("five_hour", 18_000), ("seven_day", 604_800)] {
                if let Some(sample) = doc.get(name) {
                    if let Some(used) = sample.get("utilization").and_then(real) {
                        snapshot.windows.push(normalized(
                            used,
                            Some(period),
                            sample.get("resets_at").and_then(reset),
                        ));
                    }
                }
            }
        }
        Provider::Kimi => return super::kimi_session::snapshot(doc),
        Provider::DeepSeek => return deepseek::parse(doc),
        Provider::WorkBuddy => return workbuddy::parse(doc),
        other if other.api_key() => return Err("请使用对应服务的地区及协议解析额度".into()),
        _ => return Err(super::official_usage::official_only_message()),
    }
    if snapshot.windows.is_empty() {
        return Err("服务未提供周期额度，暂不绘制进度".into());
    }
    snapshot.windows.sort_by(sooner);
    Ok(snapshot)
}
