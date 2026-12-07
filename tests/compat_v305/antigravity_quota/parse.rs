// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(name: &str, data: Value) -> Value {
        json!({
            "status": "SUCCESS",
            "num_turns": 0,
            "usage": { "total_tokens": 0 },
            "command": { "name": name, "data": data }
        })
    }

    #[test]
    fn verified_report_without_groups_is_distinct_from_invalid_shape() {
        let result = usage(&report("usage", json!({"description": "No quota details"}))).unwrap();
        assert!(result.windows.is_empty());
        assert!(result.unavailable.is_empty());
        assert!(usage(&report("usage", json!({"groups": 0}))).is_err());
    }

    #[test]
    fn weekly_only_report_keeps_both_pools_without_inventing_windows() {
        let result = usage(&report(
            "usage",
            json!({
                "groups": [
                    {"name": "Gemini Models", "buckets": [
                        {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.875,
                         "reset_time": "2026-11-26T22:16:37Z"}
                    ]},
                    {"name": "Claude and GPT models", "buckets": [
                        {"id": "3p-weekly", "window": "weekly", "remaining_fraction": 0.625}
                    ]}
                ]
            }),
        ))
        .unwrap();

        assert_eq!(result.windows.len(), 2);
        assert_eq!(result.windows[0].label, "Claude/GPT 本周");
        assert_eq!(result.windows[0].remaining, 62.5);
        assert_eq!(result.windows[0].reset, None);
        assert_eq!(result.windows[1].label, "Gemini 本周");
        assert_eq!(result.windows[1].seconds, Some(WEEKLY));
        assert_eq!(result.windows[1].remaining, 87.5);
        assert_eq!(result.windows[1].reset, Some(1_795_731_397));
        assert!(result.unavailable.is_empty());
    }

    #[test]
    fn keeps_distinct_model_pools_and_sorts_urgent_windows_first() {
        let result = usage(&report(
            "usage",
            json!({
                "groups": [
                    {"name": "Gemini Models", "buckets": [
                        {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.25},
                        {"id": "gemini-5h", "window": "5h", "remaining_fraction": 0.25}
                    ]},
                    {"name": "Claude and GPT models", "buckets": [
                        {"id": "3p-weekly", "window": "weekly", "remaining_fraction": 0.0},
                        {"id": "3p-5h", "window": "5h", "remaining_fraction": 1.0}
                    ]},
                    {"name": "Gemini 4 Argon", "buckets": [
                        {"id": "gemini-argon-wtu-weekly", "remaining_fraction": 0.1}
                    ]},
                    {"name": "Future Pool", "buckets": [
                        {"id": "future-monthly", "name": "Monthly Allowance", "window": "monthly",
                         "remaining_fraction": 0.125}
                    ]}
                ]
            }),
        ))
        .unwrap();

        let labels: Vec<_> = result
            .windows
            .iter()
            .map(|window| window.label.as_str())
            .collect();
        assert_eq!(
            labels,
            [
                "Claude/GPT 本周",
                "Argon 本周",
                "Future Pool · Monthly Allowance",
                "Gemini 5 小时",
                "Gemini 本周",
                "Claude/GPT 5 小时"
            ]
        );
        assert_eq!(result.windows[0].remaining, 0.0);
        assert_eq!(result.windows[2].seconds, None);
        assert_eq!(result.windows[3].seconds, Some(FIVE_HOURS));
    }

    #[test]
    fn unavailable_buckets_keep_reset_without_fabricating_zero() {
        let result = usage(&report(
            "usage",
            json!({
                "groups": [{"buckets": [
                    {"id": "disabled", "disabled": true, "remaining_fraction": 0,
                     "reset_time": "2026-11-27T06:16:37+08:00"},
                    {"id": "missing"},
                    {"id": "invalid", "remaining_fraction": 1.2, "reset_time": "invalid"},
                    {"id": "tiny", "remaining_fraction": 1e-100}
                ]}]
            }),
        ))
        .unwrap();

        assert_eq!(result.windows.len(), 1);
        assert!(result.windows[0].remaining > 0.0);
        assert_eq!(result.unavailable.len(), 3);
        assert_eq!(result.unavailable[0].label, "disabled");
        assert!(result.unavailable[0].disabled);
        assert_eq!(result.unavailable[0].reset, Some(1_795_731_397));
        assert!(!result.unavailable[1].disabled);
        assert_eq!(result.unavailable[2].reset, None);
    }

    #[test]
    fn accepts_empty_usage_but_rejects_wrong_command_or_model_output() {
        let data = json!({"groups": []});
        let mut input = report("usage", data.clone());
        assert!(usage(&input).unwrap().windows.is_empty());
        assert!(usage(&report("credits", data)).is_err());
        input["num_turns"] = json!(1);
        assert!(usage(&input).is_err());
        input["num_turns"] = json!(0);
        input["usage"]["total_tokens"] = json!(1);
        assert!(usage(&input).is_err());
        input["usage"]["total_tokens"] = json!(0);
        input["status"] = json!("ERROR");
        assert!(usage(&input).is_err());
    }

    #[test]
    fn credits_only_accepts_the_explicit_remaining_balance() {
        assert_eq!(
            credits(&report("credits", json!({"remaining_credits": 420.5}))),
            Some(420.5)
        );
        assert_eq!(
            credits(&report("credits", json!({"remaining_credits": 0}))),
            Some(0.0)
        );
        assert_eq!(
            credits(&report("credits", json!({"remaining_credits": -1}))),
            None
        );
        assert_eq!(credits(&report("credits", json!({"balance": 999}))), None);
        assert_eq!(
            credits(&report("usage", json!({"remaining_credits": 999}))),
            None
        );
    }
}
