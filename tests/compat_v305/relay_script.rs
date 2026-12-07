// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)]
mod tests{
    use super::*;use serde_json::json;
    #[test]fn cc_switch_scripts_reuse_placeholders_extractors_and_multiple_plans(){
        let credential=Credential{script:DEFAULT_SCRIPT.replace("return { remaining: response.balance, unit: \"USD\" };","return [{planName:'套餐一',remaining:response.balance,unit:'USD'},{planName:'套餐二',used:2,total:10,unit:'USD'}];"),api_key:"synthetic-key".into(),access_token:String::new(),user_id:String::new()};
        let agent=ureq::AgentBuilder::new().middleware(|r:ureq::Request,_:ureq::MiddlewareNext|{
            assert_eq!(r.url(),"https://relay.example/tenant/user/balance");assert_eq!(r.header("Authorization"),Some("Bearer synthetic-key"));ureq::Response::new(200,"OK",r#"{"balance":1.1}"#)
        }).build();
        let snapshot=request(&agent,"https://relay.example/tenant",&credential,||false).unwrap();let q=snapshot.relay.unwrap();
        assert_eq!(q.compact(),"1.1 USD");assert_eq!(q.amounts.len(),2);assert_eq!(q.amounts[1].remaining,Some(8.0));assert!(q.full().contains("套餐二"));
    }
    #[test]
    fn loopback_http_uses_direct_connections_and_keeps_the_request_on_its_origin(){
        use std::{io::{BufRead,BufReader,Write},net::TcpListener,thread};
        let observer=TcpListener::bind("127.0.0.1:0").unwrap();
        observer.set_nonblocking(true).unwrap();
        let other=format!("http://{}",observer.local_addr().unwrap());
        let agent=ureq::AgentBuilder::new().proxy(ureq::Proxy::new(&other).unwrap()).timeout(Duration::from_secs(2)).build();
        let c=Credential{script:DEFAULT_SCRIPT.replace("return { remaining: response.balance, unit: \"USD\" };","return response.plans;"),api_key:"test-only".into(),access_token:String::new(),user_id:String::new()};
        for (bind,host) in [("127.0.0.1:0","127.0.0.1"),("127.0.0.1:0","localhost"),("[::1]:0","[::1]"),("[::1]:0","localhost")] {
            let server=TcpListener::bind(bind).unwrap();
            let port=server.local_addr().unwrap().port();
            let base=format!("http://{host}:{port}/gateway");
            let redirect=format!("HTTP/1.1 302 Found\r\nLocation: {other}/other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            let worker=thread::spawn(move||{
                let body=r#"{"plans":[{"planName":"甲","remaining":1},{"planName":"乙","remaining":2}]}"#;
                let ok=format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
                for reply in [ok,redirect] {
                    let (mut stream,_)=server.accept().unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                    let mut headers=BufReader::new(&stream).lines().map(Result::unwrap);
                    assert_eq!(headers.next().unwrap(),"GET /gateway/user/balance HTTP/1.1");
                    let headers:Vec<_>=headers.take_while(|s|!s.is_empty()).collect();
                    assert!(headers.iter().any(|s|s.eq_ignore_ascii_case("Authorization: Bearer test-only")));
                    stream.write_all(reply.as_bytes()).unwrap();
                }
            });
            let quota=request(&agent,&base,&c,||false).unwrap().relay.unwrap();
            assert_eq!(quota.amounts.len(),2);
            assert_eq!(quota.amounts[1].remaining,Some(2.0));
            assert!(request(&agent,&base,&c,||false).is_err());
            worker.join().unwrap();
            for target in [other.clone(),format!("https://{host}:{port}"),format!("http://other.invalid:{port}")] {
                let mut changed=c.clone();
                changed.script=changed.script.replace("{{baseUrl}}",&target);
                let error=request(&agent,&base,&changed,||false).unwrap_err();
                assert!(error.0.contains("所填站点"));
            }
        }
        assert_eq!(observer.accept().unwrap_err().kind(),std::io::ErrorKind::WouldBlock);
    }

    #[test]fn invalid_script_and_infinite_loop_do_not_expose_credentials(){
        for code in ["throw new Error('synthetic-secret')","for(;;){}"]{
            let error=evaluate(code,None,Duration::from_millis(20)).unwrap_err();assert!(!error.contains("synthetic-secret"));
        }
        for value in [json!([]),json!(1),json!({"remaining":"0"}),json!({"isValid":false,"invalidMessage":"synthetic-secret"})]{assert!(parse_result(&value,"测试").is_err());}
    }
    #[test]fn cc_switch_new_api_script_accepts_access_token_and_user_id_variables(){
        let c=Credential{script:r#"({request:{url:"{{baseUrl}}/api/user/self",method:"GET",headers:{Authorization:"Bearer {{accessToken}}","New-Api-User":"{{userId}}"}},extractor:function(response){return {remaining:response.data.quota/500000,used:response.data.used_quota/500000,unit:"USD"};}})"#.into(),api_key:String::new(),access_token:"synthetic-access-token".into(),user_id:"42".into()};
        let agent=ureq::AgentBuilder::new().middleware(|r:ureq::Request,_:ureq::MiddlewareNext|{
            assert_eq!(r.header("Authorization"),Some("Bearer synthetic-access-token"));assert_eq!(r.header("New-Api-User"),Some("42"));ureq::Response::new(200,"OK",r#"{"data":{"quota":550000,"used_quota":1000000}}"#)
        }).build();assert_eq!(request(&agent,"https://relay.example",&c,||false).unwrap().relay.unwrap().compact(),"1.1 USD");
    }
    #[test]fn custom_post_queries_and_cancellation_are_supported(){
        let c=Credential{script:DEFAULT_SCRIPT.replace("method: \"GET\"","method: \"POST\", body: JSON.stringify({account:42})"),api_key:"synthetic-key".into(),access_token:String::new(),user_id:String::new()};
        let agent=ureq::AgentBuilder::new().middleware(|r:ureq::Request,_:ureq::MiddlewareNext|{assert_eq!(r.method(),"POST");ureq::Response::new(200,"OK",r#"{"balance":0}"#)}).build();
        assert_eq!(request(&agent,"https://relay.example",&c,||false).unwrap().relay.unwrap().compact(),"0 USD");
        assert_eq!(request(&agent,"https://relay.example",&c,||true).unwrap_err().0,"已取消连接");
    }
    #[test]fn custom_scripts_cannot_send_credentials_to_another_origin(){
        let agent=ureq::AgentBuilder::new().middleware(|_:ureq::Request,_:ureq::MiddlewareNext|panic!("不应发送请求")).build();
        for url in ["https://other.example/user/balance","http://relay.example/user/balance","https://user:pass@relay.example/user/balance"]{
            let c=Credential{script:DEFAULT_SCRIPT.replace("{{baseUrl}}/user/balance",url),api_key:"synthetic".into(),access_token:String::new(),user_id:String::new()};assert!(request(&agent,"https://relay.example",&c,||false).is_err());
        }
    }
}
