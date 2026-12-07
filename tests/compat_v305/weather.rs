// V3.0.5 weather compatibility fixtures. See LICENSE for upstream attribution.
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn local_weather_server(status: u16, body: &str) -> (url::Url,impl FnOnce()->bool) {
        use std::io::Write;
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url=url::Url::parse(&format!("http://{}",listener.local_addr().unwrap())).unwrap();
        listener.set_nonblocking(true).unwrap();
        let response=format!("HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
        let (stop,cancel)=mpsc::channel::<()>();
        let worker=std::thread::spawn(move||{
            loop {
                if !matches!(cancel.try_recv(),Err(TryRecvError::Empty)){return false;}
                if let Ok((mut stream,_))=listener.accept() {
                    // Windows 接受的连接继承监听器的非阻塞状态，先等客户端发出请求。
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(12))).unwrap();
                    if !matches!(stream.read(&mut [0;4096]),Ok(n) if n>0){return false;}
                    return stream.write_all(response.as_bytes()).is_ok();
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        (url,move||{drop(stop);worker.join().unwrap()})
    }

    #[test]
    fn direct_weather_success_does_not_depend_on_a_working_proxy(){
        let (url,direct)=local_weather_server(200,"{\"ok\":true}");
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy=format!("http://{}",listener.local_addr().unwrap());drop(listener);
        let result=get_with_proxy(&http_agent_for(None),&url,"天气预报",Some(&proxy));
        let received=direct();
        assert!(result.is_ok(),"失效代理不应阻断可用的直连：{result:?}");
        assert!(received);
    }

    #[test]
    fn direct_weather_default_client_ignores_a_stale_environment_proxy_when_direct_works(){
        let _guard=crate::ui_tests::ENV_LOCK.lock().unwrap_or_else(|error|error.into_inner());
        let (url,worker)=local_weather_server(200,"{\"ok\":true}");
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy=format!("http://{}",listener.local_addr().unwrap());drop(listener);
        let previous=std::env::var_os("HTTPS_PROXY");std::env::set_var("HTTPS_PROXY",proxy);
        let result=get(&http_agent(),&url,"天气预报");
        match previous {Some(value)=>std::env::set_var("HTTPS_PROXY",value),None=>std::env::remove_var("HTTPS_PROXY")}
        assert!(worker());assert_eq!(result.unwrap()["ok"],true);
    }

    #[test]
    fn direct_weather_can_fall_back_to_an_existing_proxy(){
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url=url::Url::parse(&format!("http://{}",listener.local_addr().unwrap())).unwrap();drop(listener);
        let (proxy,worker)=local_weather_server(200,"{\"ok\":true}");
        let result=get_with_proxy(&http_agent_for(None),&url,"天气预报",Some(proxy.as_str()));
        assert!(worker());assert_eq!(result.unwrap()["ok"],true);
    }

    #[test]
    fn direct_weather_does_not_retry_invalid_unauthorized_or_rate_limited_requests_through_a_proxy(){
        for status in [400,401,429] {
            let (url,direct)=local_weather_server(status,"{}");
            let (proxy,fallback)=local_weather_server(200,"{\"ok\":true}");
            let result=get_with_proxy(&http_agent_for(None),&url,"天气预报",Some(proxy.as_str()));
            let direct_received=direct();let proxy_received=fallback();
            assert!(direct_received);assert!(!proxy_received,"服务拒绝或限流后不能通过切换代理重试");
            assert!(result.unwrap_err().contains(&status.to_string()));
        }
    }

    #[test]
    fn direct_weather_keeps_proxy_fallback_for_blocked_or_unavailable_services(){
        for status in [403,503] {
            let (url,direct)=local_weather_server(status,"{}");
            let (proxy,fallback)=local_weather_server(200,"{\"ok\":true}");
            let result=get_with_proxy(&http_agent_for(None),&url,"天气预报",Some(proxy.as_str()));
            assert!(direct());assert!(fallback());
            assert_eq!(result.unwrap()["ok"],true);
        }
    }

    #[test]
    fn direct_weather_uses_backup_location_before_the_proxy_exit(){
        let (primary,first)=local_weather_server(503,"{}");
        let (backup,second)=local_weather_server(200,r#"{"latitude":30.27,"longitude":120.15,"cityName":"杭州","regionName":"浙江","countryName":"中国"}"#);
        let (proxy,third)=local_weather_server(200,r#"{"success":true,"latitude":40.71,"longitude":-74.0,"city":"代理出口"}"#);
        let result=locate_with_sources(&http_agent_for(None),&[(primary.as_str(),false),(backup.as_str(),true)],Some(proxy.as_str()));
        let received=[first(),second(),third()];
        assert_eq!(result.unwrap().label,"杭州");assert_eq!(received,[true,true,false]);
    }

    #[test]
    fn direct_weather_primary_location_success_skips_the_backup(){
        let (primary,first)=local_weather_server(200,r#"{"success":true,"latitude":30.27,"longitude":120.15,"city":"杭州"}"#);
        let (backup,second)=local_weather_server(200,"{}");
        let result=locate_with_sources(&http_agent_for(None),&[(primary.as_str(),false),(backup.as_str(),true)],None);
        let received=[first(),second()];
        assert_eq!(result.unwrap().label,"杭州");assert_eq!(received,[true,false]);
    }

    #[test]
    fn direct_weather_location_keeps_proxy_fallback_after_both_direct_services_fail(){
        let (primary,first)=local_weather_server(503,"{}");
        let (backup,second)=local_weather_server(503,"{}");
        let (proxy,third)=local_weather_server(200,r#"{"success":true,"latitude":30.27,"longitude":120.15,"city":"代理定位"}"#);
        let result=locate_with_sources(&http_agent_for(None),&[(primary.as_str(),false),(backup.as_str(),true)],Some(proxy.as_str()));
        let received=[first(),second(),third()];
        assert_eq!(result.unwrap().label,"代理定位");assert_eq!(received,[true,true,true]);
    }

    #[test]
    fn direct_weather_backup_location_requires_valid_coordinates(){
        let value=json!({"latitude":30.27,"longitude":120.15,"cityName":"杭州","regionName":"浙江","countryName":"中国"});
        let position=parse_location(&value,true).unwrap();
        assert_eq!(position.label,"杭州");assert_eq!(position.region,"浙江");assert_eq!(position.lat,30.27);
        for invalid in [json!({}),json!({"cityName":"杭州","latitude":999,"longitude":120.15}),json!({"cityName":"杭州","latitude":30.27}),
            json!({"latitude":0,"longitude":0,"cityName":"","regionName":"","countryName":""})] {
            assert!(parse_location(&invalid,true).is_err());
        }
        assert!(parse_location(&json!({"success":false,"latitude":30.27,"longitude":120.15,"city":"杭州"}),false).is_err());
    }

    #[test]
    fn regression_weather_proxy_switch_relocates_without_shortening_the_normal_cache(){
        let position=Position{lat:30.0,lon:120.0,label:"杭州".into(),region:String::new()};
        let mut state=State{located:Some((position.clone(),1000)),..Default::default()};
        assert_eq!(state.cached_location("",1100,None,false),Some(position.clone()));
        assert!(state.cached_location("",1100,Some("http://127.0.0.1:7890"),false).is_none(),"开启代理后不能继续使用直连定位");
        state.located=Some((position.clone(),1100));
        assert_eq!(state.cached_location("",1200,Some("http://127.0.0.1:7890"),false),Some(position.clone()));
        assert!(state.cached_location("",1200,None,false).is_none(),"关闭代理后不能保留代理出口的位置");
        state.located=Some((position,1200));
        assert!(state.cached_location("",1200+LOCATE_TTL,None,false).is_none());
    }

    #[test]
    fn regression_weather_manual_refresh_relocates_only_in_automatic_mode(){
        let position=Position{lat:30.0,lon:120.0,label:"杭州".into(),region:String::new()};
        let mut state=State{located:Some((position.clone(),1000)),..Default::default()};
        assert!(state.cached_location("杭州",1100,None,true).is_none());
        assert_eq!(state.cached_location("",1100,None,false),Some(position));
        assert!(state.cached_location("",1100,None,true).is_none(),"手动刷新自动定位时应重新确认网络出口");
    }

    #[test]
    fn manual_relocation_keeps_cooldowns_and_active_requests(){
        let position=Position{lat:30.0,lon:120.0,label:"杭州".into(),region:String::new()};
        let mut state=State{last_city:Some(String::new()),last_start:100.0,located:Some((position,1000)),..Default::default()};
        assert!(!state.refresh_manual("",129.0));assert!(state.located.is_some());
        state.error=Some("旧错误".into());
        assert!(!state.refresh_manual("",219.0));assert!(state.located.is_some());
        state.loading=true;
        assert!(!state.refresh_manual("",1000.0));assert!(state.located.is_some());
    }

    #[test]
    fn weather_requests_use_the_selected_proxy(){
        use std::io::Write;
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let proxy=format!("http://{}",listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let worker=std::thread::spawn(move||{
            let start=std::time::Instant::now();
            while start.elapsed()<Duration::from_secs(3) {
                if let Ok((mut stream,_))=listener.accept() {
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                    let mut request=[0;4096];let n=stream.read(&mut request).unwrap();
                    let request=String::from_utf8_lossy(&request[..n]).into_owned();
                    stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}").unwrap();
                    return request;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("天气请求未到达指定代理");
        });
        let url=url::Url::parse("http://127.0.0.1:1/weather").unwrap();
        let result=get(&http_agent_for(Some(&proxy)),&url,"天气预报");
        let request=worker.join().unwrap();
        assert!(request.starts_with("GET http://127.0.0.1:1/weather "));
        assert_eq!(result.unwrap()["ok"],true);
    }

    #[test]
    fn regression_weather_errors_identify_the_failed_service(){
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url=url::Url::parse(&format!("http://{}",listener.local_addr().unwrap())).unwrap();
        drop(listener);
        let agent=ureq::AgentBuilder::new().try_proxy_from_env(false).timeout(Duration::from_secs(1)).build();
        for service in ["自动定位","城市搜索","天气预报"] {
            let error=get_with_proxy(&agent,&url,service,None).unwrap_err();
            assert!(error.contains(service),"错误需要区分失败环节：{error}");
        }
    }

    #[test]
    fn weather_offline_auto_refresh_backs_off_and_recovers(){
        let mut state=State{last_city:Some(String::new()),last_start:0.0,..Default::default()};
        let now=10_000;
        assert!(state.should_refresh("",200.0,now,true),"无数据时照常刷新");
        for (failures,wait) in [(1,120.0),(2,240.0),(3,480.0),(4,960.0),(5,1800.0),(9,1800.0)] {
            state.failures=failures;state.error=Some("网络不可用".into());
            assert_eq!(state.backoff(),wait);
            assert!(!state.should_refresh("",wait-1.0,now,true),"第 {failures} 次失败后 {wait} 秒内不应自动重试");
            assert!(state.should_refresh("",wait,now,true));
        }
        assert!(state.can_refresh("",120.0),"手动刷新不受自动退避限制");
        let (tx,rx)=mpsc::channel();state.rx=Some((rx,true));state.loading=true;
        tx.send(Ok(Snapshot{position:Some(Position{lat:30.0,lon:120.0,label:"杭州".into(),region:String::new()}),at:now,..Default::default()})).unwrap();
        assert!(state.poll("",true));assert_eq!(state.failures,0);assert_eq!(state.backoff(),0.0);
        assert!(state.located.as_ref().is_some_and(|(p,at)|p.label=="杭州"&&*at==now),"自动定位结果应缓存复用");
        let position=state.snapshot.as_ref().unwrap().position.clone();
        let (tx,rx)=mpsc::channel();state.rx=Some((rx,true));
        tx.send(Ok(Snapshot{position:position.clone(),at:now+LOCATE_TTL+1,..Default::default()})).unwrap();
        assert!(state.poll("",true));assert_eq!(state.located.as_ref().unwrap().1,now+LOCATE_TTL+1);
        let (tx,rx)=mpsc::channel();state.rx=Some((rx,false));
        tx.send(Ok(Snapshot{position,at:now+LOCATE_TTL+900,..Default::default()})).unwrap();
        assert!(state.poll("",true));assert_eq!(state.located.as_ref().unwrap().1,now+LOCATE_TTL+1);
        state.forget_location();assert!(state.located.is_none());
    }

    #[test]
    fn weather_manual_city_requires_a_confirmed_region(){
        let mut state=State::load("杭州",None);
        state.city_input="佛山".into();
        assert_eq!(state.draft_city(),None,"同名地点未确认前不能直接应用搜索文字");
    }

    #[test]
    fn weather_location_mode_keeps_blank_manual_input_separate_from_auto(){
        let position=Position{lat:30.27,lon:120.15,label:"杭州".into(),region:"浙江 · 中国".into()};
        let mut state=State::load("杭州",Some(&position));
        assert!(state.manual_city);assert_eq!(state.draft_city(),Some("杭州"));
        state.city_input="  ".into();assert_eq!(state.draft_city(),None);
        state.manual_city=false;assert_eq!(state.draft_city(),Some(""));
        let mut old=serde_json::to_value(parse("杭州",&sample()).unwrap()).unwrap();
        for day in old["days"].as_array_mut().unwrap(){day.as_object_mut().unwrap().remove("date");}
        let cached:Snapshot=serde_json::from_value(old).unwrap();
        assert!(cached.days.iter().all(|day|day.date.is_empty()),"旧缓存缺少日期时不能猜测日期");
    }

    #[test]
    fn weather_foshan_candidates_include_the_full_city_name_and_require_selection(){
        assert_eq!(city_queries("佛山"),vec!["佛山市","佛山"]);
        assert_eq!(city_queries("佛山市"),vec!["佛山市","佛山"]);
        assert_eq!(city_queries("广州市"),vec!["广州市","广州"],"带「市」也要能搜到只收录简称的城市");
        assert_eq!(city_queries("杭州"),vec!["杭州"]);
        assert_eq!(city_queries("新疆"),vec!["新疆市","新疆","乌鲁木齐"],"地区名查不到时用省会代替");
        assert!(city_queries("新疆维吾尔自治区").contains(&"乌鲁木齐".to_string()));
        assert!(city_queries("广东省").contains(&"广州".to_string()));
        assert_eq!(city_queries("北京"),vec!["北京市","北京"],"直辖市不重复查");assert_eq!(city_queries("津市"),vec!["津市市","津市"]);
        assert_eq!(city_queries("London"),vec!["London"]);
        let candidates:Vec<Position>=city_candidates(&json!({"results":[
            {"name":"佛山","latitude":28.73401,"longitude":98.80612,"admin1":"云南","admin2":"迪庆藏族自治州","country":"中国"},
            {"name":"佛山市","latitude":23.02677,"longitude":113.13148,"admin1":"广东","admin2":"佛山市","country":"中国"},
            {"name":"坏坐标","latitude":999,"longitude":113},
            {"name":"缺坐标"},
            {"name":"佛山沙堤机场","latitude":23.08,"longitude":113.07,"feature_code":"AIRP"}
        ]})).into_iter().map(|(p,_)|p).collect();
        assert_eq!(candidates.len(),2);
        assert_eq!(candidates[0].region,"迪庆藏族自治州 · 云南 · 中国");
        assert_eq!(candidates[1].region,"广东 · 中国");
        assert!(unique_city(candidates.clone(),"佛山").unwrap_err().contains("同名"));
        assert_eq!(unique_city(vec![candidates[1].clone()],"佛山市").unwrap().lat,23.02677);
        assert!(unique_city(vec![],"未知城市").is_err());
        // 完全同名的排前面，其次人口多的；坐标重合的同名地点只留一个。
        let town=Position{lat:28.7,lon:98.8,label:"广州镇".into(),region:"云南".into()};
        let city=Position{lat:23.13,lon:113.26,label:"广州".into(),region:"广东".into()};
        let ranked=rank_cities("广州市",vec![(town.clone(),900_000),(city.clone(),13_000_000),(city.clone(),13_000_000)]);
        assert_eq!(ranked,vec![city,town]);
    }

    #[test]
    fn weather_confirmed_coordinates_survive_restart_and_reject_the_wrong_cache(){
        let selected=Position{lat:23.02677,lon:113.13148,label:"佛山市".into(),region:"广东 · 中国".into()};
        let saved:Position=serde_json::from_str(&serde_json::to_string(&selected).unwrap()).unwrap();
        let state=State::load("佛山市",Some(&saved));
        assert_eq!(state.draft_city(),Some("佛山市"));assert_eq!(state.active_position.as_ref(),Some(&selected));
        let mut old=Snapshot{place:"佛山".into(),code:73,temp:-8.7,..Default::default()};
        assert!(!cache_matches(&old,"佛山市",Some(&selected)),"无坐标的旧中雪缓存不能冒充佛山市天气");
        old.position=Some(Position{lat:28.73401,lon:98.80612,label:"佛山市".into(),region:"云南".into()});
        assert!(!cache_matches(&old,"佛山市",Some(&selected)));
        old.position=Some(selected.clone());assert!(cache_matches(&old,"佛山市",Some(&selected)));
        assert!(!cache_matches(&old,"佛山",None));
    }

    #[test]
    fn weather_same_named_regions_trigger_a_refresh_and_discard_the_previous_response(){
        let first=Position{lat:28.73401,lon:98.80612,label:"佛山".into(),region:"云南".into()};
        let second=Position{lat:30.04572,lon:106.41138,label:"佛山".into(),region:"重庆".into()};
        let (tx,rx)=mpsc::channel();
        let mut state=State{last_city:Some("佛山".into()),last_position:Some(first.clone()),active_position:Some(first),selected_city:Some(second.clone()),city_input:"佛山".into(),manual_city:true,last_start:100.0,rx:Some((rx,false)),..Default::default()};
        assert!(state.can_apply(101.0),"同名但不同地区的选择可以立即应用");
        state.active_position=Some(second);assert!(state.city_changed("佛山"));
        tx.send(Ok(Snapshot{code:73,..Default::default()})).unwrap();assert!(state.poll("佛山",true));assert!(state.snapshot.is_none());
    }

    #[test]
    fn weather_search_ignores_results_for_the_previous_input(){
        let (tx,rx)=mpsc::channel();
        let mut search=CitySearch{query:"佛山".into(),requested:Some("佛山".into()),rx:Some(rx),..Default::default()};
        tx.send(("佛山".into(),Ok(vec![Position{lat:23.0,lon:113.0,label:"佛山市".into(),region:"广东".into()}]))).unwrap();
        search.update("杭州",1.0);assert!(search.results.is_empty());assert!(search.error.is_none());assert_eq!(search.changed_at,1.0);
        search.update(" 杭州 ",1.1);assert_eq!(search.changed_at,1.0,"首尾空格不重置输入防抖");
    }

    #[test]
    fn weather_manual_refresh_respects_success_and_failure_cooldowns(){
        for (error,cooldown) in [(None,30.0),(Some("网络不可用".to_string()),120.0)] {
            let mut state=State {last_start:100.0,last_city:Some("杭州".into()),error,..Default::default()};
            state.refresh("杭州",100.0+cooldown-1.0);
            assert!(!state.loading,"手动刷新也应遵守 {cooldown} 秒请求间隔");
            assert!(state.can_refresh("杭州",100.0+cooldown));
        }
    }

    #[test]
    fn weather_scheduler_stops_when_disabled_and_bounds_retries(){
        let mut state=State::default();
        assert!(state.should_refresh("杭州",0.0,1000,true));
        assert!(!state.should_refresh("杭州",0.0,1000,false));
        state.last_city=Some("杭州".into());state.last_start=0.0;
        assert!(!state.can_refresh("杭州",29.0),"启动时刻为零也必须限流");
        assert!(state.should_refresh("杭州",30.0,1000,true));
        state.error=Some("网络不可用".into());
        assert!(!state.should_refresh("杭州",119.0,1000,true));
        assert!(state.should_refresh("杭州",120.0,1000,true));
        assert!(state.can_refresh("北京",1.0),"确认其他城市后可以立即查询");
        state.loading=true;
        assert!(!state.can_refresh("北京",1000.0),"在途请求结束前不能堆积线程");
        state.loading=false;state.error=None;
        state.snapshot=Some(Snapshot{at:1000,..Default::default()});
        assert!(!state.should_refresh("杭州",1000.0,1000+INTERVAL-1,true));
        assert!(state.should_refresh("杭州",1000.0,1000+INTERVAL,true));
    }

    #[test]
    fn weather_late_results_do_not_restore_disabled_or_changed_locations(){
        for (city,enabled) in [("杭州",false),("北京",true)] {
            let (tx,rx)=mpsc::channel();
            let path=std::env::temp_dir().join(format!("daozai-weather-discard-{}-{enabled}.json",std::process::id()));
            let mut state=State{snapshot:Some(Snapshot{place:"上次天气".into(),..Default::default()}),
                loading:true,last_city:Some("杭州".into()),rx:Some((rx,false)),cache:Some(path.clone()),..Default::default()};
            tx.send(Ok(Snapshot{place:"杭州".into(),..Default::default()})).unwrap();
            assert!(state.poll(city,enabled));
            assert!(!state.loading);
            assert_eq!(state.snapshot.as_ref().unwrap().place,"上次天气");
            assert!(state.error.is_none());assert!(!path.exists(),"丢弃的响应不能落盘");
        }
    }

    #[test]
    fn weather_current_result_updates_the_snapshot_and_clears_errors(){
        let (tx,rx)=mpsc::channel();
        let mut state=State{last_city:Some("杭州".into()),loading:true,rx:Some((rx,false)),error:Some("旧错误".into()),..Default::default()};
        tx.send(Ok(Snapshot{place:"杭州".into(),temp:9.0,..Default::default()})).unwrap();
        assert!(state.poll(" 杭州 ",true));
        assert_eq!(state.snapshot.as_ref().unwrap().temp,9.0);
        assert!(!state.loading && state.error.is_none());assert!(!state.poll("杭州",true));
    }

    fn sample() -> Value {
        json!({
            "current": {"temperature_2m": 9.5, "relative_humidity_2m": 58, "apparent_temperature": 5.6, "is_day": 0, "weather_code": 0, "wind_speed_10m": 13.9},
            "daily": {
                "time": ["2026-11-09", "2026-11-10", "2026-11-11", "2026-11-12"],
                "weather_code": [51, 2, 2, 61],
                "temperature_2m_max": [15.2, 14.5, 17.4, 19.2],
                "temperature_2m_min": [6.8, 4.7, 5.0, 8.2],
                "precipitation_probability_max": [60, 0, 0, 25],
                "sunrise": ["2026-11-09T06:52", "2026-11-10T06:53", "2026-11-11T06:54", "2026-11-12T06:55"],
                "sunset": ["2026-11-09T17:21", "2026-11-10T17:20", "2026-11-11T17:19", "2026-11-12T17:18"]
            }
        })
    }

    #[test]
    fn parses_current_and_four_days() {
        let s = parse("杭州", &sample()).unwrap();
        assert_eq!(s.place, "杭州");
        assert_eq!(s.temp, 9.5);
        assert_eq!(s.feels, Some(5.6));
        assert_eq!(s.humidity, Some(58));
        assert_eq!(s.wind, Some(13.9));
        assert!(!s.day, "is_day=0 应识别为夜间");
        assert_eq!(s.high, Some(15.2));
        assert_eq!(s.low, Some(6.8));
        assert_eq!(s.days.len(), 4);
        assert_eq!(s.days[0].label, "今天");
        assert_eq!(s.days[1].label, "明天");
        assert_eq!(s.days[2].label, "周三");
        assert_eq!(s.days[3].rain, 25);
        assert_eq!(s.sunrise.as_deref(), Some("06:52"), "应截取日出时间的 HH:MM");
        assert_eq!(s.sunset.as_deref(), Some("17:21"));
    }

    #[test]
    fn tolerates_payload_without_sunrise() {
        let s = parse("杭州", &json!({"current": {"temperature_2m": 3.0}, "daily": {"time": ["2026-11-09"]}})).unwrap();
        assert_eq!(s.sunrise, None);
        assert_eq!(s.sunset, None, "旧缓存与新接口都应容忍缺日出日落");
    }

    #[test]
    fn weather_parses_seven_days_and_keeps_older_caches_readable() {
        let mut payload=sample();
        payload["daily"]["time"]=json!(["2026-11-09","2026-11-10","2026-11-11","2026-11-12","2026-11-13","2026-11-14","2026-11-15"]);
        payload["daily"]["temperature_2m_max"]=json!([15,14,17,19,20,21,22]);
        payload["daily"]["temperature_2m_min"]=json!([6,4,5,8,9,10,11]);
        let snapshot=parse("杭州",&payload).unwrap();
        assert_eq!(snapshot.days.len(),7);
        assert_eq!(snapshot.days[6].label,"周日");
        assert_eq!(snapshot.days[6].high,22.0);
        let mut cached=serde_json::to_value(parse("杭州",&sample()).unwrap()).unwrap();
        cached.as_object_mut().unwrap().remove("sun_times");
        let older:Snapshot=serde_json::from_value(cached).unwrap();
        assert_eq!(older.days.len(),4);
        assert_eq!(older.sunrise.as_deref(),Some("06:52"));
        assert!(older.sun_times.is_none());
    }

    #[test]
    fn weather_solar_progress_uses_the_location_timezone_and_actual_day_length() {
        use chrono::TimeZone;
        let mut payload=sample();payload["timezone"]=json!("Asia/Shanghai");
        let times=parse("杭州",&payload).unwrap().sun_times.unwrap();
        assert_eq!(times.sunrise,chrono::Utc.with_ymd_and_hms(2026,11,8,22,52,0).unwrap().timestamp());
        assert_eq!(times.clock(times.midpoint()),"12:06");
        assert_eq!(times.sunset-times.sunrise,10*3600+29*60);
        for (at,expected) in [(times.sunrise,0.0),(times.midpoint(),0.5),(times.sunset,1.0)] {
            assert!((times.progress(at).unwrap()-expected).abs()<0.0001);
        }
        assert!(times.progress(times.sunrise-1).is_none());
        assert!(times.progress(times.sunset+1).is_none());
        assert!(times.progress(times.day_start-1).is_none());
        assert!(times.progress(times.day_end).is_none());
        payload["timezone"]=json!("America/New_York");
        payload["daily"]["time"][0]=json!("2026-11-01");
        payload["daily"]["sunrise"][0]=json!("2026-11-01T06:30");
        payload["daily"]["sunset"][0]=json!("2026-11-01T16:50");
        let times=parse("纽约",&payload).unwrap().sun_times.unwrap();
        assert_eq!(times.day_end-times.day_start,25*3600,"夏令时结束当天有25小时");
        assert_eq!(times.sunrise,chrono::Utc.with_ymd_and_hms(2026,11,1,11,30,0).unwrap().timestamp());
        assert_eq!(times.clock(times.sunrise),"06:30");
    }

    #[test]
    fn weather_missing_or_invalid_solar_times_do_not_invent_progress() {
        for (zone,rise,set) in [(json!("Asia/Shanghai"),Value::Null,Value::Null),(json!("Asia/Shanghai"),json!("2026-11-09T18:00"),json!("2026-11-09T06:00")),(Value::Null,json!("2026-11-09T06:52"),json!("2026-11-09T17:21"))] {
            let mut payload=sample();payload["timezone"]=zone;
            payload["daily"]["sunrise"][0]=rise;payload["daily"]["sunset"][0]=set;
            assert!(parse("当地",&payload).unwrap().sun_times.is_none());
        }
    }

    #[test]
    fn rejects_payload_without_temperature() {
        assert!(parse("杭州", &json!({"daily": {"time": ["2026-11-09"]}})).is_err());
        assert!(parse("杭州", &json!({"current": {"temperature_2m": 3.0}})).is_err(), "没有日预报也不应假装成功");
    }

    #[test]
    fn kind_and_text_follow_wmo_codes() {
        assert_eq!(kind(0, true), Kind::Sun);
        assert_eq!(kind(0, false), Kind::Moon);
        assert_eq!(kind(2, false), Kind::PartlyNight);
        assert_eq!(kind(95, true), Kind::Thunder);
        assert_eq!(kind(75, true), Kind::Snow);
        assert_eq!(kind(73, true), Kind::Snow);
        assert_eq!(kind(97, true), Kind::Thunder);
        assert_eq!(describe(0), "晴");
        assert_eq!(describe(63), "中雨");
        assert_eq!(describe(73), "中雪");
        assert_eq!(describe(53), "毛毛雨");
        assert_eq!(describe(97), "强雷阵雨");
        assert_eq!(describe(200), "多云", "未知代码退回多云");
    }

    #[test]
    fn stale_after_fifteen_minutes() {
        let mut state = State::default();
        assert!(state.stale(0), "还没有数据时应刷新");
        state.snapshot = Some(Snapshot { at: 1_000, ..Default::default() });
        assert!(!state.stale(1_000 + INTERVAL - 1));
        assert!(state.stale(1_000 + INTERVAL));
    }

    #[test]
    fn city_change_triggers_a_new_request() {
        let mut state = State::default();
        assert!(state.city_changed(""), "首次启动应请求一次");
        state.last_city = Some(String::new());
        assert!(!state.city_changed(""), "城市没变就不该重复请求");
        assert!(state.city_changed("杭州"));
        state.last_city = Some("杭州".into());
        assert!(!state.city_changed(" 杭州 "), "首尾空格不应算作换城市");
    }


    #[test]
    #[ignore="按需联网验证主定位不可用时的备用定位与天气"]
    fn weather_backup_live_probe(){
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let unavailable=format!("http://{}",listener.local_addr().unwrap());drop(listener);
        let agent=http_agent();
        let position=locate_with_sources(&agent,&[(unavailable.as_str(),false),("https://free.freeipapi.com/api/v1/json",true)],None).expect("备用定位直连失败");
        let snapshot=fetch_forecast(&agent,position).expect("备用定位后的天气查询失败");
        assert_eq!(snapshot.days.len(),FORECAST_DAYS);
        println!("backup_place={} temp={} forecast_days={}",snapshot.place,snapshot.temp,snapshot.days.len());
    }

    #[test]
    #[ignore="按需联网核验本机定位与天气"]
    fn weather_local_probe(){
        let agent = http_agent();
        let auto = fetch(&agent, "").expect("自动定位失败");
        eprintln!("auto_place={} temp={:.1} code={} sunrise={:?} sunset={:?} days={:?}", auto.place, auto.temp, auto.code, auto.sunrise, auto.sunset,
            auto.days.iter().map(|d| (&d.label, d.high, d.low, d.rain)).collect::<Vec<_>>());
        let candidates=search_cities(&agent,"杭州").expect("城市搜索失败");
        let selected=candidates.iter().find(|p|p.label=="杭州" && p.region.contains("浙江")).expect("缺少浙江杭州候选");
        let named = fetch_at(&agent, "杭州", Some(selected)).expect("按城市查询失败");
        println!("named_place={} temp={:.1}", named.place, named.temp);
    }

    #[test]
    #[ignore="按需联网核验佛山的同名候选与确认坐标后的实际天气"]
    fn weather_foshan_live_probe(){
        let agent=http_agent();let candidates=search_cities(&agent,"佛山").expect("搜索失败");
        assert!(unique_city(candidates.clone(),"佛山").is_err());
        let city=candidates.iter().find(|p|p.label=="佛山市" && p.region.contains("广东")).expect("缺少广东佛山市候选");
        let snapshot=fetch_at(&agent,&city.label,Some(city)).expect("天气查询失败");
        assert_eq!(snapshot.position.as_ref(),Some(city));
        println!("city={} region={} lat={} lon={} temp={} code={} text={} days={}",city.label,city.region,city.lat,city.lon,snapshot.temp,snapshot.code,describe(snapshot.code),snapshot.days.len());
    }

    #[test]
    fn clock_formats_local_time() {
        let text = clock(0);
        assert_eq!(text.len(), 5);
        assert!(text.contains(':'));
        let _ = clock(i64::MAX); // 极端时间只应退化成提示，不应崩溃
    }
}
