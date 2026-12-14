// V3.0.5 weather compatibility fixtures. See LICENSE for upstream attribution.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn directory()->std::path::PathBuf {let p=std::env::temp_dir().join(format!("daozai-qweather-{}-{}",std::process::id(),chrono::Utc::now().timestamp_nanos_opt().unwrap()));std::fs::create_dir_all(&p).unwrap();p}
    fn location()->Location {Location{position:Position{lat:30.27,lon:120.15,label:"杭州".into(),region:"浙江省 · 杭州市".into()},timezone:"Asia/Shanghai".into()}}
    fn current()->Value {json!({"validTime":chrono::Utc::now().to_rfc3339(),"temperature":{"value":21.5,"unit":"°C"},"feelsLike":{"value":293.15,"unit":"K"},"condition":{"code":"305","text":"小雨"},"humidity":0.68,"wind":{"speed":{"value":4.5,"unit":"m/s"}},"metadata":{"attributions":["https://example.invalid/credit"]}})}
    fn daily()->Value {let d=chrono::Utc::now().with_timezone(&chrono_tz::Asia::Shanghai).date_naive();json!({"days":[{"forecastStartTime":format!("{d}T00:00:00+08:00"),"temperatureMax":{"value":25,"unit":"°C"},"temperatureMin":{"value":15,"unit":"°C"},"astro":{"sunrise":format!("{d}T06:10:00+08:00"),"sunset":format!("{d}T17:20:00+08:00")},"daytime":{"condition":{"code":"305"},"precipitation":{"probability":0.25}},"nighttime":{"precipitation":{"probability":0.8}}}]})}
    #[test]
    fn host_rejects_non_official_addresses_and_url_extras(){
        for s in ["","qweatherapi.com","qweatherapi.com.evil.com","evilqweatherapi.com","http://x.qweatherapi.com","https://x.qweatherapi.com/","x.qweatherapi.com:443","user@x.qweatherapi.com","x.qweatherapi.com?key=fake","x.qweatherapi.com#x","-x.qweatherapi.com","x..qweatherapi.com","中.qweatherapi.com"]{assert!(normalize_host(s).is_err(),"{s}");}
        assert_eq!(normalize_host(" HTTPS://EXAMPLE.re.qweatherapi.com ").unwrap(),"example.re.qweatherapi.com");
    }
    #[test]
    fn daily_budget_migrates_old_count_and_resets_independently() {
        let dir=directory();
        let p=dir.join("usage.json");
        std::fs::write(&p, r#"{"month":"2026-12","attempts":95}"#).unwrap();
        reserve_on(&p, "2026-12-13").unwrap();
        let mut u: Usage=read_json(&p).unwrap().unwrap();
        assert_eq!((u.today,u.attempts),(1,96));
        u.today=DAY_LIMIT-1; u.attempts=1094;
        write_json(&p,&u).unwrap();
        let jobs:Vec<_>=(0..8).map(|_|{let p=p.clone();std::thread::spawn(move||reserve_on(&p,"2026-12-13"))}).collect();
        assert_eq!(jobs.into_iter().map(|j|j.join().unwrap()).filter(Result::is_ok).count(),1);
        assert_eq!(reserve_on(&p,"2026-12-13"),Err(Error::Limit));
        reserve_on(&p, "2026-12-14").unwrap();
        let u:Usage=read_json(&p).unwrap().unwrap();
        assert_eq!((u.today,u.attempts),(1,1096));
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn monthly_limit_persists_handles_concurrency_and_resets_next_month(){
        let dir=directory();let p=dir.join("usage.json");crate::model::atomic_write(&p,&serde_json::to_vec(&Usage{month:"2026-11".into(),attempts:LIMIT-5,..Default::default()}).unwrap()).unwrap();
        let workers:Vec<_>=(0..20).map(|_|{let p=p.clone();std::thread::spawn(move||reserve(&p,"2026-11"))}).collect();
        assert_eq!(workers.into_iter().filter(|t|t.thread().id()!=std::thread::current().id()).map(|t|t.join().unwrap()).filter(Result::is_ok).count(),5);
        assert_eq!(reserve(&p,"2026-11"),Err(Error::Limit));assert!(reserve(&p,"2026-12").is_ok());
        let u:Usage=serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();assert_eq!(u.attempts,1);
        std::fs::write(&p,"broken").unwrap();assert_eq!(reserve(&p,"2026-12"),Err(Error::Storage));std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn all_endpoints_share_budget_disabled_calls_never_send_and_key_is_not_in_url(){
        let dir=directory();let p=dir.join("usage.json");let mut c=Client::new("example.re.qweatherapi.com","fake-test-key",Arc::new(AtomicBool::new(true))).unwrap();c.budget=Some(p.clone());
        let sent=Arc::new(std::sync::atomic::AtomicUsize::new(0));let n=sent.clone();
        c.mock=Some(Arc::new(move|url,key|{assert_eq!(key,"fake-test-key");assert!(!url.as_str().contains(key));assert_eq!(url.scheme(),"https");n.fetch_add(1,Ordering::SeqCst);if url.path().contains("lookup"){Ok(json!({"location":[{"name":"余杭","lat":"30.42","lon":"119.99","adm1":"浙江省","adm2":"杭州","tz":"Asia/Shanghai"}]}))}else if url.path().contains("daily"){assert_eq!(url.query_pairs().find(|(k,_)|k=="days").unwrap().1,"7");Ok(daily())}else{Ok(current())}}));
        c.test().unwrap();assert_eq!(sent.load(Ordering::SeqCst),3);
        let results=c.search("余杭","浙江").unwrap();assert_eq!(results.locations[0].position.region,"浙江省 · 杭州");
        c.weather(&location(),false).unwrap();c.weather(&location(),true).unwrap();assert_eq!(sent.load(Ordering::SeqCst),6);
        c.gate.store(false,Ordering::SeqCst);assert_eq!(c.weather(&location(),false),Err(Error::Disabled));assert_eq!(sent.load(Ordering::SeqCst),6);
        c.gate.store(true,Ordering::SeqCst);crate::model::atomic_write(&p,&serde_json::to_vec(&Usage{month:month(),attempts:LIMIT,..Default::default()}).unwrap()).unwrap();
        assert!(matches!(c.search("县","省"),Err(Error::Limit)));assert_eq!(c.weather(&location(),false),Err(Error::Limit));assert_eq!(c.test(),Err(Error::Limit));assert_eq!(sent.load(Ordering::SeqCst),6);std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn maps_units_codes_timezone_solar_probability_and_credits_without_inventing_missing_times(){
        let mut s=parse_current(&current(),&location(),chrono::Utc::now().timestamp()).unwrap();assert_eq!(s.humidity,Some(68));assert_eq!(s.wind,Some(16.2));assert_eq!(s.feels,Some(20.0));assert_eq!(s.code,61);assert_eq!(s.description(),"小雨");assert_eq!(s.attributions.len(),1);
        let(days,sun)=parse_daily(&daily(),&location()).unwrap();assert_eq!(days[0].rain,80);let sun=sun.unwrap();assert_eq!(sun.clock(sun.sunrise),"06:10");assert_eq!(sun.timezone,"Asia/Shanghai");
        let mut no_sun=daily();no_sun["days"][0]["astro"]=json!({});assert!(parse_daily(&no_sun,&location()).unwrap().1.is_none());
        let mut invalid=current();invalid["temperature"]["unit"]=json!("unknown");assert!(parse_current(&invalid,&location(),1).is_err());s.at=123;assert_eq!(s.at,123);
    }
    #[test]
    fn fresh_short_forecast_obeys_the_success_interval(){
        let now=chrono::Utc::now().timestamp();
        let client=Client::new("example.re.qweatherapi.com","test",Arc::new(AtomicBool::new(true))).unwrap();
        let mut runtime=Runtime::default();
        runtime.cache=Cache{location:Some(location()),current:Some(current()),daily:Some(daily()),current_at:now,daily_at:now,..Default::default()};
        assert_eq!(runtime.snapshot().unwrap().days.len(),1);
        runtime.refresh(&client,now+120,false);
        assert!(!runtime.loading());
    }
    #[test]
    fn display_only_rebuilds_on_new_data_or_city_midnight(){
        let mut runtime=Runtime::default();
        runtime.cache.location=Some(location());
        let midnight=chrono::DateTime::parse_from_rfc3339("2026-11-14T00:00:00+08:00").unwrap().timestamp();
        assert!(runtime.poll(true,midnight-2));
        assert!(!runtime.poll(true,midnight-1));
        assert!(!runtime.poll(false,midnight));
        assert!(runtime.poll(true,midnight));
        assert!(!runtime.poll(true,midnight));
    }
    #[test]
    fn official_minute_precision_dates_keep_their_offset(){
        for text in ["2026-11-14T10:00Z","2026-11-14T18:00+08:00","2026-11-14T18:00+0800"] {assert_eq!(timestamp(&json!(text)),Some(1794650400));}
        let mut v=current();v["validTime"]=json!("2026-11-14T18:00+08:00");assert!(parse_current(&v,&location(),1794650500).is_ok());
    }
    #[test]
    fn cache_is_host_and_location_scoped_and_module_off_discards_inflight_results(){
        let mut r=Runtime::default();r.cache=Cache{host:"example.re.qweatherapi.com".into(),location:Some(location()),current:Some(current()),current_at:123,daily:Some(daily()),daily_at:120};
        let(tx,rx)=mpsc::channel();r.current=Some(rx);tx.send(Ok(current())).unwrap();r.poll(false,999);assert_eq!(r.stamps(),(123,120));assert!(!r.loading());
        let(tx,rx)=mpsc::channel();r.current=Some(rx);tx.send(Err(Error::Auth)).unwrap();r.poll(true,999);assert!(r.paused);assert_eq!(r.stamps(),(123,120));
        r.reset("different.re.qweatherapi.com",Some(location()));assert!(r.snapshot().is_none());
    }

    #[test]
    fn current_refresh_failure_requires_repeated_errors_and_recovers_on_success(){
        let _g=crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        let previous=std::env::var_os("DAOZAI_DATA_DIR");let dir=directory();std::env::set_var("DAOZAI_DATA_DIR",&dir);
        let mut r=Runtime::default();r.cache.location=Some(location());
        fn deliver(r:&mut Runtime,daily:bool,result:Result<Value,Error>){
            let(tx,rx)=mpsc::channel();if daily{r.daily=Some(rx);}else{r.current=Some(rx);}
            tx.send(result).unwrap();r.poll(true,chrono::Utc::now().timestamp());
        }
        assert!(!r.current_refresh_failed());
        deliver(&mut r,false,Err(Error::Network));assert!(!r.current_refresh_failed(),"一次短暂失败不能让温度变灰");
        deliver(&mut r,true,Err(Error::Network));assert!(!r.current_refresh_failed(),"预报失败不能计入实况失败次数");
        deliver(&mut r,false,Err(Error::Network));assert!(r.current_refresh_failed());
        deliver(&mut r,true,Ok(daily()));assert!(r.current_refresh_failed(),"预报恢复不能清掉实况错误");
        deliver(&mut r,false,Ok(current()));assert!(!r.current_refresh_failed(),"实况恢复应立即清除连续失败状态");
        deliver(&mut r,true,Err(Error::Network));assert!(!r.current_refresh_failed(),"仅预报失败时温度仍正常");
        deliver(&mut r,false,Err(Error::Auth));assert!(r.current_refresh_failed(),"凭据失效导致停止重试时也应提示过期数据");
        r.reset("different.re.qweatherapi.com",Some(location()));assert!(!r.current_refresh_failed(),"切换来源配置后应重新判定");
        if let Some(previous)=previous{std::env::set_var("DAOZAI_DATA_DIR",previous);}else{std::env::remove_var("DAOZAI_DATA_DIR");}
        std::fs::remove_file(dir.join("qweather-cache.json")).unwrap();std::fs::remove_dir(dir).unwrap();
    }
}
