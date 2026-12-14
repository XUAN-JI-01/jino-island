//! 和风设置的原生交互与截图；只使用占位凭据和合成天气。
use super::*;
use crate::{weather_source_ui::Provider,settings_theme::SettingsTheme};

fn fixture(theme:SettingsTheme)->H {
    let mut h=H::new();h.app.settings.settings_theme=theme;h.app.settings_tab=12;h.app.open_settings();h.ctx.set_embed_viewports(false);
    h.app.weather.snapshot=Some(crate::weather::Snapshot{place:"杭州".into(),temp:19.0,code:2,day:true,feels:Some(18.0),humidity:Some(58),wind:Some(12.0),high:Some(23.0),low:Some(15.0),at:chrono::Utc::now().timestamp(),..Default::default()});
    h
}

#[test]
fn weather_badge_only_dims_after_repeated_failures_and_old_data(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (provider,interval) in [(Provider::Qweather,crate::qweather::CURRENT_INTERVAL),(Provider::OpenMeteo,crate::weather::INTERVAL)] {
        let mut h=H::new();h.app.weather_source.displayed=provider;
        for (age,failures,gray) in [(interval+900,0,false),(interval*3,0,false),(interval*3,1,false),(interval,2,false),(interval*3,2,true),(interval*3,0,false)] {
            if provider==Provider::Qweather&&failures>0 {continue;}
            h.app.weather.failures=failures;
            let snapshot=crate::weather::Snapshot{place:"广州".into(),temp:23.0,code:2,day:true,at:chrono::Utc::now().timestamp()-age,..Default::default()};
            let output=h.ctx.run(Default::default(),|ctx|{egui::CentralPanel::default().show(ctx,|ui|{
                let c=crate::paint::Card::new(ui,Pos2::ZERO,ui.max_rect());
                let layout=crate::bar_layout::Layout::new(false,0,false,false,false,false,true);
                h.app.paint_pill_weather(&c,100.0,&layout,&snapshot);
                h.app.paint_side_weather(&c,220.0,30.0,&snapshot);
            });});
            let colors:Vec<_>=output.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)if t.galley.text()=="23°"=>Some(t.fallback_color),_=>None}).collect();
            assert_eq!(colors.len(),2,"横向和侧边都应显示温度");
            assert!(colors.iter().all(|c|*c==if gray{crate::theme::GRAY}else{crate::theme::WHITE}),"等待刷新或单次失败时应保持白色，只有连续失败且数据明显过期才变灰：age={age}, failures={failures}");
        }
    }
}

// 通过真实的和风解析与缓存入口准备示例，避免逐帧轮询覆盖手工注入的天气。
fn qweather_data_fixture(h:&mut H){
    let location=crate::qweather::Location{position:crate::weather::Position{lat:30.27,lon:120.15,label:"杭州".into(),region:"浙江省 · 杭州市".into()},timezone:"Asia/Shanghai".into()};
    let today=chrono::Utc::now().with_timezone(&chrono_tz::Asia::Shanghai).date_naive();let now=chrono::Utc::now().timestamp();
    let days:Vec<_>=(0..7).map(|i|{let date=today+chrono::Duration::days(i);serde_json::json!({"forecastStartTime":format!("{date}T00:00+08:00"),"astro":{"sunrise":format!("{date}T06:23+08:00"),"sunset":format!("{date}T17:05+08:00")},"temperatureMax":{"value":23-i,"unit":"°C"},"temperatureMin":{"value":15-i/2,"unit":"°C"},"daytime":{"condition":{"code":"101"},"precipitation":{"probability":0.2}},"nighttime":{"precipitation":{"probability":0.3}}})}).collect();
    let credit=serde_json::json!({"attributions":["https://developer.qweather.com/attribution.html"]});
    let cache=serde_json::json!({"host":"example.re.qweatherapi.com","location":location,"current_at":now,"daily_at":now,"current":{"validTime":chrono::Utc::now().to_rfc3339(),"temperature":{"value":19,"unit":"°C"},"feelsLike":{"value":18,"unit":"°C"},"condition":{"code":"101","text":"多云"},"humidity":0.58,"wind":{"speed":{"value":3.333333,"unit":"m/s"}},"metadata":credit},"daily":{"days":days,"metadata":credit}});
    let dir=crate::model::config_dir();std::fs::create_dir_all(&dir).unwrap();std::fs::write(dir.join("qweather-cache.json"),serde_json::to_vec(&cache).unwrap()).unwrap();
    let source=&mut h.app.weather_source;source.displayed=Provider::Qweather;source.selected=Provider::Qweather;source.config.host="example.re.qweatherapi.com".into();source.config.location=Some(location.clone());source.config.saved=vec![location.clone()];source.host=source.config.host.clone();source.picked=Some(location.clone());
    source.client=Some(crate::qweather::Client::new(&source.config.host,"fake-test-key",std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true))).unwrap());source.runtime.reset(&source.config.host,Some(location));h.app.weather.snapshot=source.runtime.snapshot();
}

