//! Personal WorkBuddy credit readings and island-owned account authorization.
use serde::{Deserialize, Serialize};
#[path = "workbuddy_auth.rs"]
mod auth;
#[path = "workbuddy_display.rs"]
mod display;
pub use auth::{Connect, Connected, LOGIN_REQUIRED, valid_slot, forget_slot};

pub const DISPLAY_SOURCE: &str = "workbuddy-desktop-display";

pub fn uses_display(account: &super::Account) -> bool {
    account.provider == super::Provider::WorkBuddy && account.source == std::path::Path::new(DISPLAY_SOURCE)
}

fn displayed_points(value: f64, source: &str, at: i64) -> Result<super::Snapshot, String> {
    if !value.is_finite() || value < 0.0 || at <= 0 {
        return Err("没有读到有效的积分钱包余额或时间".into());
    }
    Ok(super::Snapshot {
        plan: source.into(),
        at,
        credits: Some(Credits { remaining: value, packages: Vec::new() }),
        ..Default::default()
    })
}

pub(super) fn fetch(agent: &ureq::Agent, account: &super::Account) -> Result<super::Snapshot, (String, u64)> {
    if uses_display(account) {
        return display::read()
            .and_then(|value| displayed_points(value, "WorkBuddy 客户端", chrono::Utc::now().timestamp()))
            .map_err(|reason| (reason, 0));
    }
    auth::fetch(agent, account)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Credits {
    pub remaining: f64,
    pub packages: Vec<(String, f64)>,
}

impl Credits {
    pub fn compact(&self) -> String {
        crate::quota_ui::resident_points(self.remaining)
    }

    pub fn full(&self) -> String {
        let amount = super::deepseek::two_decimals(self.remaining);
        amount
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
}

pub fn parse(value: &serde_json::Value) -> Result<super::Snapshot, String> {
    if value["code"].as_i64() != Some(0) {
        return Err("WorkBuddy 未返回有效的积分结果".into());
    }
    let data = &value["data"];
    let amount = |v: &serde_json::Value| {
        v.as_f64()
            .or_else(|| v.as_str()?.parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n >= 0.0)
    };
    let resources = data["Packages"].as_array().ok_or("积分接口缺少资源包数据")?;
    let mut remaining = 0.0;
    for package in resources {
        remaining += amount(&package["CycleRemainCapacity"]).ok_or("积分余额字段无效")?;
    }
    if !remaining.is_finite() {
        return Err("积分余额超出范围".into());
    }
    let packages = data["CreditGroups"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let name = match row["Kind"].as_str()? {
                "plan_base" => "套餐",
                "plan_bonus" => "加赠",
                "addon" => "加量包",
                "benefit" => "赠送",
                _ => return None,
            };
            let points = amount(&row["CycleRemainCapacity"])?;
            (points > 0.0).then(|| (name.into(), points))
        })
        .collect();
    Ok(super::Snapshot {
        credits: Some(Credits {
            remaining,
            packages,
        }),
        plan: data["SubscriptionPackageName"]
            .as_str()
            .unwrap_or_default()
            .into(),
        at: chrono::Utc::now().timestamp(),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn balance_uses_v300_resource_packages_and_positive_groups() {
        for (data, expected) in [
            (json!({"TotalCredits":"3521.60","Packages":[{"CycleRemainCapacity":"3500"}]}), 3500.0),
            (json!({"Packages":[{"CycleRemainCapacity":"30.5"},{"CycleRemainCapacity":5}]}), 35.5),
            (json!({"Packages":[]}), 0.0),
        ] {
            let points = parse(&json!({"code":0,"data":data})).unwrap().credits.unwrap();
            assert_eq!(points.remaining, expected);
        }
        let snapshot = parse(&json!({"code":0,"data":{"Packages":[{"CycleRemainCapacity":8}],
            "CreditGroups":[{"Kind":"benefit","CycleRemainCapacity":0},{"Kind":"addon","CycleRemainCapacity":"8"}]}})).unwrap();
        assert_eq!(snapshot.credits.unwrap().packages, vec![("加量包".to_owned(),8.0)]);
        for response in [
            json!({"code":401,"data":{"TotalCredits":0}}),
            json!({"code":0,"data":{}}),
            json!({"code":0,"data":{"TotalCredits":20}}),
            json!({"code":0,"data":{"Packages":[{"CycleRemainCapacity":"NaN"}]}}),
            json!({"code":0,"data":{"Packages":[{"CycleRemainCapacity":-1}]}}),
        ] {
            assert!(parse(&response).is_err());
        }
    }

    #[test]
    #[ignore = "Needs an explicitly selected island profile with an authorized personal account"]
    fn live_workbuddy_balance_for_authorized_profile() {
        assert!(std::env::var_os("DAOZAI_DATA_DIR").is_some());
        let config = crate::quota::Config::load();
        let account = config.accounts.iter().find(|a| a.provider == crate::quota::Provider::WorkBuddy && a.enabled)
            .expect("No enabled WorkBuddy account in the selected island profile");
        let snapshot = crate::quota::fetch(&crate::quota::http_agent(), account)
            .unwrap_or_else(|(message, _)| panic!("{message}"));
        println!("WorkBuddy credits: {}", snapshot.credits.expect("Missing credit balance").full());
    }

    #[test]
    #[ignore = "Interactive: opens the provider consent page for one existing island account"]
    fn live_workbuddy_reconnect_then_read_again() {
        assert!(std::env::var_os("DAOZAI_DATA_DIR").is_some());
        let config = crate::quota::Config::load();
        let account = config.accounts.iter().find(|a| a.provider == crate::quota::Provider::WorkBuddy && a.enabled)
            .expect("No enabled WorkBuddy account");
        let expected = account.slot.clone().filter(|s| valid_slot(s)).expect("No existing account binding");
        let mut login = Connect::start(account.alias.clone(), Some(expected.clone()));
        loop {
            if let Some(result) = login.poll() {
                let connected = result.unwrap_or_else(|error| panic!("{error}"));
                assert!(connected.slot.eq_ignore_ascii_case(&expected));
                match connected.snapshot {
                    Ok(snapshot) => assert!(snapshot.credits.is_some()),
                    Err(reason) => eprintln!("已确认个人账号，首次查询结果：{reason}"),
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
        let readback = super::fetch(&crate::quota::http_agent(), account)
            .unwrap_or_else(|(reason, _)| panic!("{reason}"));
        println!("WorkBuddy credits: {}", readback.credits.unwrap().full());
    }
}
