#[cfg(test)] mod tests {
    use super::*;

    #[test]
    fn antigravity_reconnect_preserves_preferences_and_refuses_old_cache() {
        let mut config = Config::default();
        let id = config.bind_antigravity("当前 CLI", "agy.exe".into());
        config.accounts[0].pinned = true;
        config.accounts[0].enabled = false;
        config.colors.insert(id.clone(), Accent::Blue);
        config.accounts[0].slot = Some("old-connection".into());
        assert_eq!(config.bind_antigravity("", "new-path/agy.exe".into()), id);
        let account = &config.accounts[0];
        assert_eq!(config.accounts.len(), 1);
        assert_eq!(account.alias, "当前 CLI");
        assert!(account.pinned && !account.enabled);
        assert_ne!(account.slot.as_deref(), Some("old-connection"));
        assert_eq!(config.colors[&id], Accent::Blue);
        assert_eq!(Config::from_json(&config.json()), config);
        let cache = json!({(id): {"provider": "Antigravity", "slot": account.slot, "source": account.source,
            "snapshot": Snapshot { at: 1, ..Default::default() }}});
        assert!(account.cached_snapshot(&cache).is_none());
    }

    #[test] fn lightweight_quota_startup_has_no_unused_workers(){
        let mut service=Service::start();assert!(service.group_count() == 0,"未启用额度来源时不应创建后台线程");
        assert!(service.refresh(vec![]));assert!(service.group_count() == 0);
    }
    #[test] fn api_cache_is_bound_to_endpoint_region_and_credential(){
        let mut account=Account{id:"api-fixture".into(),provider:Provider::MiniMax,alias:"fixture".into(),source:"cn".into(),slot:Some("opaque".into()),enabled:true,pinned:false};
        let cache=json!({"api-fixture":{"provider":"MiniMax","source":"cn","slot":"opaque","snapshot":Snapshot{at:1900000000,..Default::default()}}});
        assert!(account.cached_snapshot(&cache).is_some());
        account.source="global".into();assert!(account.cached_snapshot(&cache).is_none());
        account.source="cn".into();account.slot=Some("new-key".into());assert!(account.cached_snapshot(&cache).is_none());
    }
    #[test] fn old_snapshot_without_relay_field_still_deserializes(){
        let old=json!({"plan":"pro","windows":[],"extra":[],"at":1900000000,"wallet":null,"credits":null});
        assert!(serde_json::from_value::<Snapshot>(old).unwrap().relay.is_none());
    }

    #[test]
    fn claude_local_config_ignores_retired_reset_fields(){
        let current=json!({"enabled":true,"compact":false,"selected":"desktop","colors":{"desktop":"blue"},"accounts":[{"id":"desktop","provider":"Claude","alias":"离线账号","source":"fixture/config.json","slot":"first","enabled":true,"pinned":true}]});
        let mut legacy=current.clone();legacy["manual_resets"]=json!({"desktop":{"source":"fixture/config.json","slot":"first","five_hour":1000,"seven_day":2000}});
        let config=Config::from_json(&legacy);
        assert_eq!(config,Config::from_json(&current),"旧的手动时间不应影响账号及其他设置");
        assert!(config.json().get("manual_resets").is_none(),"保存配置不应继续保留已撤回的手动时间");
        assert_eq!(Config::from_json(&config.json()),config);
    }
    #[test]
    fn legacy_zcode_config_stays_editable_without_reading_login_or_refreshing(){
        let legacy=json!({"accounts":[{"id":"old","provider":"ZCode","alias":"个人","source":"synthetic/credentials.json","slot":"old-reference","enabled":true,"pinned":true}],"selected":"old","colors":{"old":"gold"}});
        let mut config=Config::from_json(&legacy);
        let original=config.clone();
        let account=&original.accounts[0];
        assert_eq!(Config::from_json(&config.json()),original);
        let cache=json!({"old":{"provider":"ZCode","slot":"old-reference","snapshot":Snapshot{at:1900000000,..Default::default()}}});
        assert!(account.cached_snapshot(&cache).is_none());
        let mut service=Service::start();
        assert!(service.refresh_with(original.accounts,|_,_|panic!("旧 ZCode 账号不应创建查询任务")));
        assert!(service.group_count() == 0);
        let agent=ureq::AgentBuilder::new().middleware(|_:ureq::Request,_:ureq::MiddlewareNext|panic!("旧 ZCode 账号不应发请求")).build();
        assert_eq!(fetch(&agent,&config.accounts[0]).unwrap_err().0,ZCODE_RECONNECT);
        assert_eq!(config.add(Provider::ZCode,String::new(),"synthetic/credentials.json".into()).unwrap_err(),ZCODE_RECONNECT);
        assert_eq!(config,Config::from_json(&legacy));
    }
    #[test]
    #[ignore="只读验证本机开启的 AI 账号"]
    fn enabled_account_probe(){
        let config=Config::load();
        let agent=http_agent();
        for a in config.accounts.iter().filter(|a|a.enabled){
            match fetch(&agent,a){
                Ok(s)=>println!("{} 查询成功，{} 个周期",a.provider.name(),s.windows.len()),
                Err((reason,_))=>println!("{} 查询失败：{}",a.provider.name(),reason),
            }
        }
    }



    #[test] fn gemini_accounts_keep_colors_selection_and_credentials_separate(){
        let mut c=Config::from_json(&json!({"selected":"personal","colors":{"personal":"cyan","work":"gold"},"accounts":[
            {"id":"personal","provider":"Gemini","alias":"个人","slot":"a","source":""},
            {"id":"work","provider":"Gemini","alias":"工作","slot":"b","source":"","pinned":true}]}));
        c.accounts[0].alias="个人更新".into();
        assert_eq!(c.accounts.len(),2);assert_eq!(c.selected,"personal");assert!(!c.accounts[0].pinned);
        assert_eq!(c.colors["work"],Accent::Gold);assert_eq!(Config::from_json(&c.json()),c);
        assert!(c.accounts.iter().all(|row|!row.can_refresh() && row.official_usage_page().is_some()));
        assert!(c.add(Provider::Gemini,"错误来源".into(),"oauth_creds.json".into()).is_err());
    }
    #[test] fn grok_slots_share_a_file_but_keep_selection_colors_and_reconnection_separate(){
        let mut config=Config::from_json(&json!({"selected":"work","colors":{"personal":"green","work":"blue"},"accounts":[
            {"id":"personal","provider":"Grok Bot","alias":"个人","source":"sand-secrets.json","slot":"personal","pinned":true},
            {"id":"work","provider":"GrokBot","alias":"工作","source":"sand-secrets.json","slot":"work","pinned":false}
        ]}));
        assert_eq!(Config::from_json(&config.json()),config);let personal=config.accounts[0].clone();
        config.accounts[1].alias="工作账号".into();
        assert_eq!(config.accounts.len(),2);assert_eq!(config.accounts[0],personal);assert_eq!(config.selected,"work");
        assert_eq!(config.accounts[1].slot.as_deref(),Some("work"));assert!(!config.accounts[1].can_refresh());assert!(config.accounts[1].official_usage_page().is_some());
        assert!(!config.accounts[1].pinned);assert_eq!(config.colors["work"],Accent::Blue);
        let raw=config.json().to_string();assert!(!raw.contains("accessToken"));assert!(!raw.contains("refreshToken"));
    }
    #[test] fn old_or_unknown_colors_keep_accounts_and_use_brand_defaults(){
        let old=json!({"selected":"personal","accounts":[{"id":"personal","provider":"Codex","alias":"个人","source":"auth.json"}]});
        let old_config=Config::from_json(&old);assert_eq!(old_config.accounts.len(),1);assert!(old_config.colors.is_empty());
        for value in [json!("unknown"),json!(123),Value::Null]{let mut raw=old.clone();raw["colors"]=json!({"personal":value});let restored=Config::from_json(&raw);assert_eq!(restored.accounts,old_config.accounts);assert!(restored.colors.is_empty());}
    }
    #[test] fn colors_are_saved_per_account_without_changing_credentials_or_selection(){
        let mut c=Config::from_json(&json!({"selected":"personal","accounts":[{"id":"personal","provider":"Codex","alias":"个人","source":"personal/auth.json"},{"id":"work","provider":"Codex","alias":"工作","source":"work/auth.json"}]}));
        let accounts=c.accounts.clone();c.colors.insert("personal".into(),Accent::Violet);c.colors.insert("work".into(),Accent::Orange);
        let restored=Config::from_json(&c.json());assert_eq!(restored,c);assert_eq!(restored.accounts,accounts);assert_eq!(restored.selected,"personal");
        c.colors.remove("personal");let restored=Config::from_json(&c.json());assert!(!restored.colors.contains_key("personal"));assert_eq!(restored.colors["work"],Accent::Orange);
    }
    #[test] fn deepseek_reconnect_preserves_account_preferences(){
        let mut c=Config::default();let id=c.connect_deepseek("old".into(),"工作".into());c.accounts[0].pinned=false;c.accounts[0].enabled=false;c.colors.insert(id.clone(),Accent::Gold);
        assert_eq!(c.reconnect_deepseek(&id,"new".into(),"工作".into()).unwrap(),id);assert_eq!(c.accounts.len(),1);assert_eq!(c.accounts[0].slot.as_deref(),Some("new"));assert!(!c.accounts[0].pinned);assert!(!c.accounts[0].enabled);assert_eq!(c.colors[&id],Accent::Gold);
        c.connect_deepseek("other".into(),"个人".into());assert!(c.reconnect_deepseek(&id,"other".into(),"工作".into()).is_err());assert_eq!(c.accounts[0].slot.as_deref(),Some("new"));
    }
    #[test] fn deepseek_stays_last_and_visible_with_overflow(){
        let mut c=Config::default();c.connect_deepseek("key-reference".into(),"余额".into());
        for n in 0..5{c.accounts.push(Account{id:format!("c{n}"),provider:Provider::Codex,alias:String::new(),source:PathBuf::new(),slot:None,enabled:true,pinned:true});}
        assert_eq!(c.pinned_indices(),vec![1,2,3,4,5,0]);
        c.accounts[0].enabled=false;assert_eq!(c.pinned_indices(),vec![1,2,3,4,5]);
        assert!(!c.json().to_string().contains("api_key"));
    }


    #[test]
    fn relay_icon_preferences_are_per_account_and_compatible_with_old_config() {
        let legacy=json!({"accounts":[
            {"id":"a","provider":"New API","alias":"日常","source":"https://daily.example"},
            {"id":"b","provider":"New API","alias":"备用","source":"https://backup.example"},
            {"id":"c","provider":"Codex","alias":"本机","source":"auth.json"}
        ]});
        let mut config=Config::from_json(&legacy);
        let accounts=config.accounts.clone();
        assert!(accounts.iter().all(|account|config.relay_icon(account)==RelayIcon::Key));
        config.set_relay_icon(&accounts[0],RelayIcon::Plane);
        config.set_relay_icon(&accounts[1],RelayIcon::Arrows);
        config.set_relay_icon(&accounts[2],RelayIcon::Box);
        let mut saved=config.json();
        assert_eq!(Config::from_json(&saved),config);
        assert!(saved["relay_icons"]["c"].is_null());
        saved["relay_icons"]["b"]=json!("unknown");
        let mut restored=Config::from_json(&saved);
        assert_eq!(restored.relay_icon(&accounts[0]),RelayIcon::Plane);
        assert_eq!(restored.relay_icon(&accounts[1]),RelayIcon::Key);
        restored.set_relay_icon(&accounts[0],RelayIcon::Key);
        assert!(restored.relay_icons.is_empty());
    }

    #[test] fn multi_account_config_keeps_sources_and_selection_separate(){let mut c=Config::default();for n in 1..=2{c.accounts.push(Account{id:n.to_string(),provider:Provider::Codex,alias:format!("账号 {n}"),source:PathBuf::from(format!("profile-{n}/auth.json")),slot:None,enabled:true,pinned:true});}c.selected="2".into();let raw=c.json();assert_eq!(Config::from_json(&raw),c);assert_eq!(c.selected_index(),Some(1));assert_eq!(c.pinned_indices(),vec![0,1]);assert!(!raw.to_string().contains("access_token"));}
}
