// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;use serde_json::json;
    #[test] fn deepseek_auth_and_access_errors_are_distinct(){
        assert!(response_error(401).0.contains("401"));assert!(response_error(401).0.contains("重试"));assert!(!response_error(401).0.contains("重新连接"));
        assert!(!response_error(403).0.contains("Key"));assert!(response_error(403).0.contains("403"));
        assert_eq!(response_error(429).1,180);assert!(response_error(503).0.contains("503"));
        assert!(!response_error(401).0.contains("DeepSeek"));
    }
    #[test]
    #[ignore = "按需只读诊断 DeepSeek，输出状态码与响应类别，不输出密钥或响应正文"]
    fn deepseek_live_read_only_diagnostic(){
        let config=super::super::Config::load();
        for account in config.accounts.iter().filter(|a|a.provider==super::super::Provider::DeepSeek&&a.enabled){
            let slot=account.slot.as_deref().expect("缺少安全存储引用");let key=load(slot).expect("无法读取安全存储");
            let digest=ring::digest::digest(&ring::digest::SHA256,key.as_bytes());let fingerprint=digest.as_ref().iter().map(|b|format!("{b:02x}")).collect::<String>();println!("credential_integrity={}",fingerprint==slot);
            for (route,agent) in [("configured",super::super::http_agent()),("direct",ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(15)).redirects(0).build())]{
                let response=match agent.get("https://api.deepseek.com/user/balance").set("Authorization",&format!("Bearer {key}")).set("Accept","application/json").call(){Ok(r)=>r,Err(ureq::Error::Status(_,r))=>r,Err(_)=>{println!("route={route} transport_error=true");continue;}};
                let status=response.status();let json=response.header("content-type").is_some_and(|t|t.contains("application/json"));let mut raw=String::new();let _=response.into_reader().take(65536).read_to_string(&mut raw);
                let value:Value=serde_json::from_str(&raw).unwrap_or(Value::Null);let message=value.pointer("/error/message").and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
                println!("route={route} status={status} json={json} valid_balance={} auth_message={} blocked_message={}",parse(&value).is_ok(),message.contains("api key")||message.contains("authentication"),message.contains("region")||message.contains("country")||message.contains("blocked"));
            }
        }
    }
    #[test] fn deepseek_amounts_have_bounded_compact_labels(){for (total,want) in [(28.60,"¥28.6"),(999.0,"¥999"),(1280.5,"¥1.28k"),(12800.0,"¥1.28万"),(128000.0,"¥12.8万"),(9999.99,"¥9.99k"),(100000000.0,"¥1亿")] {let b=Balance{currency:"CNY".into(),total,granted:0.0,topped_up:total};assert_eq!(b.compact(),want);if total==12800.0{assert_eq!(b.full(total),"¥12,800.00");}}}
    #[test] fn deepseek_requires_valid_amounts_and_preserves_currency(){let mut v=json!({"is_available":false,"balance_infos":[{"currency":"USD","total_balance":"0.0001","granted_balance":"0","topped_up_balance":"0.0001"}]});let s=parse(&v).unwrap();let w=s.wallet.unwrap();assert!(!w.available);assert_eq!(w.primary().currency,"USD");assert_eq!(w.primary().total,0.0001);v["balance_infos"][0]["total_balance"]=json!("NaN");assert!(parse(&v).is_err());assert!(parse(&json!({"is_available":true,"balance_infos":[]})).is_err());}
}