fn draw(h:&mut H,events:Vec<egui::Event>,size:Vec2,scale:f32)->(egui::FullOutput,Vec<(egui::ViewportId,egui::FullOutput)>){
    let children=std::sync::Arc::new(Mutex::new(Vec::new()));let capture=children.clone();h.t+=0.02;let time=h.t;let tutorial_open=h.app.weather_source.tutorial_open;
    egui::Context::set_immediate_viewport_renderer(move|ctx,mut viewport|{
        let id=viewport.ids.this;
        let tutorial=id==egui::ViewportId::from_hash_of("daozai-weather-tutorial");
        let raw=egui::RawInput{viewport_id:id,screen_rect:Some(Rect::from_min_size(Pos2::ZERO,if tutorial{egui::vec2(820.0,680.0)}else{size})),time:Some(time),
            events:if tutorial==tutorial_open{events.clone()}else{vec![]},viewports:std::iter::once((id,egui::ViewportInfo{native_pixels_per_point:Some(scale),..Default::default()})).collect(),..Default::default()};
        let out=ctx.run(raw,|ctx|(viewport.viewport_ui_cb)(ctx));capture.lock().unwrap().push((id,out));
    });
    let root=h.ctx.run(egui::RawInput{time:Some(time),..Default::default()},|ctx|h.app.settings_ui(ctx,false));
    let child_frames=std::mem::take(&mut *children.lock().unwrap());
    h.shapes=child_frames.iter().find(|(id,_)|*id==egui::ViewportId::from_hash_of("daozai-settings")).unwrap().1.shapes.clone();
    (root,child_frames)
}

fn click(h:&mut H,label:&str){
    let point=h.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t)if t.galley.text()==label=>Some(t.visual_bounding_rect().center()),_=>None}).unwrap_or_else(||panic!("未找到控件：{label}"));
    for pressed in [true,false]{draw(h,vec![egui::Event::PointerMoved(point),egui::Event::PointerButton{pos:point,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],egui::vec2(740.0,1100.0),1.0);}
}

#[test]
fn qweather_verified_connection_is_prominent_and_cities_have_dropdown_controls(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=fixture(SettingsTheme::Dark);h.app.weather_source.selected=Provider::Qweather;h.app.weather_source.mock_verified();
    for _ in 0..3{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}
    let texts:Vec<_>=h.shapes.iter().filter_map(|s|if let egui::Shape::Text(t)=&s.shape{Some(t.galley.text())}else{None}).collect();
    assert!(texts.contains(&"连接测试通过"),"成功状态应明确显示在配置区");
    assert!(texts.contains(&"不限省份"),"省份应有可直接选择的下拉列表");
    assert!(texts.contains(&"添加城市"),"保存城市应有独立入口");
}

fn district(name:&str,index:usize)->crate::qweather::Location {
    crate::qweather::Location{position:crate::weather::Position{lat:30.42+index as f64*0.01,lon:119.99,label:name.into(),region:"浙江省 · 杭州市".into()},timezone:"Asia/Shanghai".into()}
}

#[test]
fn qweather_five_saved_cities_are_independent_selectable_and_removable(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=fixture(SettingsTheme::Dark);
    h.app.weather_source.selected=Provider::Qweather;h.app.weather_source.mock_verified();
    h.app.settings.weather_saved=vec![district("默认来源城市",0).position];let original=h.app.settings.weather_saved.clone();
    let locations:Vec<_>=["余杭","临平","富阳","临安","桐庐"].iter().enumerate().map(|(i,n)|district(n,i)).collect();
    for location in &locations{h.app.weather_source.mock_choose_city(location.clone());h.app.qweather_add_city();}
    assert_eq!(h.app.weather_source.config.saved.len(),5);assert!(h.app.weather_source.displayed==Provider::OpenMeteo,"添加城市不能自动切换来源");
    h.app.weather_source.mock_choose_city(locations[0].clone());h.app.qweather_add_city();assert_eq!(h.app.weather_source.config.saved.len(),5,"同一城市不能重复保存");
    h.app.weather_source.mock_choose_city(district("建德",6));h.app.qweather_add_city();assert_eq!(h.app.weather_source.config.saved.len(),5,"第六个城市不能绕过上限");
    assert_eq!(h.app.settings.weather_saved,original);assert_eq!(crate::qweather::Config::load().saved.len(),5);
    h.app.weather_source.mock_choose_city(locations[0].clone());
    for _ in 0..3{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}click(&mut h,"保存并启用");assert!(h.app.weather_source.displayed==Provider::Qweather);
    h.app.qweather_select_location(locations[3].clone());assert!(h.app.weather_source.config.location.as_ref()==Some(&locations[3]));
    h.app.qweather_remove_city(&locations[1]);assert!(h.app.weather_source.config.location.as_ref()==Some(&locations[3]));
    h.app.qweather_remove_city(&locations[3]);assert!(h.app.weather_source.config.location.as_ref()==Some(&locations[0]),"删除当前城市后应切换到剩余城市");
    for location in h.app.weather_source.config.saved.clone(){h.app.qweather_remove_city(&location);}
    assert!(h.app.weather_source.config.saved.is_empty()&&h.app.weather_source.config.location.is_none());h.app.weather_tick();assert!(h.app.weather.snapshot.is_none());assert!(h.app.weather.error.as_ref().unwrap().contains("先选择"));
    h.app.weather_source.mock_choose_city(locations[0].clone());h.app.qweather_add_city();assert!(h.app.weather_source.config.location.is_none()&&h.app.weather_source.picked.is_none(),"添加城市不能冒充已经切换到该城市");
    h.app.qweather_select_location(locations[0].clone());assert!(h.app.weather_source.config.location.as_ref()==Some(&locations[0]));
    assert_eq!(h.app.settings.weather_saved,original);
}

