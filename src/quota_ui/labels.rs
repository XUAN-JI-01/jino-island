use super::{quota, Account, App, Provider, Snapshot};
use chrono::{DateTime, Datelike, Local};
use std::fmt::Write;

pub(super) fn reset_text(moment: Option<i64>, now: &DateTime<Local>) -> String {
    let local = moment
        .and_then(|seconds| DateTime::from_timestamp(seconds, 0))
        .map(|utc| utc.with_timezone(&Local));
    match local {
        None => crate::tr!("重置时间未知", "Reset time unknown").into(),
        Some(t) if t.timestamp() <= now.timestamp() => {
            crate::tr!("等待刷新", "Waiting to refresh").into()
        }
        Some(t) => {
            let pattern = match (t.date_naive() == now.date_naive(), t.year() == now.year()) {
                (true, _) => crate::tr!("今天 %H:%M 重置", "Resets today at %H:%M"),
                (_, true) => crate::tr!("%-m月%-d日 %H:%M 重置", "Resets %b %-d at %H:%M"),
                _ => crate::tr!("%Y/%-m/%-d %H:%M 重置", "Resets %Y/%-m/%-d at %H:%M"),
            };
            t.format(pattern).to_string()
        }
    }
}
pub(super) fn antigravity_status(reading: &Snapshot) -> &'static str {
    match reading.antigravity.as_ref().and_then(|a| a.mode) {
        Some(mode) => mode.label(),
        None => crate::tr!("额度暂不可用", "Quota unavailable"),
    }
}
pub(super) fn snapshot_details(reading: &Snapshot) -> String {
    if let Some(v) = reading.relay.as_ref() {
        return v.full();
    }
    let now = Local::now();
    let mut output = String::new();
    for window in reading.windows.iter().chain(&reading.extra) {
        let amount = match &reading.antigravity {
            Some(_) => window.value_text(),
            None => format!("{:.1}%", window.remaining),
        };
        let line = crate::tr!("{}：剩余 {} · {}","{}: {} left · {}";window.display_label(),amount,reset_text(window.reset,&now));
        let _ = writeln!(output, "{line}");
    }
    if let Some(agent) = &reading.antigravity {
        if let Some(scope) = agent.mode {
            let _ = writeln!(output, "{}", scope.label());
        }
        for row in &agent.unavailable {
            let status = match row.disabled {
                true => crate::tr!("已停用", "Disabled"),
                false => crate::tr!("不可用", "Unavailable"),
            };
            output.push_str(&crate::tr!("{}：{}","{}: {}";quota::display_label(&row.label),status));
            if row.reset.is_some() {
                let _ = write!(output, " · {}", reset_text(row.reset, &now));
            }
            output.push('\n');
        }
        if let Some(amount) = agent.credits {
            output.push_str(&crate::tr!("AI 积分：{amount}","AI credits: {amount}";));
            if let Some(dt) = agent
                .credits_at
                .and_then(|s| DateTime::from_timestamp(s, 0))
            {
                let time = dt.with_timezone(&Local).format("%H:%M").to_string();
                output.push_str(&crate::tr!(" · {time} 查询"," · checked {time}";));
            }
        }
        if output.is_empty() {
            output.push_str(antigravity_status(reading));
        }
    }
    if output.ends_with('\n') {
        output.pop();
    }
    output
}
pub(super) fn quota_summary(snapshot: &Snapshot) -> String {
    if snapshot.antigravity.is_some() {
        return match snapshot.antigravity_windows().first() {
            Some(w) => w.summary(),
            None => antigravity_status(snapshot).to_owned(),
        };
    }
    match (&snapshot.credits, &snapshot.wallet) {
        (Some(points), _) => crate::tr!("积分 {}","Credits {}";points.full()),
        (_, Some(wallet)) if !wallet.available => {
            crate::tr!("余额不可用", "Balance unavailable").into()
        }
        (_, Some(wallet)) => {
            let balance = wallet.primary();
            crate::tr!("余额 {}","Balance {}";balance.full(balance.total))
        }
        _ => match snapshot.rings().first() {
            Some(w) => crate::tr!("{} 剩余 {}","{} · {} left";w.display_label(),w.value_text()),
            None => crate::tr!("已连接", "Connected").into(),
        },
    }
}
impl App {
    pub(super) fn quota_ring_summary(
        &self,
        account: &Account,
        reading: Option<&Snapshot>,
    ) -> String {
        if let Some(usage) = reading {
            let windows = usage.rings();
            if windows.is_empty() && account.provider == Provider::Antigravity {
                return antigravity_status(usage).to_owned();
            }
            let mut buf = String::new();
            for period in windows {
                if !buf.is_empty() {
                    buf.push_str(" · ");
                }
                buf.push_str(&period.summary());
            }
            return buf;
        }
        if self.quota.busy.contains(&account.id) {
            return crate::tr!("正在更新", "Updating").into();
        }
        match (account.provider, self.quota.rows.get(&account.id)) {
            (Provider::Antigravity, Some(Err(reason))) => reason.clone(),
            _ => crate::tr!("额度暂不可用", "Quota unavailable").into(),
        }
    }
}
/// Compact monetary values along a vertical screen edge. Drop digits beyond its precision.
pub(crate) fn side_amount(value: f64, symbol: &str) -> String {
    if !value.is_finite() {
        return format!("{symbol}--");
    }
    let magnitude = value.abs();
    let (divisor, unit) = if magnitude < 1e3 {
        (1.0, "")
    } else if magnitude < 1e4 {
        (1e3, "k")
    } else if magnitude < 1e7 {
        (1e4, "万")
    } else {
        (1e8, "亿")
    };
    let scaled = magnitude / divisor;
    let decimals = match (unit.is_empty(), scaled) {
        (false, n) if n < 10.0 => 2,
        (_, n) if n < 100.0 => 1,
        _ => 0,
    };
    let factor = [1.0, 10.0, 100.0][decimals];
    let clipped = (scaled * factor).floor() / factor;
    let mut result = String::new();
    if value < 0.0 && clipped > 0.0 {
        result.push('-');
    }
    result.push_str(symbol);
    let mut digits = format!("{clipped:.decimals$}");
    if decimals > 0 {
        while digits.ends_with('0') {
            digits.pop();
        }
        if digits.ends_with('.') {
            digits.pop();
        }
    }
    result.push_str(&digits);
    result.push_str(unit);
    result
}
