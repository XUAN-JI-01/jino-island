//! Convert the CLI's zero-turn usage envelope into independently labelled windows.
use super::UnavailableWindow;
use crate::quota::Window;
use serde_json::Value;

const FIVE_HOURS: i64 = 18_000;
const WEEKLY: i64 = 604_800;

pub(super) struct Usage {
    pub windows: Vec<Window>,
    pub unavailable: Vec<UnavailableWindow>,
}

fn payload<'a>(json: &'a Value, command: &str) -> Option<&'a Value> {
    let no_tokens = json
        .pointer("/usage/total_tokens")
        .is_none_or(|n| n.as_u64() == Some(0));
    let header = json.get("command")?;
    if json["status"] != "SUCCESS"
        || json["num_turns"].as_u64() != Some(0)
        || !no_tokens
        || header["name"] != command
    {
        return None;
    }
    header.get("data").filter(|data| data.is_object())
}
fn printable(text: &Value) -> Option<&str> {
    text.as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 128 && !s.chars().any(char::is_control))
}
fn model_period(id: &str) -> Option<(&'static str, i64)> {
    let (family, period) = id.rsplit_once('-')?;
    let name = match (family, period) {
        ("gemini", "5h" | "weekly") => "Gemini",
        ("3p", "5h" | "weekly") => "Claude/GPT",
        ("gemini-argon", "5h" | "weekly") | ("gemini-argon-wtu", "weekly") => "Argon",
        _ => return None,
    };
    Some((name, if period == "5h" { FIVE_HOURS } else { WEEKLY }))
}

impl Usage {
    fn insert(&mut self, group: Option<&str>, item: &Value) {
        let Some(id) = printable(&item["id"]) else {
            return;
        };
        let model = model_period(id);
        let cadence = printable(&item["window"]);
        let seconds = match cadence {
            Some("5h") => Some(FIVE_HOURS),
            Some("weekly") => Some(WEEKLY),
            Some(_) => None,
            None => model.map(|pair| pair.1),
        };
        let period = match seconds {
            Some(FIVE_HOURS) => Some("5 小时"),
            Some(WEEKLY) => Some("本周"),
            _ => cadence,
        };
        let friendly = printable(&item["name"]);
        let label = match (model, group) {
            (Some((pool, _)), _) => format!("{pool} {}", period.or(friendly).unwrap_or("额度")),
            (None, Some(name)) => {
                let detail = friendly.or(period).unwrap_or(id);
                if detail == name {
                    name.to_owned()
                } else {
                    format!("{name} · {detail}")
                }
            }
            (None, None) => friendly.unwrap_or(id).to_owned(),
        };
        let reset = item["reset_time"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|t| t.timestamp())
            .filter(|&ts| ts > 0);
        let disabled = item["disabled"].as_bool().unwrap_or(false);
        match item["remaining_fraction"].as_f64() {
            Some(value) if !disabled && (0.0..=1.0).contains(&value) => {
                let remaining = if value == 0. {
                    0.
                } else {
                    ((100. * value) as f32).max(f32::MIN_POSITIVE)
                };
                self.windows.push(Window {
                    label,
                    seconds,
                    remaining,
                    reset,
                    amount: None,
                });
            }
            _ => self.unavailable.push(UnavailableWindow {
                label,
                reset,
                disabled,
            }),
        }
    }
}

pub(super) fn usage(report: &Value) -> Result<Usage, String> {
    const ERROR: &str = "Antigravity CLI 未返回有效的额度报告";
    let data = payload(report, "usage").ok_or(ERROR)?;
    let mut output = Usage {
        windows: Vec::new(),
        unavailable: Vec::new(),
    };
    if let Some(groups) = data.get("groups").filter(|g| !g.is_null()) {
        for group in groups.as_array().ok_or(ERROR)? {
            if let Some(buckets) = group["buckets"].as_array() {
                for item in buckets {
                    output.insert(printable(&group["name"]), item);
                }
            }
        }
    }
    output.windows.sort_by(|a, b| {
        a.remaining.total_cmp(&b.remaining).then(
            a.seconds
                .unwrap_or(i64::MAX)
                .cmp(&b.seconds.unwrap_or(i64::MAX)),
        )
    });
    Ok(output)
}

pub(super) fn credits(report: &Value) -> Option<f64> {
    payload(report, "credits")?
        .get("remaining_credits")?
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 0.)
}

#[cfg(test)]
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/compat_v305/antigravity_quota/parse.rs"
));