#[test]
fn qweather_city_dropdown_supports_fuzzy_input_keyboard_selection_and_add(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=fixture(SettingsTheme::Dark);
    h.app.weather_source.selected=Provider::Qweather;h.app.weather_source.mock_verified();
    for _ in 0..3{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}
    click(&mut h,"不限省份");for _ in 0..3{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}
    let point=h.shapes.iter().find_map(|s|if let egui::Shape::Text(t)=&s.shape{(t.galley.text()=="北京").then(||t.visual_bounding_rect().center())}else{None}).expect("省份下拉应显示候选");
    for frame in 0..25{let mut events=vec![egui::Event::PointerMoved(point)];if frame==0{events.push(egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.0,-120.0),modifiers:Default::default()});}draw(&mut h,events,egui::vec2(740.0,1100.0),1.0);}
    click(&mut h,"浙江");assert_eq!(h.app.weather_source.province,"浙江");
    click(&mut h,"输入城市、县或区名称");
    draw(&mut h,vec![egui::Event::Text("杭".into())],egui::vec2(740.0,1100.0),1.0);
    for _ in 0..26{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}
    let candidates=vec![district("杭州",0),district("余杭",1),district("临平",2)];h.app.weather_source.mock_search_results(candidates.clone());
    for _ in 0..2{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}
    assert!(h.ctx.memory(|m|m.is_popup_open(egui::Id::new("qweather-city-options"))));
    assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)if t.galley.text()=="杭州")),"模糊输入应显示匹配候选");
    let key=|key|egui::Event::Key{key,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()};
    draw(&mut h,vec![egui::Event::Ime(egui::ImeEvent::Enabled),key(egui::Key::ArrowDown)],egui::vec2(740.0,1100.0),1.0);
    draw(&mut h,vec![egui::Event::Ime(egui::ImeEvent::Disabled),key(egui::Key::Enter)],egui::vec2(740.0,1100.0),1.0);
    assert_eq!(h.app.weather_source.query,"杭","输入法选词不能选中城市");
    draw(&mut h,vec![key(egui::Key::ArrowDown)],egui::vec2(740.0,1100.0),1.0);
    draw(&mut h,vec![key(egui::Key::Enter)],egui::vec2(740.0,1100.0),1.0);
    assert_eq!(h.app.weather_source.query,"余杭");
    draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);click(&mut h,"添加城市");assert!(h.app.weather_source.config.saved.contains(&candidates[1]));
    assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)if t.galley.text()=="连接测试通过")),"搜索和添加不能覆盖连接成功状态");
}

#[test]
fn qweather_draft_hides_default_cities_requires_validation_and_can_collapse_without_hiding_cities(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for theme in [SettingsTheme::Dark,SettingsTheme::Light]{
        let mut h=fixture(theme);let settings=format!("{:?}",h.app.settings);
        for _ in 0..3{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}
        click(&mut h,"和风天气");
        assert!(h.app.weather_source.selected==Provider::Qweather&&h.app.weather_source.displayed==Provider::OpenMeteo);
        let text=|h:&H|h.shapes.iter().filter_map(|s|if let egui::Shape::Text(t)=&s.shape{Some(t.galley.text().to_string())}else{None}).collect::<Vec<_>>().join("\n");
        assert!(!text(&h).contains("19°")&&!text(&h).contains("杭州"),"和风草稿不应混入默认源数据");
        assert!(text(&h).contains("先填写 Host / Key"));
        h.app.weather_source.host="https://not-official.invalid".into();h.app.weather_source.key="frontend-placeholder".into();
        click(&mut h,"测试连接");assert!(h.app.weather_source.message.unwrap().1);
        click(&mut h,"保存并启用");assert!(h.app.weather_source.displayed==Provider::OpenMeteo);
        click(&mut h,"免费额度详情");for _ in 0..12 {draw(&mut h,vec![],egui::vec2(740.,1100.),1.);}assert!(text(&h).contains("50,000"));assert!(!text(&h).contains("840")&&!text(&h).contains("预估"));
        click(&mut h,"收起");assert!(!h.app.weather_source.config_open);draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);
        assert!(!text(&h).lines().any(|line|line=="API Host"));assert!(text(&h).contains("和风城市")&&text(&h).contains("保存并启用"));
        click(&mut h,"展开");assert!(h.app.weather_source.config_open);
        assert!(!text(&h).contains("frontend-placeholder"));assert_eq!(format!("{:?}",h.app.settings),settings);
        h.app.settings.save();let saved=std::fs::read_to_string(crate::model::config_dir().join("settings.txt")).unwrap();assert!(!saved.contains("frontend-placeholder"));
        click(&mut h,"配置教程 ↗");assert!(h.app.weather_source.tutorial_open);
        let (_,children)=draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);assert!(children.iter().any(|(id,_)|*id==egui::ViewportId::from_hash_of("daozai-weather-tutorial")));
        for (page, heading) in ["按模式选择权限","复制分配给你的域名","核对测试结果","怎样读懂用量"].into_iter().enumerate() {
            h.app.weather_source.tutorial_page=page;
            let (_,children)=draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.);
            let help=&children.iter().find(|(id,_)|*id==egui::ViewportId::from_hash_of("daozai-weather-tutorial")).unwrap().1;
            assert!(help.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==heading)), "{heading}");
            assert!(!help.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("frontend-placeholder"))));
        }
        h.app.weather_source.close();assert!(h.app.weather_source.key.is_empty());assert!(!h.app.weather_source.tutorial_open);
    }
}

