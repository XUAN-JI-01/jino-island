// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests {
    use super::*;use serde_json::json;
    #[test]
    fn cc_switch_general_balance_is_detected_with_an_api_key(){
        let (_,snapshot)=detect_with(|path,_|if path=="/user/balance"{Ok(json!({"is_active":true,"balance":1.1}))}else{Err(unsupported())},||false,AUTO_TIMEOUT).unwrap();
        assert_eq!(snapshot.relay.unwrap().compact(),"1.1 USD");
    }
    #[test]
    fn cc_switch_sub2api_uses_reported_remaining_without_requiring_mode(){
        let snapshot=parse_sub2api(&json!({"isValid":true,"remaining":8,"unit":"USD","quota":{"limit":10,"used":2}})).unwrap();
        assert_eq!(snapshot.relay.unwrap().compact(),"8 USD");
    }
    #[test]
    fn new_api_user_balance_preserves_zero_negative_and_missing_values(){
        for remaining in [0,-87919,550000]{
            let value=json!({"success":true,"data":{"quota":remaining,"used_quota":86089298}});
            let snapshot=parse_new_api_user(&value,&Value::Null).unwrap();assert!(snapshot.windows.is_empty());
            let q=snapshot.relay.unwrap();let amount=q.primary().unwrap();
            assert!(matches!(amount.scope,Scope::Account));assert_eq!(amount.remaining,Some(remaining as f64));
            assert_eq!(amount.used,Some(86089298.0));assert_eq!(amount.unit,"站点配额");
        }
        for value in [json!({"success":false,"message":"sensitive-token"}),json!({"success":true,"data":{"used_quota":0}}),json!({"success":true,"data":{"quota":0}}),json!({"success":true,"data":{"quota":"1.1","used_quota":0}}),json!({"success":true,"data":{"quota":1,"used_quota":-1}})]{
            let error=parse_new_api_user(&value,&Value::Null).unwrap_err();assert!(!error.contains("sensitive-token"));
        }
    }
    #[test]
    fn new_api_user_money_uses_site_units_and_exchange_rates(){
        let value=json!({"success":true,"data":{"quota":550000,"used_quota":1000000}});
        for (settings,want) in [
            (json!({"quota_per_unit":500000,"quota_display_type":"USD"}),"1.1 USD"),
            (json!({"quota_per_unit":1000000,"quota_display_type":"USD"}),"0.55 USD"),
            (json!({"quota_per_unit":500000,"quota_display_type":"CNY","usd_exchange_rate":7}),"7.7 CNY"),
            (json!({"quota_per_unit":500000,"quota_display_type":"CUSTOM","custom_currency_exchange_rate":2,"custom_currency_symbol":"积分"}),"2.2 积分"),
            (json!({"quota_per_unit":500000,"display_in_currency":true}),"1.1 USD"),
            (json!({"quota_per_unit":500000,"display_in_currency":false}),"550000 站点配额"),
            (json!({"quota_per_unit":0,"quota_display_type":"USD"}),"550000 站点配额"),
            (json!({"quota_per_unit":500000,"quota_display_type":"CNY"}),"550000 站点配额"),
            (json!({"quota_per_unit":500000,"quota_display_type":"UNKNOWN"}),"550000 站点配额"),
        ]{
            let snapshot=parse_new_api_user(&value,&json!({"success":true,"data":settings})).unwrap();assert_eq!(snapshot.relay.unwrap().compact(),want);
        }
        let status=json!({"success":true,"data":{"quota_per_unit":500000,"quota_display_type":"USD"}});
        let tiny=parse_new_api_user(&json!({"success":true,"data":{"quota":1,"used_quota":0}}),&status).unwrap();
        assert_eq!(tiny.relay.unwrap().primary().unwrap().remaining,Some(0.000002));
        assert_eq!(parse_new_api_user(&value,&json!({"success":false,"data":status["data"]})).unwrap().relay.unwrap().compact(),"550000 站点配额");
    }
    #[test]
    fn new_api_user_errors_never_probe_token_routes_or_expose_credentials(){
        for status in [401,403,302,429,500,200]{
            let calls=std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));let count=calls.clone();
            let agent=ureq::AgentBuilder::new().redirects(0).middleware(move|request:ureq::Request,_:ureq::MiddlewareNext|{
                assert!(request.url().ends_with("/api/user/self"));count.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
                ureq::Response::new(status,"Error",r#"{"success":false,"message":"sensitive-body"}"#)
            }).build();
            let error=request_new_api_user(&agent,"https://relay.example/prefix","synthetic-user-token","42",||false).unwrap_err().0;
            assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed),1);assert!(!error.contains("sensitive-body")&&!error.contains("synthetic-user-token"));
            if status==401{assert!(error.contains("用户 ID"));}
        }
    }
    #[test]
    fn new_api_user_status_failure_keeps_raw_account_balance(){
        let agent=ureq::AgentBuilder::new().middleware(|request:ureq::Request,_:ureq::MiddlewareNext|{
            if request.url().ends_with("/api/user/self"){ureq::Response::new(200,"OK",r#"{"success":true,"data":{"quota":550000,"used_quota":1000000}}"#)}else{ureq::Response::new(404,"Not Found","")}
        }).build();
        assert_eq!(request_new_api_user(&agent,"https://relay.example","synthetic","42",||false).unwrap().relay.unwrap().compact(),"550000 站点配额");
    }
    #[test]
    fn new_api_user_rejects_bad_inputs_mismatched_identity_and_cancellation(){
        let agent=ureq::AgentBuilder::new().middleware(|_:ureq::Request,_:ureq::MiddlewareNext|panic!("无效输入不应发送请求")).build();
        for (base,token,id) in [("http://relay.example","synthetic","42"),("https://relay.example","bad\nkey","42"),("https://relay.example","","42"),("https://relay.example","synthetic","0"),("https://relay.example","synthetic","invalid")]{assert!(request_new_api_user(&agent,base,token,id,||false).is_err());}
        assert!(request_new_api_user(&agent,"https://relay.example","synthetic","42",||true).is_err());
        let agent=ureq::AgentBuilder::new().middleware(|request:ureq::Request,_:ureq::MiddlewareNext|{
            assert!(request.url().ends_with("/api/user/self"));ureq::Response::new(200,"OK",r#"{"success":true,"data":{"id":43,"quota":1,"used_quota":0}}"#)
        }).build();
        assert!(request_new_api_user(&agent,"https://relay.example","synthetic","42",||false).unwrap_err().0.contains("不一致"));
    }
    fn serve_once(response:Vec<u8>,delay:std::time::Duration)->(String,std::thread::JoinHandle<String>){
        use std::{io::{Read,Write},net::TcpListener};
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();let url=format!("http://{}/api/usage/token/",listener.local_addr().unwrap());
        let worker=std::thread::spawn(move||{
            let (mut stream,_)=listener.accept().unwrap();stream.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
            let mut request=Vec::new();let mut byte=[0u8;1];
            while request.len()<8192 && !request.ends_with(b"\r\n\r\n"){stream.read_exact(&mut byte).unwrap();request.push(byte[0]);}
            std::thread::sleep(delay);let _=stream.write_all(&response);String::from_utf8(request).unwrap()
        });(url,worker)
    }
    #[test]
    fn http_errors_and_redirects_keep_credentials_out_of_messages(){
        let agent=ureq::AgentBuilder::new().try_proxy_from_env(false).redirects(0).timeout(std::time::Duration::from_secs(2)).build();
        for status in [401,403,429,302,500]{
            let body=r#"{"message":"sk-sensitive-response"}"#;
            let response=format!("HTTP/1.1 {status} Error\r\nContent-Length: {}\r\nLocation: https://must-not-connect.invalid\r\nConnection: close\r\n\r\n{body}",body.len()).into_bytes();
            let (url,worker)=serve_once(response,std::time::Duration::ZERO);
            let (error,wait)=get(&agent,&url,"synthetic-wire-key").unwrap_err();let request=worker.join().unwrap();
            assert!(request.starts_with("GET /api/usage/token/ HTTP/1.1\r\n"));
            assert!(request.to_ascii_lowercase().contains("authorization: bearer synthetic-wire-key\r\n"));
            assert!(!error.contains("sk-sensitive")&&!error.contains("synthetic-wire"));
            if status==429{assert_eq!(wait,180);}if status==302{assert!(error.contains("重定向"));}
        }
    }
    #[test]
    fn oversized_and_slow_responses_are_bounded(){
        let agent=ureq::AgentBuilder::new().try_proxy_from_env(false).redirects(0).timeout(std::time::Duration::from_millis(150)).build();
        let mut response=format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",1024*1024+1).into_bytes();response.resize(response.len()+1024*1024+1,b' ');
        let (url,worker)=serve_once(response,std::time::Duration::ZERO);let error=get(&agent,&url,"synthetic").unwrap_err().0;worker.join().unwrap();assert!(error.contains("过大"));
        let (url,worker)=serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}".to_vec(),std::time::Duration::from_millis(350));
        assert!(get(&agent,&url,"synthetic").is_err());worker.join().unwrap();
    }
    #[test] fn cancelled_validation_makes_no_request(){
        let agent=ureq::AgentBuilder::new().redirects(0).build();
        assert_eq!(request_cancellable(&agent,Kind::OneApi,"https://must-not-resolve.invalid","synthetic",||true).unwrap_err().0,"已取消连接");
    }
    #[test] fn persisted_prefix_is_not_normalized_again(){
        let base=normalize_base_url("https://relay.example/v1/v1").unwrap();assert_eq!(base,"https://relay.example/v1/v1");
        assert_eq!(validate_base_url(&base).unwrap(),base);
    }
    #[test] fn compact_names_the_exhausted_limiting_window(){
        let q=Quota{source:"Sub2API".into(),expires_at:None,amounts:vec![amount("每日","USD",Some(10.0),Some(10.0),Some(0.0),false,Scope::Subscription),amount("每周","USD",Some(0.0),Some(20.0),Some(20.0),false,Scope::Subscription)]};
        assert_eq!(q.compact(),"每周剩余 0%");
    }
    #[test] fn bases_are_https_and_never_contain_credentials_or_parameters(){
        for bad in ["http://example.com","http://localhost:8080","https://u:p@example.com","https://example.com?key=secret","https://example.com/#secret","file:///tmp/a","https://example.com\\evil","https://exa mple.com"] {assert!(normalize_base_url(bad).is_err(),"{bad}");}
        assert_eq!(normalize_base_url(" https://relay.example/prefix/v1/ ").unwrap(),"https://relay.example/prefix/v1");
        assert_eq!(normalize_base_url("https://relay.example/").unwrap(),"https://relay.example");
    }
    fn new_fixture()->Value {json!({"code":true,"data":{"object":"token_usage","total_granted":500000,"total_available":250000,"total_used":250000,"unlimited_quota":false,"expires_at":1900000000}})}
    fn unsupported()->ProbeError{ProbeError::Unsupported(response_error(404))}
    #[test]
    fn auto_prefers_key_quota_and_keeps_account_quota_separate(){
        let mut paths=vec![];let mut value=new_fixture();value["data"]["user_quota"]=json!({"total_available":12,"total_used":8});
        let (kind,snapshot)=detect_with(|path,timeout|{assert!(timeout<=PROBE_TIMEOUT);paths.push(path.to_owned());Ok(value.clone())},||false,AUTO_TIMEOUT).unwrap();
        assert_eq!(kind,Kind::NewApi);assert_eq!(paths,["/user/balance","/api/usage/token/"]);
        let q=snapshot.relay.unwrap();assert_eq!(q.amounts[0].label,"令牌额度");assert_eq!(q.amounts[0].remaining,Some(250000.0));
        assert_eq!(q.amounts[1].label,"账户额度");assert_eq!(q.amounts[1].remaining,Some(12.0));assert!(q.amounts.iter().all(|a|a.unit=="站点配额"));
    }
    #[test]
    fn auto_falls_back_to_sub2api_before_compatible_billing(){
        let mut paths=vec![];
        let (kind,snapshot)=detect_with(|path,_|{paths.push(path.to_owned());if path=="/v1/usage"{Ok(json!({"isValid":true,"mode":"unrestricted","unit":"USD","balance":7}))}else{Err(unsupported())}},||false,AUTO_TIMEOUT).unwrap();
        assert_eq!(kind,Kind::Sub2Api);assert_eq!(paths,["/user/balance","/api/usage/token/","/v1/usage"]);
        let q=snapshot.relay.unwrap();assert_eq!(q.amounts[0].label,"账户余额");assert_eq!(q.compact(),"7 USD");assert!(snapshot.windows.is_empty());
    }
    #[test]
    fn auto_billing_uses_at_most_five_requests_and_does_not_invent_scope_or_currency(){
        let mut paths=vec![];
        let (kind,snapshot)=detect_with(|path,_|{paths.push(path.to_owned());match path{
            "/dashboard/billing/subscription"=>Ok(json!({"object":"billing_subscription","hard_limit_usd":100})),
            "/dashboard/billing/usage"=>Ok(json!({"object":"list","total_usage":2500})),_=>Err(unsupported()),
        }},||false,AUTO_TIMEOUT).unwrap();
        assert_eq!(kind,Kind::OneApi);assert_eq!(paths.len(),MAX_PROBE_REQUESTS);
        let q=snapshot.relay.unwrap();assert_eq!(q.source,"兼容计费接口");assert_eq!(q.amounts[0].remaining,Some(75.0));assert_eq!(q.amounts[0].unit,"站点单位");
        assert!(q.full().contains("余额暂不可查询"));assert!(!q.full().contains("USD")&&!q.full().contains('$'));
    }
    #[test]
    fn auto_stops_on_broken_recognized_quota_instead_of_accepting_a_different_balance(){
        for value in [json!({"code":true,"data":{"object":"token_usage"}}),json!({"code":false,"message":"sk-sensitive"}),json!({"success":false}),json!({"error":{"message":"sk-sensitive"}})] {
            let mut calls=0;let error=detect_with(|_,_|{calls+=1;Ok(value.clone())},||false,AUTO_TIMEOUT).unwrap_err().0;
            assert_eq!(calls,if value["data"]["object"]=="token_usage"{2}else{1});assert!(!error.contains("sk-sensitive"));
        }
    }
    #[test]
    fn auto_does_not_accept_conflicting_currency_or_missing_billing_usage(){
        let mut value=new_fixture();value["data"]["unit"]=json!("USD");
        assert!(detect_with(|_,_|Ok(value.clone()),||false,AUTO_TIMEOUT).unwrap_err().0.contains("单位"));
        for value in [json!({"isValid":true,"mode":"quota_limited","quota":{"unit":"CNY","limit":10,"used":1,"remaining":9}}),json!({"isValid":true,"mode":"quota_limited","rate_limits":[{"window":"1d","unit":"requests","limit":10,"used":1,"remaining":9}]})] {
            let mut calls=0;let error=detect_with(|path,_|{calls+=1;if path=="/v1/usage"{Ok(value.clone())}else{Err(unsupported())}},||false,AUTO_TIMEOUT).unwrap_err().0;
            assert!(error.contains("单位"));assert_eq!(calls,3);
        }
        let error=detect_with(|path,_|if path.ends_with("subscription"){Ok(json!({"object":"billing_subscription","hard_limit_usd":10}))}else{Err(unsupported())},||false,AUTO_TIMEOUT).unwrap_err().0;
        assert!(error.contains("不完整"));
    }
    #[test]
    fn auto_unknown_shapes_never_become_zero_balances(){
        let mut calls=0;let error=detect_with(|_,_|{calls+=1;Ok(json!({"unrecognized":0}))},||false,AUTO_TIMEOUT).unwrap_err().0;
        assert_eq!(calls,4);assert!(error.contains("高级设置"));
        let mut value=new_fixture();value["data"]["unlimited_quota"]=json!(true);
        let (_,snapshot)=detect_with(|_,_|Ok(value.clone()),||false,AUTO_TIMEOUT).unwrap();assert_eq!(snapshot.relay.unwrap().amounts[0].remaining,None);
    }
    #[test]
    fn auto_budget_and_cancellation_stop_further_requests_and_reject_late_success(){
        let mut calls=0;assert!(detect_with(|_,_|{calls+=1;Ok(new_fixture())},||true,AUTO_TIMEOUT).is_err());assert_eq!(calls,0);
        let error=detect_with(|_,_|{calls+=1;Ok(new_fixture())},||false,Duration::ZERO).unwrap_err().0;assert!(error.contains("超时"));assert_eq!(calls,0);
        let cancelled=std::cell::Cell::new(false);
        assert!(detect_with(|_,_|{calls+=1;cancelled.set(true);Err(unsupported())},||cancelled.get(),AUTO_TIMEOUT).is_err());assert_eq!(calls,1);
        let error=detect_with(|_,timeout|{assert!(timeout<=Duration::from_millis(20));std::thread::sleep(Duration::from_millis(40));Ok(new_fixture())},||false,Duration::from_millis(20)).unwrap_err().0;assert!(error.contains("超时"));
    }
    #[test]
    fn auto_http_auth_rate_limit_redirect_and_server_errors_do_not_probe_other_routes(){
        let agent=ureq::AgentBuilder::new().try_proxy_from_env(false).redirects(0).timeout(Duration::from_secs(2)).build();
        for status in [401,403,429,302,500]{
            let body=r#"{"message":"sk-sensitive-response"}"#;
            let response=format!("HTTP/1.1 {status} Error\r\nContent-Length: {}\r\nLocation: https://must-not-connect.invalid\r\nConnection: close\r\n\r\n{body}",body.len()).into_bytes();
            let (url,worker)=serve_once(response,Duration::ZERO);let mut calls=0;
            let (error,_)=detect_with(|_,timeout|{calls+=1;query(&agent,&url,"synthetic-auto-key",Some(timeout))},||false,AUTO_TIMEOUT).unwrap_err();
            let request=worker.join().unwrap();assert!(request.contains("Bearer synthetic-auto-key"));assert_eq!(calls,1);assert!(!error.contains("sensitive")&&!error.contains("synthetic-auto"));
        }
    }
    #[test]
    fn auto_rejects_bad_addresses_and_keys_before_any_network_request(){
        let agent=ureq::AgentBuilder::new().redirects(0).build();
        for base in ["http://must-not-resolve.invalid","https://u:p@must-not-resolve.invalid","https://must-not-resolve.invalid?key=secret"]{assert!(detect_cancellable(|_|agent.clone(),base,"synthetic",||false).is_err());}
        for key in ["","bad\nkey"]{assert!(detect_cancellable(|_|agent.clone(),"https://must-not-resolve.invalid/prefix",key,||false).is_err());}
    }
    #[test]
    fn auto_http_flow_preserves_origin_prefix_and_bearer_with_bounded_clients(){
        let calls=std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));let history=calls.clone();
        let (kind,snapshot)=detect_cancellable(move|timeout|{
            assert!(!timeout.is_zero()&&timeout<=PROBE_TIMEOUT);let history=history.clone();
            ureq::AgentBuilder::new().redirects(0).timeout_connect(timeout).middleware(move|request:ureq::Request,_:ureq::MiddlewareNext|{
                assert_eq!(request.header("Authorization"),Some("Bearer synthetic-prefix-key"));
                history.lock().unwrap().push(request.url().to_owned());
                let body=if request.url().ends_with("/v1/usage"){r#"{"isValid":true,"mode":"unrestricted","unit":"USD","balance":7}"#}else{"<!doctype html>"};
                ureq::Response::new(200,"OK",body)
            }).build()
        },"https://relay.example/tenant/v1","synthetic-prefix-key",||false).unwrap();
        assert_eq!(kind,Kind::Sub2Api);assert_eq!(snapshot.relay.unwrap().compact(),"7 USD");
        assert_eq!(*calls.lock().unwrap(),["https://relay.example/tenant/v1/user/balance","https://relay.example/tenant/v1/api/usage/token/","https://relay.example/tenant/v1/usage"]);
    }
    #[test] fn new_api_preserves_units_and_expiry_is_not_reset(){
        let s=parse_new_api(&new_fixture()).unwrap();assert_eq!(s.windows[0].remaining,50.0);assert_eq!(s.windows[0].reset,None);
        let q=s.relay.unwrap();assert_eq!(q.amounts[0].unit,"站点配额");assert!(!q.full().contains('$'));assert_eq!(q.expires_at,Some(1900000000));
    }
    #[test] fn missing_zero_and_unlimited_are_distinct(){
        let mut v=new_fixture();v["data"]["total_available"]=Value::Null;assert!(parse_new_api(&v).is_err());
        v["data"]["total_available"]=json!(0);assert_eq!(parse_new_api(&v).unwrap().windows[0].remaining,0.0);
        v["data"]["unlimited_quota"]=json!(true);let s=parse_new_api(&v).unwrap();assert!(s.windows.is_empty());let q=s.relay.unwrap();assert!(q.amounts[0].unlimited);assert_eq!(q.amounts[0].remaining,None);
        v["code"]=json!(false);assert!(parse_new_api(&v).is_err());
    }
    #[test] fn one_api_has_configurable_units_and_cent_scaled_usage(){
        let sub=json!({"object":"billing_subscription","hard_limit_usd":100});let usage=json!({"object":"list","total_usage":2500});
        let s=parse_one_api(&sub,&usage).unwrap();assert_eq!(s.windows[0].remaining,75.0);let q=s.relay.unwrap();assert_eq!(q.amounts[0].remaining,Some(75.0));assert_eq!(q.amounts[0].unit,"站点单位");
        let mut sentinel=sub.clone();sentinel["hard_limit_usd"]=json!(100000000);let s=parse_one_api(&sentinel,&usage).unwrap();assert!(s.windows.is_empty());assert_eq!(s.relay.unwrap().amounts[0].remaining,None);
        assert!(parse_one_api(&sub,&json!({"object":"list"})).is_err());assert!(parse_one_api(&json!({"error":{"message":"secret"}}),&usage).is_err());
    }
    #[test] fn sub2api_wallet_does_not_become_a_percentage(){
        let s=parse_sub2api(&json!({"mode":"unrestricted","isValid":true,"unit":"USD","balance":0,"remaining":0})).unwrap();assert!(s.windows.is_empty());assert_eq!(s.relay.unwrap().compact(),"0 USD");
        assert!(parse_sub2api(&json!({"mode":"unrestricted","isValid":true,"unit":"USD"})).is_err());
    }
    #[test] fn sub2api_retains_all_key_windows_and_explicit_reset(){
        let s=parse_sub2api(&json!({"mode":"quota_limited","isValid":true,"quota":{"limit":10,"used":2,"remaining":8,"unit":"USD"},"rate_limits":[{"window":"5h","limit":5,"used":1,"remaining":4,"reset_at":"2030-01-01T00:00:00Z"},{"window":"1d","limit":20,"used":0,"remaining":20}]})).unwrap();
        assert_eq!(s.windows.len(),3);assert_eq!(s.windows[1].remaining,80.0);assert!(s.windows[1].reset.is_some());assert_eq!(s.windows[2].reset,None);
        assert!(parse_sub2api(&json!({"mode":"quota_limited","isValid":true,"quota":{"limit":10,"used":2,"unit":"USD"}})).is_err());
    }
    #[test] fn duplicate_sub2api_periods_are_rejected(){
        let row=json!({"window":"5h","limit":5,"used":1,"remaining":4});
        assert!(parse_sub2api(&json!({"mode":"quota_limited","isValid":true,"rate_limits":[row.clone(),row]})).is_err());
    }
    #[test] fn sub2api_subscription_missing_and_unlimited_do_not_become_zero(){
        let s=parse_sub2api(&json!({"mode":"unrestricted","isValid":true,"unit":"USD","remaining":3,"subscription":{"daily_limit_usd":10,"daily_usage_usd":7,"weekly_limit_usd":null}})).unwrap();assert_eq!(s.windows.len(),1);assert_eq!(s.windows[0].remaining,30.0);
        let s=parse_sub2api(&json!({"mode":"unrestricted","isValid":true,"unit":"USD","remaining":-1,"subscription":{"daily_limit_usd":null}})).unwrap();assert!(s.relay.unwrap().amounts[0].unlimited);
        assert!(parse_sub2api(&json!({"mode":"unrestricted","isValid":true,"unit":"USD","remaining":0,"subscription":{}})).is_err());
    }
    #[test] fn finite_zero_limit_is_not_unlimited(){
        let s=parse_one_api(&json!({"object":"billing_subscription","hard_limit_usd":0}),&json!({"object":"list","total_usage":0})).unwrap();
        assert!(s.windows.is_empty());let q=s.relay.unwrap();assert_eq!(q.amounts[0].remaining,Some(0.0));assert!(!q.amounts[0].unlimited);
        let mut v=new_fixture();v["data"]["total_granted"]=json!(0);v["data"]["total_available"]=json!(0);v["data"]["total_used"]=json!(0);
        let s=parse_new_api(&v).unwrap();assert!(s.windows.is_empty());assert!(!s.relay.unwrap().amounts[0].unlimited);
    }
    #[test] fn tiny_positive_amounts_are_not_displayed_as_zero(){assert_ne!(number(0.000001),"0");assert_eq!(number(0.0),"0");}
    #[test] fn quota_cache_roundtrip_preserves_unknown_and_unlimited(){
        let mut v=new_fixture();v["data"]["unlimited_quota"]=json!(true);
        let q=parse_new_api(&v).unwrap().relay.unwrap();let raw=serde_json::to_string(&q).unwrap();
        let restored:Quota=serde_json::from_str(&raw).unwrap();assert_eq!(restored.amounts[0].remaining,None);assert!(restored.amounts[0].unlimited);assert_eq!(restored.compact(),"余额暂不可查询");
    }
    #[test] fn balance_display_does_not_substitute_key_budgets_for_wallets(){
        for value in [false,true]{
            let mut v=new_fixture();v["data"]["unlimited_quota"]=json!(value);
            let q=parse_new_api(&v).unwrap().relay.unwrap();
            assert_eq!(q.compact(),"余额暂不可查询");
            assert!(!q.full().contains("令牌额度")&&!q.full().contains("不限额"));
        }
        let q=parse_sub2api(&json!({"mode":"quota_limited","isValid":true,"quota":{"limit":10,"used":2,"remaining":8,"unit":"USD"},"rate_limits":[{"window":"7d","limit":20,"used":20,"remaining":0}]})).unwrap().relay.unwrap();
        assert_eq!(q.compact(),"余额暂不可查询");assert!(!q.full().contains("API Key 总额度"));
        let q=parse_one_api(&json!({"object":"billing_subscription","hard_limit_usd":100}),&json!({"object":"list","total_usage":2500})).unwrap().relay.unwrap();
        assert_eq!(q.compact(),"余额暂不可查询");
    }
    #[test] fn balance_display_prefers_account_data_and_keeps_zero_balances(){
        for remaining in [0,500000]{
            let mut v=new_fixture();v["data"]["total_available"]=json!(1);v["data"]["user_quota"]=json!({"total_available":remaining,"total_used":8});
            let q=parse_new_api(&v).unwrap().relay.unwrap();
            assert_eq!(q.compact(),format!("{remaining} 站点配额"));
            assert!(q.full().contains("账户额度"));assert!(!q.full().contains("令牌额度"));
        }
    }
    #[test] fn balance_display_subscription_uses_remaining_percentages(){
        let q=parse_sub2api(&json!({"mode":"unrestricted","isValid":true,"unit":"USD","remaining":3,"subscription":{"daily_limit_usd":10,"daily_usage_usd":7,"weekly_limit_usd":100,"weekly_usage_usd":60}})).unwrap().relay.unwrap();
        assert_eq!(q.compact(),"每日剩余 30%");assert!(q.full().contains("剩余 30%"));
        let q=parse_sub2api(&json!({"mode":"unrestricted","isValid":true,"unit":"USD","remaining":-1,"subscription":{"daily_limit_usd":null}})).unwrap().relay.unwrap();
        assert_eq!(q.compact(),"额度暂不可查询");assert!(!q.full().contains("不限额"));
    }
    #[test] fn balance_display_legacy_cache_does_not_restore_key_limits(){
        let q:Quota=serde_json::from_value(json!({"source":"Sub2API","amounts":[{"label":"每日","unit":"USD","remaining":20,"limit":100,"used":80,"unlimited":false}],"expires_at":null})).unwrap();
        assert_eq!(q.compact(),"余额暂不可查询");assert!(!q.full().contains("20"));
    }
    #[test] fn untrusted_errors_and_nonfinite_numbers_are_not_exposed(){
        let v=json!({"code":false,"message":"sk-secret https://private.example"});let error=parse_new_api(&v).unwrap_err();assert!(!error.contains("secret"));assert!(!error.contains("private"));
        let mut v=new_fixture();v["data"]["total_used"]=json!("NaN");assert!(parse_new_api(&v).is_err());
        assert_eq!(response_error(429).1,180);assert!(response_error(302).0.contains("重定向"));
    }
}
