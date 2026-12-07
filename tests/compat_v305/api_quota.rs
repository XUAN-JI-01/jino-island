// Existing V3.0.5 compatibility cases. See LICENSE for attribution.
#[cfg(test)] mod tests {
    use super::*;
    #[test]
    fn explicit_reconnection_can_change_relay_template_and_keep_preferences(){
        let mut config=Config::default();config.accounts.push(Account{id:"original-relay".into(),provider:Provider::NewApi,alias:"原账号".into(),source:"https://relay.example".into(),slot:None,enabled:true,pinned:true});config.colors.insert("original-relay".into(),super::super::Accent::Gold);
        config.relay_icons.insert("original-relay".into(),super::super::RelayIcon::Layers);
        let connected=Connected{provider:Provider::RelayGeneral,source:"https://relay.example".into(),alias:"我的中转站".into(),slot:"synthetic-ref".into(),snapshot:Snapshot::default()};
        assert_eq!(config.connect_api(&connected,Some("original-relay")).unwrap(),"original-relay");assert_eq!(config.accounts[0].provider,Provider::RelayGeneral);assert!(config.accounts[0].pinned);assert_eq!(config.colors["original-relay"],super::super::Accent::Gold);
        assert_eq!(config.relay_icon(&config.accounts[0]),super::super::RelayIcon::Layers);
    }
    #[test]
    fn reconnect_zcode_with_glm_key_replaces_reference_and_retains_preferences(){
        let mut config=Config::default();
        config.accounts.push(Account{id:"legacy-zcode".into(),provider:Provider::ZCode,alias:"我的账号".into(),source:"synthetic/credentials.json".into(),slot:Some("legacy-account-id".into()),enabled:false,pinned:true});
        config.selected="another-account".into();config.colors.insert("legacy-zcode".into(),super::super::Accent::Gold);
        let connected=Connected{provider:Provider::Glm,source:"global".into(),alias:config.accounts[0].alias.clone(),slot:"synthetic-api-slot".into(),snapshot:Snapshot::default()};
        assert_eq!(config.connect_api(&connected,Some("legacy-zcode")).unwrap(),"legacy-zcode");
        let account=&config.accounts[0];
        assert_eq!(account.provider,Provider::Glm);assert_eq!(account.source,PathBuf::from("global"));assert_eq!(account.slot.as_deref(),Some("synthetic-api-slot"));
        assert_eq!(account.alias,"我的账号");assert!(account.pinned);assert!(!account.enabled);assert_eq!(config.colors["legacy-zcode"],super::super::Accent::Gold);
        assert_eq!(config.selected,"another-account");
    }
    #[test]
    fn new_api_user_token_reads_account_balance_instead_of_unlimited_key_quota(){
        let calls=std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));let history=calls.clone();
        let agent=ureq::AgentBuilder::new().redirects(0).middleware(move|request:ureq::Request,_:ureq::MiddlewareNext|{
            history.lock().unwrap().push(request.url().to_owned());
            let body=if request.url().ends_with("/api/user/self"){
                assert_eq!(request.header("Authorization"),Some("Bearer synthetic-user-token"));
                assert_eq!(request.header("New-Api-User"),Some("42"));
                r#"{"success":true,"data":{"id":42,"quota":550000,"used_quota":1000000}}"#
            }else{
                assert!(request.url().ends_with("/api/status"));assert!(request.header("Authorization").is_none());
                r#"{"success":true,"data":{"quota_per_unit":500000,"quota_display_type":"USD"}}"#
            };ureq::Response::new(200,"OK",body)
        }).build();
        let credential=serde_json::json!({"access_token":"synthetic-user-token","user_id":"42"}).to_string();
        let snapshot=request(&agent,Provider::NewApi,"https://relay.example/tenant",&credential,None).unwrap();
        assert!(snapshot.windows.is_empty());let q=snapshot.relay.unwrap();
        assert_eq!(q.compact(),"1.1 USD");assert_eq!(q.primary().unwrap().used,Some(2.0));
        assert_eq!(*calls.lock().unwrap(),["https://relay.example/tenant/api/user/self","https://relay.example/tenant/api/status"]);
    }
    #[cfg(windows)]
    #[test]
    fn new_api_user_token_refreshes_from_vault_without_entering_config(){
        let slot=format!("user-token-test-{}-{}",std::process::id(),chrono::Utc::now().timestamp_nanos_opt().unwrap());
        struct Cleanup(String);impl Drop for Cleanup{fn drop(&mut self){let _=delete_slot(&self.0);}}
        let _cleanup=Cleanup(slot.clone());
        let secret=serde_json::to_string(&NewApiUserToken{access_token:"synthetic-saved-user-token".into(),user_id:"42".into()}).unwrap();save(&slot,&secret).unwrap();
        let connected=Connected{provider:Provider::NewApi,source:"https://relay.example".into(),alias:"测试站点".into(),slot,snapshot:Snapshot::default()};
        let mut config=Config::default();config.connect_api(&connected,None).unwrap();let json=config.json();
        assert!(!json.to_string().contains("synthetic-saved-user-token"));let restored=Config::from_json(&json);let account=&restored.accounts[0];
        assert_eq!(new_api_user_id(account).as_deref(),Some("42"));
        let agent=ureq::AgentBuilder::new().middleware(|request:ureq::Request,_:ureq::MiddlewareNext|{
            let body=if request.url().ends_with("/api/user/self"){
                assert_eq!(request.header("Authorization"),Some("Bearer synthetic-saved-user-token"));assert_eq!(request.header("New-Api-User"),Some("42"));
                r#"{"success":true,"data":{"id":42,"quota":550000,"used_quota":1000000}}"#
            }else{r#"{"success":true,"data":{"quota_per_unit":500000,"quota_display_type":"USD"}}"#};ureq::Response::new(200,"OK",body)
        }).build();
        assert_eq!(fetch(&agent,account).unwrap().relay.unwrap().compact(),"1.1 USD");
    }
    #[cfg(windows)]
    #[test]
    fn custom_script_storage_is_encrypted_and_can_refresh_after_reload(){
        let slot=format!("script-{:048x}",chrono::Utc::now().timestamp_nanos_opt().unwrap());
        struct Cleanup(String);impl Drop for Cleanup{fn drop(&mut self){let _=delete_slot(&self.0);}}
        let _cleanup=Cleanup(slot.clone());
        let c=relay::script::Credential{script:format!("{}\n/*{}*/",relay::script::DEFAULT_SCRIPT,"说明".repeat(2000)),api_key:"synthetic-script-secret".into(),access_token:String::new(),user_id:String::new()};
        let raw=serde_json::to_string(&c).unwrap();save(&slot,&raw).unwrap();assert_eq!(load(&slot).unwrap(),raw);
        let sealed=std::fs::read(script_path(&slot).unwrap()).unwrap();assert!(!sealed.windows(c.api_key.len()).any(|w|w==c.api_key.as_bytes()));
        use std::{io::{BufRead,BufReader,Write},net::TcpListener,time::Duration};
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let base=format!("http://{}/gateway",listener.local_addr().unwrap());
        let server=std::thread::spawn(move||{
            for _ in 0..2 {
                let (mut stream,_)=listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                let headers:Vec<_>=BufReader::new(&stream).lines().map(Result::unwrap).take_while(|s|!s.is_empty()).collect();
                assert_eq!(headers[0],"GET /gateway/user/balance HTTP/1.1");
                assert!(headers.iter().any(|s|s.eq_ignore_ascii_case("Authorization: Bearer synthetic-script-secret")));
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"balance\":1.1}").unwrap();
            }
        });
        let connection=Connect::start_custom(format!("{base}/"),"自定义中转".into(),c.clone());
        let validated=connection.rx.recv_timeout(Duration::from_secs(5)).unwrap().unwrap();
        assert_eq!(validated.source,base);
        let connected=Connected{provider:validated.provider,source:validated.source,alias:validated.alias,slot:slot.clone(),snapshot:validated.snapshot};
        let mut config=Config::default();config.connect_api(&connected,None).unwrap();
        let json=config.json();assert!(!json.to_string().contains("synthetic-script-secret"));let restored=Config::from_json(&json);
        assert_eq!(custom_credentials(&restored.accounts[0]).unwrap().script,c.script);
        assert_eq!(fetch(&super::super::http_agent(),&restored.accounts[0]).unwrap().relay.unwrap().compact(),"1.1 USD");
        server.join().unwrap();delete_slot(&slot).unwrap();assert!(!script_path(&slot).unwrap().exists());
        assert!(script_path("script-../../outside").is_err());
    }
    #[test]
    fn only_custom_scripts_accept_local_http(){
        for host in ["localhost","127.0.0.1","[::1]"] {
            let base=format!("http://{host}:8317/gateway");
            assert_eq!(endpoint(Provider::RelayCustom,&format!("{base}/")).unwrap(),base);
            for p in [Provider::NewApi,Provider::OneApi,Provider::Sub2Api,Provider::RelayGeneral] {
                assert!(endpoint(p,&base).is_err());
            }
        }
        for bad in ["http://relay.example","http://192.168.1.1","http://localhost.example","http://127.0.0.2","ftp://localhost","http://user@localhost","http://localhost/?x=1","http://localhost/#x"] {
            assert!(endpoint(Provider::RelayCustom,bad).is_err(),"{bad}");
        }
    }
    #[test]
    fn expired_detection_discards_even_a_ready_success_and_cancels_the_worker(){
        let (tx,rx)=mpsc::channel();let cancel=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        tx.send(Ok(Validated{provider:Provider::Sub2Api,source:"https://relay.example/prefix".into(),alias:"中转".into(),key:"synthetic".into(),snapshot:Snapshot::default()})).ok().unwrap();
        let connection=Connect{rx,cancel:cancel.clone(),deadline:Some(std::time::Instant::now())};
        assert!(connection.poll().unwrap().err().unwrap().contains("超时"));assert!(cancel.load(std::sync::atomic::Ordering::Acquire));
    }
    #[cfg(windows)]
    #[test]
    fn synthetic_key_roundtrips_without_accessing_saved_accounts(){
        let slot=format!("acceptance-{}-{}",std::process::id(),chrono::Utc::now().timestamp_nanos_opt().unwrap());
        struct Cleanup(String);impl Drop for Cleanup{fn drop(&mut self){let _=delete_slot(&self.0);}}
        let _cleanup=Cleanup(slot.clone());
        save(&slot,"synthetic-quota-acceptance-key").unwrap();
        assert_eq!(load(&slot).unwrap(),"synthetic-quota-acceptance-key");
        delete_slot(&slot).unwrap();assert!(load(&slot).is_err());
    }
    #[test] fn malformed_or_unknown_config_never_proves_a_key_orphaned(){
        for value in [serde_json::json!({}),serde_json::json!({"accounts":[{"provider":"MiniMax"}]}),serde_json::json!({"accounts":[{"id":"a","provider":"FutureProvider","alias":"a","source":"","slot":"keep"}]})]{assert!(persisted_active_slots(&value).is_err());}
        let value=serde_json::json!({"accounts":[{"id":"a","provider":"MiniMax","alias":"a","source":"cn","slot":"keep"}]});assert_eq!(persisted_active_slots(&value).unwrap(),vec!["keep"]);
    }
    #[test] fn overlapping_validation_is_rejected_without_spawning_a_request(){
        assert!(!VALIDATING.swap(true,std::sync::atomic::Ordering::AcqRel));let _guard=ValidationSlot;
        let connection=Connect::start(Provider::OpenCodeGo,String::new(),String::new(),"synthetic".into());
        assert!(connection.poll().unwrap().is_err());
    }
    #[test] fn cleanup_keeps_failed_refs_and_never_deletes_active_keys(){
        let mut calls=vec![];let left=retained_cleanup(vec!["active".into(),"failed".into(),"done".into()],&["active"],|s|{calls.push(s.to_owned());if s=="failed"{Err("vault failure".into())}else{Ok(())}});
        assert_eq!(calls,vec!["failed","done"]);assert_eq!(left,vec!["failed"]);
    }
    #[test] fn regions_are_explicit_and_never_guessed(){
        assert_eq!(endpoint(Provider::MiniMax,"").unwrap(),"cn");assert_eq!(endpoint(Provider::Glm,"global").unwrap(),"global");
        assert!(endpoint(Provider::Glm,"https://evil.example").is_err());assert!(endpoint(Provider::Kimi,"").is_err());
    }
    #[test] fn config_has_only_opaque_reference_and_endpoint(){
        let c=Connected{provider:Provider::NewApi,source:"https://relay.example".into(),alias:"测试".into(),slot:"random-reference".into(),snapshot:Snapshot::default()};
        let mut config=Config::default();let id=config.connect_api(&c,None).unwrap();
        let value=config.json();assert_eq!(value["accounts"][0]["slot"],"random-reference");assert_eq!(config.accounts[0].id,id);
        assert_eq!(Config::from_json(&value),config);
    }
}