#[test]
fn qweather_apply_switches_only_after_validation_and_module_switch_controls_source_and_resident(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=fixture(SettingsTheme::Dark);
    h.app.weather_source.selected=Provider::Qweather;h.app.weather_source.config_open=false;
    h.app.weather_source.mock_verified();
    for _ in 0..3{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}
    click(&mut h,"保存并启用");assert!(h.app.weather_source.displayed==Provider::Qweather);assert!(h.app.weather.snapshot.is_none(),"切换后立即清除默认源天气");
    assert!(h.app.settings.weather_saved.is_empty(),"和风城市不能写进默认源列表");assert_eq!(h.app.weather_source.config.saved[0].position.label,"余杭");
    h.app.weather.snapshot=Some(crate::weather::Snapshot{place:"余杭".into(),..Default::default()});h.app.settings.show_weather=true;
    assert!(h.app.weather_pill().is_some());h.app.settings.show_weather=false;assert!(h.app.weather_pill().is_none());h.app.settings.show_weather=true;
    h.app.settings.visible_pages[8]=false;h.app.weather_tick();assert!(h.app.weather_pill().is_none());assert!(!h.app.weather_source.client.as_ref().unwrap().gate.load(std::sync::atomic::Ordering::SeqCst));
    h.app.settings.visible_pages[8]=true;h.app.weather_tick();assert!(h.app.weather_source.client.as_ref().unwrap().gate.load(std::sync::atomic::Ordering::SeqCst));
    h.app.weather_source.selected=Provider::OpenMeteo;for _ in 0..3{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}
    click(&mut h,"应用 Open-Meteo");assert!(h.app.weather_source.displayed==Provider::OpenMeteo);
}

#[test]
fn qweather_configuration_site_opens_developer_console(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for theme in [SettingsTheme::Dark,SettingsTheme::Light]{
        let mut h=fixture(theme);h.app.weather_source.selected=Provider::Qweather;
        for _ in 0..3{draw(&mut h,vec![],egui::vec2(740.0,1100.0),1.0);}
        let website=h.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t)if t.galley.text()=="配置网站 ↗"=>Some(t.visual_bounding_rect().center()),_=>None}).expect("配置标题旁应有控制台入口");
        let mut opened=None;
        for pressed in [true,false]{
            let (root,children)=draw(&mut h,vec![egui::Event::PointerMoved(website),egui::Event::PointerButton{pos:website,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}],egui::vec2(740.0,1100.0),1.0);
            for out in std::iter::once(root).chain(children.into_iter().map(|(_,out)|out)){
                opened=out.platform_output.commands.into_iter().find_map(|command|if let egui::OutputCommand::OpenUrl(url)=command{Some(url.url)}else{None}).or(opened);
            }
        }
        assert_eq!(opened,Some("https://console.qweather.com/".into()),"配置网站应打开开发者控制台");
    }
}

#[test]
fn qweather_source_card_shows_account_free_quota_separately_from_local_usage(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=fixture(SettingsTheme::Dark);qweather_data_fixture(&mut h);h.app.weather_source.config_open=false;
    for _ in 0..3{draw(&mut h,vec![],egui::vec2(740.0,1200.0),1.0);}
    let rendered_quota=|h:&H| h.shapes.iter().filter_map(|s|match &s.shape {
        egui::Shape::Text(t) if s.clip_rect.intersects(t.visual_bounding_rect())=>Some(t.galley.text()), _=>None
    }).collect::<Vec<_>>().join("\n");
    let mut text=rendered_quota(&h);
    for step in 0..18 {
        let mouse=egui::Event::PointerMoved(Pos2::new(490.0,990.0));
        let mut events=vec![mouse];
        if step==0 {events.push(egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.0,-360.0),modifiers:Default::default()});}
        draw(&mut h,events,egui::vec2(740.0,1200.0),1.0);
        text.push_str(&rendered_quota(&h));
    }
    assert!(text.contains("本机本月已请求")&&text.contains("免费额度 50,000 次"),"应可在天气页滚动查看本机用量和账号额度");assert!(text.contains("本机今日已请求") && text.contains("/ 5,000") && text.contains("/ 1,000") && text.contains("2027 年 2 月 1 日"));
}

