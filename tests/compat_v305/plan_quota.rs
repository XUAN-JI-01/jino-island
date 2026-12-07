// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test] fn glm_business_errors_are_specific_without_echoing_private_messages(){
        for provider in [PlanProvider::GlmChina,PlanProvider::GlmGlobal]{
            for (code,message,expected) in [
                (401,"token expired or incorrect synthetic-secret","密钥"),
                (1003,"synthetic-secret","已过期"),
                (1220,"synthetic-secret","权限"),
                (1309,"synthetic-secret","套餐已到期"),
                (1315,"synthetic-secret","套餐 Key"),
                (1302,"synthetic-secret","频繁"),
                (500,"用户不存在coding plan synthetic-secret","未查询到有效"),
                (5555,"synthetic-secret https://private.invalid","5555"),
            ]{
                let error=parse(provider,&json!({"success":false,"code":code,"msg":message})).unwrap_err();
                assert!(error.contains(expected),"{code}: {error}");
                assert!(!error.contains("synthetic-secret")&&!error.contains("private.invalid"));
            }
        }
    }
    #[test] fn glm_http_and_business_errors_preserve_their_meaning_and_retry_delay(){
        for (status,body,expected,delay) in [
            (429,r#"{"error":{"code":"1309","message":"synthetic-secret"}}"#,"套餐已到期",60),
            (401,r#"{"error":{"code":"1003","message":"synthetic-secret"}}"#,"已过期",0),
            (200,r#"{"success":false,"code":1302,"msg":"synthetic-secret"}"#,"频繁",180),
            (429,"<html>synthetic-secret</html>","频繁",180),
            (503,"<html>synthetic-secret</html>","503",30),
        ]{
            let count=std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));let calls=count.clone();
            let agent=ureq::AgentBuilder::new().try_proxy_from_env(false).redirects(0).middleware(move|request:ureq::Request,_:ureq::MiddlewareNext|{
                calls.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                assert_eq!(request.url(),PlanProvider::GlmChina.endpoint());assert_eq!(request.header("Authorization"),Some("synthetic-glm-key"));
                ureq::Response::new(status,"Test",body)
            }).build();
            let (error,retry)=request(&agent,PlanProvider::GlmChina,"synthetic-glm-key").unwrap_err();
            assert!(error.contains(expected),"{status}: {error}");assert_eq!(retry,delay);
            assert!(!error.contains("synthetic-secret")&&!error.contains("synthetic-glm-key"));assert_eq!(count.load(std::sync::atomic::Ordering::Relaxed),1);
        }
    }
    #[test] fn glm_pr46_response_keeps_plan_periods_and_rejects_failed_payloads(){
        let v=json!({"code":200,"success":true,"data":{"level":"lite","limits":[
            {"type":"CREDIT_LIMIT","unit":3,"number":5,"percentage":46,"nextResetTime":1793892721234i64},
            {"type":"CREDIT_LIMIT","unit":6,"number":1,"percentage":10,"nextResetTime":1794366124964i64}]}});
        let s=parse(PlanProvider::GlmChina,&v).unwrap();assert_eq!(s.plan,"lite");assert_eq!(s.windows.len(),2);
        assert_eq!(s.windows[0].remaining,54.0);assert_eq!(s.windows[0].reset,Some(1793892721));assert_eq!(s.windows[1].remaining,90.0);
        let mut rejected=v.clone();rejected["success"]=json!(false);assert!(parse(PlanProvider::GlmChina,&rejected).is_err());
        rejected=v;rejected["error"]=json!({"code":"1003","message":"synthetic-secret"});assert!(parse(PlanProvider::GlmChina,&rejected).is_err());
    }
    #[test] fn opencode_percentage_and_iso_reset() {
        let s = parse(PlanProvider::OpenCodeGo, &json!({"usage":{"rolling":{"percent":25,"resetsAt":"2030-01-01T00:00:00Z"},"weekly":{"percent":100},"monthly":{"percent":0}}})).unwrap();
        assert_eq!(s.windows.len(),3); assert_eq!(s.windows[0].remaining,75.0); assert_eq!(s.windows[0].reset,Some(1893456000)); assert_eq!(s.windows[1].remaining,0.0);
    }
    #[test] fn absent_invalid_or_error_data_never_becomes_zero() {
        for provider in [PlanProvider::OpenCodeGo, PlanProvider::MiniMaxChina, PlanProvider::GlmGlobal] {
            for v in [json!({}),json!({"error":{"message":"SECRET"}}),json!({"usage":{"rolling":{"percent":"NaN"}}})] { assert!(parse(provider,&v).is_err()); }
        }
        assert!(parse(PlanProvider::OpenCodeGo,&json!({"usage":{"rolling":{"percent":101}}})).is_err());
    }
    #[test] fn minimax_legacy_remaining_and_epoch_milliseconds() {
        let s = parse(PlanProvider::MiniMaxChina,&json!({"base_resp":{"status_code":0},"model_remains":[{"model_name":"MiniMax-M*","current_interval_total_count":100,"current_interval_usage_count":75,"start_time":1900000000000i64,"end_time":1900018000000i64}]})).unwrap();
        assert_eq!(s.windows[0].remaining,75.0); assert_eq!(s.windows[0].seconds,Some(18000)); assert_eq!(s.windows[0].reset,Some(1900018000));
    }
    #[test] fn minimax_prefers_explicit_percent_and_general_pool() {
        let s = parse(PlanProvider::MiniMaxGlobal,&json!({"model_remains":[{"model_name":"MiniMax-M*","current_interval_total_count":100,"current_interval_usage_count":90},{"model_name":"general","current_interval_total_count":0,"current_interval_usage_count":0,"current_interval_remaining_percent":40,"current_weekly_remaining_percent":80,"weekly_boost_permille":1500}]})).unwrap();
        assert_eq!(s.windows[0].remaining,40.0); assert_eq!(s.windows[1].remaining,120.0);
    }
    #[test] fn minimax_unknown_unlimited_and_zero_total_not_finite_quota() {
        for row in [json!({"model_name":"general","current_interval_total_count":0,"current_interval_usage_count":0}),json!({"model_name":"general","current_interval_status":3,"current_interval_remaining_percent":100}),json!({"model_name":"video","current_interval_remaining_percent":100})] {
            assert!(parse(PlanProvider::MiniMaxChina,&json!({"model_remains":[row]})).is_err());
        }
    }
    #[test] fn glm_used_percentage_windows_and_tools_are_separate() {
        let s = parse(PlanProvider::GlmChina,&json!({"success":true,"code":200,"data":{"limits":[{"type":"TOKENS_LIMIT","unit":3,"number":5,"percentage":20,"nextResetTime":1900000000000i64},{"type":"CREDIT_LIMIT","unit":6,"number":1,"percentage":75},{"type":"TIME_LIMIT","unit":5,"number":1,"percentage":50},{"type":"FUTURE_LIMIT","percentage":0}]}})).unwrap();
        assert_eq!(s.windows.len(),2); assert_eq!(s.extra.len(),1); assert_eq!(s.windows[0].remaining,80.0); assert_eq!(s.windows[0].reset,Some(1900000000)); assert_eq!(s.windows[0].seconds,Some(18000)); assert_eq!(s.windows[1].remaining,25.0);
        assert!(parse(PlanProvider::GlmChina,&json!({"data":{"limits":[{"type":"TOKENS_LIMIT"}]}})).is_err());
    }
    #[test] fn opencode_unknown_rolling_cadence_preserves_primary_order() {
        let s = parse(PlanProvider::OpenCodeGo, &json!({"usage":{"rolling":{"percent":10},"weekly":{"percent":20},"monthly":{"percent":30}}})).unwrap();
        assert_eq!(s.rings().iter().map(|w| w.label.as_str()).collect::<Vec<_>>(), vec!["滚动", "本周"]);
        assert!(s.windows.iter().all(|w| w.seconds.is_none()));
    }
    #[test] fn glm_tools_only_cannot_connect_as_blank_coding_account() {
        assert!(parse(PlanProvider::GlmGlobal, &json!({"data":{"limits":[{"type":"TIME_LIMIT","percentage":10}]}})).is_err());
    }
    #[test] fn authorization_regions_and_errors_are_fixed() {
        assert_eq!(PlanProvider::GlmChina.authorization("synthetic"),"synthetic");
        assert_eq!(PlanProvider::OpenCodeGo.authorization("synthetic"),"Bearer synthetic");
        assert!(PlanProvider::MiniMaxChina.endpoint().starts_with("https://api.minimax.cn/"));
        assert!(PlanProvider::MiniMaxGlobal.endpoint().starts_with("https://api.minimax.io/"));
        assert_eq!(status_error(302).1,0); assert_eq!(status_error(429).1,180);
        assert!(!parse(PlanProvider::MiniMaxChina,&json!({"base_resp":{"status_code":1004,"status_msg":"SECRET"}})).unwrap_err().contains("SECRET"));
    }
}