#[test]
fn qweather_forecast_credit_opens_the_provider_site(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.pet=false;qweather_data_fixture(&mut h);
    h.app.show_page(8);h.hover(H::local(300.0,60.0),1.0);
    assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)if t.galley.text()=="QWeather")));
    assert!(h.app.weather.snapshot.as_ref().is_some_and(|s|s.days.len()==7),"检查署名时必须实际显示和风数据");
    assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)if t.galley.text().starts_with("预报 "))),"预报需标明自己的更新时间");
    let point=h.ctx.read_response(egui::Id::new(("card",true,"weather-source"))).unwrap().rect.center();
    h.click(point);assert!(h.cmds.contains(&crate::app::Cmd::OpenUrl("https://www.qweather.com/".into())));assert_eq!(h.app.page(),8);
}

#[test]
#[ignore="按需导出和风配置、离线教程和署名的原生界面"]
fn qweather_frontend_gallery(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let dest=std::path::PathBuf::from(std::env::var_os("DAOZAI_QWEATHER_PREVIEW_DIR").expect("需指定预览目录"));std::fs::create_dir_all(&dest).unwrap();
    for (name,dark,size) in [("weather-source-cards-dark",true,egui::vec2(500.0,86.0)),("weather-source-cards-light",false,egui::vec2(500.0,86.0)),("weather-source-cards-compact",true,egui::vec2(350.0,86.0))]{
        let mut h=H::new();h.ctx.set_visuals(if dark{egui::Visuals::dark()}else{egui::Visuals::light()});h.ctx.set_pixels_per_point(2.0);
        let mut raster=crate::preview_raster::Raster::new((size.x*2.0)as usize,(size.y*2.0)as usize);
        for _ in 0..4 {
            h.t+=0.02;
            let out=h.ctx.run(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,size)),time:Some(h.t),..Default::default()},|ctx|{
                egui::CentralPanel::default().frame(egui::Frame::new().fill(if dark{egui::Color32::from_rgb(25,25,28)}else{egui::Color32::from_rgb(245,246,248)}).inner_margin(10)).show(ctx,|ui|{
                    ui.visuals_mut().override_text_color=Some(if dark{egui::Color32::WHITE}else{egui::Color32::from_rgb(30,34,41)});
                    let width=(ui.available_width()-ui.spacing().item_spacing.x)/2.0;
                    ui.horizontal(|ui|{for provider in [Provider::OpenMeteo,Provider::Qweather]{crate::weather_source_ui::provider_option(ui,provider,provider==Provider::Qweather,width);}});
                });
            });
            raster.update_textures(&out.textures_delta);raster.buf.fill([0.0,0.0,0.0,1.0]);raster.draw(&h.ctx.tessellate(out.shapes,out.pixels_per_point),out.pixels_per_point);raster.free_textures(&out.textures_delta);
        }
        let mut rgba=Vec::new();raster.to_rgba8(&mut rgba);image::save_buffer(dest.join(format!("{name}.png")),&rgba,(size.x*2.0)as u32,(size.y*2.0)as u32,image::ColorType::Rgba8).unwrap();
    }
    for (name,theme,size,help,end) in [
        ("qweather-dark",SettingsTheme::Dark,egui::vec2(740.0,840.0),false,false),
        ("qweather-light",SettingsTheme::Light,egui::vec2(740.0,840.0),false,false),
        ("qweather-collapsed",SettingsTheme::Dark,egui::vec2(690.0,700.0),false,false),
        ("qweather-ready-dark",SettingsTheme::Dark,egui::vec2(740.0,850.0),false,false),
        ("qweather-ready-light",SettingsTheme::Light,egui::vec2(740.0,850.0),false,false),
        ("qweather-city-picker-dark",SettingsTheme::Dark,egui::vec2(740.0,950.0),false,false),
        ("qweather-city-picker-light",SettingsTheme::Light,egui::vec2(740.0,950.0),false,false),
        ("qweather-five-cities",SettingsTheme::Dark,egui::vec2(740.0,1250.0),false,false),
        ("qweather-small",SettingsTheme::Dark,egui::vec2(600.0,450.0),false,false),
        ("qweather-default",SettingsTheme::Dark,egui::vec2(690.0,560.0),false,false),
        ("qweather-guide-key",SettingsTheme::Light,egui::vec2(740.,1100.),true,false),
        ("qweather-guide-connect",SettingsTheme::Dark,egui::vec2(740.,1100.),true,false),
        ("qweather-guide-quota",SettingsTheme::Light,egui::vec2(820.,1610.),false,false),
        ("qweather-hybrid",SettingsTheme::Light,egui::vec2(820.,835.),false,false),
        ("qweather-guide-mode",SettingsTheme::Dark,egui::vec2(740.0,1100.0),true,false),
        ("qweather-guide-usage",SettingsTheme::Light,egui::vec2(740.0,1100.0),true,true),
    ]{
        let mut h=fixture(theme);h.app.weather_source.selected=Provider::Qweather;
        h.app.weather_source.host="example.xy.qweatherapi.com".into();h.app.weather_source.key="frontend-placeholder".into();
        h.app.weather_source.tutorial_page=match name {"qweather-guide-key"=>1,"qweather-guide-connect"=>2,"qweather-guide-usage"=>3,_=>0};
        h.app.weather_source.hybrid=name=="qweather-hybrid";
        h.app.weather_source.tutorial_open=help;h.app.weather_source.config_open=name!="qweather-collapsed";
        if name.contains("ready")||name.contains("city-picker"){
            h.app.weather_source.mock_verified();h.app.weather_source.config_open=false;
            h.app.weather_source.config.saved=vec![district("富阳",3),district("临安",4)];h.app.weather_source.picked=Some(district("富阳",3));
        }
        if name.contains("city-picker"){
            h.app.weather_source.province="浙江".into();h.app.weather_source.query="杭".into();h.app.weather_source.mock_search_results(vec![district("杭州",0),district("余杭",1),district("临平",2)]);
            h.ctx.memory_mut(|m|m.open_popup(egui::Id::new("qweather-city-options")));
        }
        if name=="qweather-guide-quota" {
            qweather_data_fixture(&mut h);h.app.weather_source.key.clear();h.app.weather_source.config_open=false;
            h.app.weather_source.hybrid=true;h.app.weather_source.config.hybrid=true;
        }
        if name=="qweather-five-cities" {
            qweather_data_fixture(&mut h);h.app.weather_source.key.clear();h.app.weather_source.config_open=false;
            let current=h.app.weather_source.config.location.clone().unwrap();h.app.weather_source.config.saved=vec![current,district("余杭",1),district("临平",2),district("富阳",3),district("临安",4)];
        }
        let canvas=if help{egui::vec2(820.0,680.0)}else{size};let scale=1.5;
        let mut raster=crate::preview_raster::Raster::new((canvas.x*scale)as usize,(canvas.y*scale)as usize);
        let frames=if end{45}else{4};
        for frame in 0..frames{
            let mut events=if end{vec![egui::Event::PointerMoved(Pos2::new(400.0,400.0))]}else{vec![]};
            if end&&frame==2{events.push(egui::Event::MouseWheel{unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.0,-10000.0),modifiers:Default::default()});}
            let (root,children)=draw(&mut h,events,size,scale);raster.update_textures(&root.textures_delta);
            for (_,out) in &children{raster.update_textures(&out.textures_delta);}
            let id=egui::ViewportId::from_hash_of(if help{"daozai-weather-tutorial"}else{"daozai-settings"});
            let out=&children.iter().find(|(child,_)|*child==id).unwrap().1;
            if frame==frames-1{
                raster.buf.fill([0.10,0.10,0.11,1.0]);raster.draw(&h.ctx.tessellate(out.shapes.clone(),out.pixels_per_point),out.pixels_per_point);
                let mut rgba=Vec::new();raster.to_rgba8(&mut rgba);image::save_buffer(dest.join(format!("{name}.png")),&rgba,(canvas.x*scale)as u32,(canvas.y*scale)as u32,image::ColorType::Rgba8).unwrap();
                for shape in &out.shapes{if let egui::Shape::Text(text)=&shape.shape {
                    let rect=text.visual_bounding_rect();if shape.clip_rect.contains(rect.center()) {assert!(rect.left()>=-1.0&&rect.right()<=canvas.x+1.0,"窗口内文字不能横向溢出：{}",text.galley.text());}
                }}
            }
            for (_,out) in &children{raster.free_textures(&out.textures_delta);}
        }
    }
    let mut h=H::new();h.app.settings.pet=false;qweather_data_fixture(&mut h);
    h.app.show_page(8);let mut raster=feature_raster();
    shoot_feature(&mut h,&mut raster,&dest,"qweather-attribution",90,Some(H::local(180.0,185.0)),&chrono::Local::now().format("%Y-%m-%d").to_string());
}

#[test]
fn market_123_settings_and_live_trial(){
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=fixture(SettingsTheme::Dark);
    h.app.settings.dabai.atmosphere.pack=2;
    assert!(!h.app.new_year(),"旧配色不能映射成新皮肤");
    let size=egui::vec2(740.,1100.);
    let mut raster=crate::preview_raster::Raster::new(740,1100);
    let mut visit=|h:&mut H,tab:usize,name:&str|{
        let id=egui::ViewportId::from_hash_of("daozai-settings");
        h.app.settings_tab=tab;
        for frame in 0..5{
            let (outer,windows)=draw(h,vec![],size,1.);
            raster.update_textures(&outer.textures_delta);
            for (_,w) in &windows{raster.update_textures(&w.textures_delta);}
            if frame!=4{continue;}
            let out=&windows.iter().find(|(wid,_)|*wid==id).unwrap().1;
            if let Some(dest)=std::env::var_os("JINO_STATUS_SHOTS"){
                let atlas=h.ctx.fonts(|f|f.image());
                raster.update_textures(&egui::TexturesDelta{set:vec![(egui::TextureId::Managed(0),egui::epaint::ImageDelta::full(atlas,egui::TextureOptions::LINEAR))],free:vec![]});
                raster.buf.fill([0.,0.,0.,1.]);
                raster.draw(&h.ctx.tessellate(out.shapes.clone(),1.),1.);
                let mut bytes=Vec::new();raster.to_rgba8(&mut bytes);
                image::save_buffer(std::path::Path::new(&dest).join(format!("{name}.png")),&bytes,740,1100,image::ColorType::Rgba8).unwrap();
            }
        }
    };
    let texts=|h:&H|h.shapes.iter().filter_map(|s|if let egui::Shape::Text(t)=&s.shape{Some(t.galley.text().to_string())}else{None}).collect::<Vec<_>>();
    visit(&mut h,crate::extras::SETTINGS_TAB_MARKET,"market123");
    assert!(texts(&h).iter().any(|s|s=="瑞羊迎春"));
    click(&mut h,"试用 30 秒");
    assert_eq!(h.app.settings.dabai.atmosphere.pack,2);
    assert!(h.app.atmosphere.trial.is_some());
    draw(&mut h,vec![],size,1.);
    click(&mut h,"应用皮肤");
    assert!(h.app.new_year() && h.app.atmosphere.trial.is_none());
    assert_eq!(crate::model::Settings::load().dabai.atmosphere.pack,crate::atmosphere::NEW_YEAR);
    draw(&mut h,vec![],size,1.);
    click(&mut h,"恢复原主题");
    assert!(!h.app.new_year());
    visit(&mut h,13,"appearance123");
    let labels=texts(&h);
    assert_eq!(labels.iter().filter(|s|*s=="简洁模式").count(),1);
    assert!(!labels.iter().any(|s|matches!(s.as_str(),"演示下载"|"演示消息光效"|"新年桌面"|"潮汐蓝"|"暮杏"|"竹影")));
    visit(&mut h,12,"weather123");
    assert!(texts(&h).iter().any(|s|s=="支持天气预警播报"));
}

#[test]
fn qweather_combined_routes_the_selected_position_and_keeps_manual_city() {
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=fixture(SettingsTheme::Dark);
    h.app.settings.weather_city="厦门".into();
    h.app.weather_source.selected=Provider::Qweather;
    h.app.weather_source.hybrid=true;
    h.app.weather_source.mock_verified();
    for _ in 0..3 {draw(&mut h,vec![],egui::vec2(740.,1100.),1.);}
    click(&mut h,"保存并启用");
    assert!(h.app.weather_source.displayed==Provider::Qweather);
    assert!(h.app.weather_source.forecast_provider()==Provider::OpenMeteo);
    assert_eq!(h.app.weather_source.forecast_city("厦门"),"余杭");
    let second=district("临平",2);
    h.app.qweather_select_location(second.clone());
    assert_eq!(h.app.weather_source.forecast_city("厦门"),"临平");
    assert_eq!(h.app.settings.weather_city,"厦门");
    assert!(h.app.weather.snapshot.is_none());
    h.app.qweather_remove_city(&second);
    assert_eq!(h.app.weather_source.forecast_city("厦门"),"余杭");
    let first=h.app.weather_source.config.location.clone().unwrap();
    h.app.qweather_remove_city(&first);
    assert!(h.app.weather_source.forecast_provider()==Provider::Qweather);
    assert!(h.app.weather_source.hybrid_location().is_none());
    h.app.weather_tick();
    assert!(h.app.weather.snapshot.is_none());
}

#[test]
fn home_preview_124(){
 let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
 let mut h=fixture(SettingsTheme::Dark);
 h.app.settings.island_shape=crate::model::IslandShape::Pill;
 h.app.settings.dabai.atmosphere.overview=Some(true);
 h.app.settings.dabai.home_widgets=vec![8,4,1,0];
 h.app.settings.visible_pages.fill(true);
 h.app.settings_tab=crate::extras::SETTINGS_TAB_HOME;
 let size=egui::vec2(740.,1100.);
 for _ in 0..4{draw(&mut h,vec![],size,1.);}
 click(&mut h,"自由排列");assert!(!h.app.overview_mode());
 for _ in 0..3{draw(&mut h,vec![],size,1.);}
 let at=h.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t)if t.galley.text()=="天气" && t.visual_bounding_rect().left()>210.=>Some(t.visual_bounding_rect().center()),_=>None}).unwrap();
 let send=|h:&mut H,pos:Pos2,pressed:Option<bool>|{
    let mut events=vec![egui::Event::PointerMoved(pos)];
    if let Some(pressed)=pressed{events.push(egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()});}
    draw(h,events,size,1.);
 };
 send(&mut h,at,Some(true));send(&mut h,at+egui::vec2(40.,20.),None);send(&mut h,at+egui::vec2(125.,45.),None);send(&mut h,at+egui::vec2(125.,45.),Some(false));
 assert!(h.app.settings.dabai.home_tile_positions.contains_key(&8),"no weather move at {at:?} tab {}",h.app.settings_tab);
 assert_eq!(crate::model::Settings::load().dabai.home_tile_positions,h.app.settings.dabai.home_tile_positions);
 click(&mut h,"信息概览");assert!(h.app.overview_mode());
 let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS")else{return};
 for (name,w,scale) in [("clipboard-settings",845.,1.),("shelf-settings",845.,1.),("home-fixed",805.,1.),("home-library",805.,1.),("home-adjust",805.,1.),("home-small",705.,1.25),("tools",840.,1.),("tools-guide",740.,1.),("tools-small",705.,1.25),("jimeng-list",842.,1.),("jimeng-add",842.,1.)]{
  let size=egui::vec2(w,980.);
  let (width,height)=((w*scale)as usize,(size.y*scale)as usize);
  let mut raster=crate::preview_raster::Raster::new(width,height);

  let mut h=fixture(SettingsTheme::Dark);
  h.app.settings.island_shape=crate::model::IslandShape::Pill;
  h.app.settings.dabai.atmosphere.overview=Some(matches!(name,"home-fixed"|"home-library"));
  h.app.settings.dabai.home_widgets=vec![8,4,1,0];
  h.app.settings.visible_pages.fill(true);
  h.app.settings_tab=match name{"clipboard-settings"=>crate::extras::SETTINGS_TAB_CLIPBOARD,"shelf-settings"=>5,n if n.starts_with("tools")=>19,_=>crate::extras::SETTINGS_TAB_HOME};
  h.app.settings.dabai.agent=true;h.app.settings.dabai.atmosphere.access.mcp=true;
  h.app.desk.connections=Some(vec![(crate::agent_bridge::Agent::Claude,crate::capsule_desk::Connection::Unreadable),(crate::agent_bridge::Agent::Codex,crate::capsule_desk::Connection::Configured),(crate::agent_bridge::Agent::WorkBuddy,crate::capsule_desk::Connection::Configured),(crate::agent_bridge::Agent::Kimi,crate::capsule_desk::Connection::Missing),(crate::agent_bridge::Agent::Doubao,crate::capsule_desk::Connection::Manual)]);
  h.app.desk.hook_sources.push(crate::agent_bridge::Agent::WorkBuddy);
  if name.starts_with("jimeng"){
    h.app.settings_tab=11;
    h.app.settings.dabai.jimeng_enabled=true;h.app.settings.dabai.jimeng_pinned=true;
    h.app.dabai.jimeng.balance=Some(749.);
    h.app.quota.config.accounts.clear();
    for (label,n) in [("工作室",12.56),("个人创作",2048.)]{
       let id=label.to_string();
       h.app.quota.config.accounts.push(crate::quota::Account{id:id.clone(),alias:id.clone(),provider:crate::quota::Provider::Jimeng,source:Default::default(),slot:None,enabled:true,pinned:true});
       h.app.quota.rows.insert(id,Ok(crate::jimeng::profiles::snapshot(n)));
    }
    h.app.quota.provider=crate::quota::Provider::Jimeng;
    h.app.quota.connect_open=name=="jimeng-add";
    if !h.app.quota.connect_open{h.app.quota.detail_account=Some("工作室".into());}
  }
  for frame in 0..12{
    let mut events=vec![];
    let target=match name{"tools-guide"=>Some("连接教程"),"home-library"=>Some("添加组件"),_=>None};
    if let Some(label)=target.filter(|_|matches!(frame,3|4)){
       let pos=h.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.visual_bounding_rect().center()),_=>None}).unwrap();
       events.push(egui::Event::PointerMoved(pos));
       events.push(egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed:frame==3,modifiers:Default::default()});
    }
    let (root,children)=draw(&mut h,events,size,scale);raster.update_textures(&root.textures_delta);
    for (_,out) in &children{raster.update_textures(&out.textures_delta);}
    let out=&children.iter().find(|(child,_)|*child==egui::ViewportId::from_hash_of("daozai-settings")).unwrap().1;
    if frame==11{
       raster.buf.fill([0.10,0.10,0.11,1.0]);raster.draw(&h.ctx.tessellate(out.shapes.clone(),out.pixels_per_point),out.pixels_per_point);
       let mut rgba=Vec::new();raster.to_rgba8(&mut rgba);image::save_buffer(std::path::Path::new(&dir).join(format!("{name}.png")),&rgba,width as u32,height as u32,image::ColorType::Rgba8).unwrap();
    }
  }
 }
}
