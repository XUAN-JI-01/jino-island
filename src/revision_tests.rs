#[test]
fn capsule_desk_release_source_circles_and_privacy_grip() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.skin=crate::model::Skin::GlassDark;
    h.app.settings.settings_theme=crate::settings_theme::SettingsTheme::Dark;
    h.app.settings.notifications=true;
    h.app.settings.wechat_notifications=true;
    h.app.settings.dabai.inbox_qq=Some(true);
    h.app.settings.visible_pages[crate::app::BLUETOOTH_PAGE]=true;
    let mouse=crate::bt::Device{id:"test-mouse".into(),name:"AJAZZ AJ179 V2 MAX".into(),kind:crate::bt::DeviceKind::Mouse,battery:Some(67),..Default::default()};
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    let win=Rect::from_min_size(Pos2::ZERO,Vec2::new(WIN_W,WIN_H));
    for (client,name) in [(crate::messenger::Messenger::Wechat,"微信"),(crate::messenger::Messenger::Qq,"QQ"),(crate::messenger::Messenger::Wechat,"微信")] {
        h.app.desk.add(name,"示例联系人","测试通知",Target::Windows{client:Some(client),unread:None,app_id:String::new(),chat:String::new()},false);
    }
    h.app.desk.add("邮件","示例发件人","测试邮件",Target::Mail("demo".into(),1),false);
    h.app.desk.pending=None;
    assert_eq!(h.app.desk.unread_sources().iter().map(|s|s.count).collect::<Vec<_>>(),[2,1,1]);
    h.app.dabai.privacy.enabled(h.app.settings.dabai.privacy_mask(),&h.ctx);
    h.app.dabai.privacy.bits.store(crate::privacy_activity::CAMERA|crate::privacy_activity::MICROPHONE|crate::privacy_activity::LOCATION,std::sync::atomic::Ordering::Release);
    let render=|h:&mut H,raster:&mut crate::preview_raster::Raster,events:Vec<egui::Event>,cursor:Option<Pos2>,file:Option<&str>|{
        h.t+=1.0/60.0;let mut geometry=None;
        let out=h.ctx.run(egui::RawInput{time:Some(h.t),screen_rect:Some(win),events,focused:true,..Default::default()},|ctx|{
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx,|ui|{
                geometry=Some(h.app.frame(ui,win,&Env{t:h.t,cursor,clock:"12:05:00".into(),today:"2026-12-03".into(),date:"12月3日 周四".into(),
                    bt:vec![mouse.clone()],bt_ready:true,..Default::default()}));
            });
        });
        let geometry=geometry.unwrap();
        if let Some(name)=file {
            use crate::dabai::IndicatorKind;
            let strip=name=="release-grip.png";
            let card=name=="release-card-indicators.png";
            let diameter=if strip{5.0}else{7.0};
            let panel=h.app.island_rect(win,h.app.w.pos,h.app.h.pos);
            let order=if card {IndicatorKind::VERTICAL} else {IndicatorKind::HORIZONTAL};
            let points=order.map(|kind|out.shapes.iter().find_map(|item|match &item.shape{
                egui::Shape::Circle(dot) if dot.fill==h.app.settings.dabai.indicator_colors.color(kind) &&
                    ((dot.radius*2.0+dot.stroke.width)-diameter).abs()<0.1 && item.clip_rect.contains(dot.center)=>Some(dot.center),
                _=>None,
            }).unwrap_or_else(||panic!("{name}: signal {kind:?} missing from painted frame")));
            let span=if strip{8.0}else{12.0};
            let delta=if card{egui::vec2(0.0,span)}else{egui::vec2(span,0.0)};
            assert!(points.windows(2).all(|pair|(pair[1]-pair[0]-delta).length()<0.15),"{name}: {points:?}");
            let close=|a:f32,b:f32|assert!((a-b).abs()<0.22,"{name}: {a} should match {b}");
            let gap=if strip{5.0}else if card{12.0}else{10.0};
            close(panel.left()-points[3].x-diameter/2.0,gap);
            close((points[0].y+points[3].y)/2.0,panel.center().y-if card{8.0}else{0.0});
            assert!(points.iter().all(|p|geometry.region.contains(*p)));
            if strip {
                assert!(geometry.source_hits.is_empty());
            }else{
                let source=geometry.source_hits[0];
                close(source.width(),if card{28.0}else{(panel.height()-4.).min(26.)});
                close(source.left()-panel.right(),if card{6.0}else{12.0});
                if card {close(source.top()-panel.top(),4.0);} else {close(source.center().y,panel.center().y);}
                for pair in geometry.source_hits.windows(2){
                    let dist=if card{pair[1].top()-pair[0].bottom()}else{pair[1].left()-pair[0].right()};
                    close(dist,10.0);
                }
            }
        }
        raster.update_textures(&out.textures_delta);
        if let (Some(name),Some(dir))=(file,std::env::var_os("CAPSULE_DESK_SHOTS")){
            raster.buf.fill([0.;4]);raster.draw(&h.ctx.tessellate(out.shapes,1.0),1.0);
            let bytes=transparent_rgba(raster);
            image::save_buffer(std::path::Path::new(&dir).join(name),&bytes,WIN_W as u32,WIN_H as u32,image::ColorType::Rgba8).unwrap();
        }
        geometry
    };
    for _ in 0..100 {render(&mut h,&mut raster,vec![],None,None);}
    let out=render(&mut h,&mut raster,vec![],None,Some("release-circles.png"));
    assert_eq!(out.source_hits.len(),3);
    for (i,r) in out.source_hits.iter().enumerate() {
        assert!((r.width()-r.height()).abs()<0.01);
        for other in out.source_hits.iter().skip(i+1){assert!(!r.expand(2.0).intersects(*other));}
    }
    let point=out.source_hits[1].center();
    let button=|pressed|egui::Event::PointerButton{pos:point,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
    render(&mut h,&mut raster,vec![egui::Event::PointerMoved(point),button(true)],Some(point),None);
    render(&mut h,&mut raster,vec![button(false)],Some(point),None);
    let selected=h.app.desk.selected.unwrap();
    assert_eq!(h.app.desk.inbox.iter().find(|m|m.id==selected).unwrap().source,"QQ");
    assert_eq!(h.app.desk.unread_sources().len(),2);
    h.app.desk.add("QQ","另一条会话","测试通知二",Target::Windows{client:Some(crate::messenger::Messenger::Qq),unread:None,app_id:String::new(),chat:String::new()},false);
    h.app.desk.pending=None;
    h.app.choose_tab(&crate::dabai::Tab::Page(crate::app::BLUETOOTH_PAGE));
    h.app.show_page(crate::app::BLUETOOTH_PAGE);
    for _ in 0..95{render(&mut h,&mut raster,vec![],None,None);}
    let card=render(&mut h,&mut raster,vec![],None,Some("release-card-indicators.png"));
    assert!(h.app.open);assert_eq!(card.source_hits.len(),3);
    let last=card.source_hits[2].center();
    let tap=|pressed|egui::Event::PointerButton{pos:last,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
    render(&mut h,&mut raster,vec![egui::Event::PointerMoved(last),tap(true)],Some(last),None);
    render(&mut h,&mut raster,vec![tap(false)],Some(last),None);
    assert_eq!(h.app.desk.view,View::Messages);
    assert_eq!(h.app.desk.inbox.iter().find(|m|Some(m.id)==h.app.desk.selected).unwrap().source,"QQ");
    h.app.settings.minimal=true;
    for _ in 0..430{render(&mut h,&mut raster,vec![],None,None);}
    let grip=render(&mut h,&mut raster,vec![],None,Some("release-grip.png"));
    assert!(grip.source_hits.is_empty());assert!(!h.app.open);
    h.app.desk.source=None;h.app.desk.read_all_messages();
    assert!(h.app.desk.unread_sources().is_empty());
    h.frame(vec![]);
    let red=h.app.settings.dabai.indicator_colors.color(crate::dabai::IndicatorKind::Unread);
    assert!(!h.shapes.iter().any(|item|matches!(&item.shape,egui::Shape::Circle(dot) if dot.fill==red && dot.radius<4.0)));
    h.app.settings.minimal=false;
    for index in 0..24 {
        let name=format!("消息来源 {index}");
        h.app.desk.add(&name,"测试联系人","测试通知",Target::Windows{
            client:None,unread:None,app_id:format!("fixture.{index}"),chat:String::new(),
        },false);
    }
    h.app.desk.pending=None;
    for _ in 0..120{render(&mut h,&mut raster,vec![],None,None);}
    let crowded=render(&mut h,&mut raster,vec![],None,None);
    let before=h.app.desk.unread_sources().len();
    assert!(crowded.source_hits.len()<before);
    let overflow=crowded.source_hits.last().unwrap().center();
    let click=|pressed|egui::Event::PointerButton{pos:overflow,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
    render(&mut h,&mut raster,vec![egui::Event::PointerMoved(overflow),click(true)],Some(overflow),None);
    render(&mut h,&mut raster,vec![click(false)],Some(overflow),None);
    assert_eq!(h.app.desk.view,View::Messages);
    assert!(h.app.open && h.app.desk.selected.is_none() && h.app.desk.source.is_none());
    assert_eq!(h.app.desk.unread_sources().len(),before);
}

#[test]
fn capsule_desk_release_pages_in_native_renderer(){
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.skin=crate::model::Skin::GlassDark;h.app.settings.glass_blur=true;
    h.app.settings.settings_theme=crate::settings_theme::SettingsTheme::Dark;
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    h.app.settings.show_performance=true;
    h.app.settings.visible_pages[crate::app::PERFORMANCE_PAGE]=true;
    h.app.settings.dabai.jimeng_enabled=true;h.app.dabai.jimeng.last=Some(std::time::Instant::now());
    h.app.dabai.jimeng.selected=true;h.app.dabai.jimeng.balance=Some(2927.0);h.app.dabai.jimeng.checked="17:49".into();
    h.app.reveal_unread();
    h.app.settings.dabai.payroll=serde_json::from_value(serde_json::json!({"monthly":17600.,"start":"00:00","end":"23:59","days":[true,true,true,true,true,true,true],"breaks":[],"payday":10})).unwrap();
    for (page,file) in [(6,"release-quota.png"),(7,"release-calendar.png"),(9,"release-performance.png"),(crate::app::PAYROLL_PAGE,"salary-native.png")]{
        h.app.show_page(page);capture(&mut h,&mut raster,file);
        assert_eq!(h.app.page(),page);
    }
    assert!(!h.app.toolbar(true).contains(&crate::dabai::Tab::Page(5)));
}
#[test]
fn capsule_desk_keyboard_hud_and_pet_gestures() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.notifications=true;h.app.settings.input_language_hud=true;
    h.app.settings.skin=crate::model::Skin::GlassDark;
    h.app.settings.pet=true;h.app.settings.minimal=false;
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    for (title,body,file) in [("键盘输入语言","英语","keyboard-language.png"),("大写锁定","已开启","keyboard-caps.png"),
        ("小键盘锁定","已开启","keyboard-num.png"),("小键盘锁定","已关闭","keyboard-num-off.png")] {
        h.app.alert(title,body,5,false);
        capture_at(&mut h,&mut raster,file,None);
        let active=h.app.notice.as_ref().expect("keyboard notice");
        assert_eq!(active.title,title);
        assert_eq!((h.app.w.target,h.app.h.target),(crate::extras::KEYBOARD_HUD_WIDTH+h.app.pet_space(),crate::app::BAR_H));
        assert!((h.app.h.pos-crate::app::BAR_H).abs()<0.25);
        assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(body))));
        for _ in 0..190{h.frame(vec![]);}
    }
    let point=h.ctx.read_response(egui::Id::new(("card",true,"dabai-pet-touch"))).unwrap().rect.center();
    h.click(point);assert!(!h.app.open);assert_eq!(h.app.face_index(),3);
    h.click(point);assert!(!h.app.open);assert_eq!(h.app.face_index(),20);
    capture_at(&mut h,&mut raster,"pet-heart.png",None);
    h.app.pet.state=crate::pet::PetState::Sleeping;h.app.touch_dabai(false);
    assert_eq!(h.app.face_index(),1);assert!(h.app.pet.waking_until>h.t);
    h.hover(point,3.2);assert!(h.app.open,"ordinary hover still opens the capsule");
}

#[test]
fn capsule_desk_foreground_matches_visible_pages_and_explicit_messages() {
    use crate::dabai::Tab;
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    for (exe,title,tab) in [("WeChat.exe","",Tab::Messages),("spotify.exe","",Tab::Page(0)),
        ("msedge.exe","即梦 AI",Tab::Page(6)),("WindowsTerminal.exe","Claude Code",Tab::Agent),
        ("explorer.exe","Downloads",Tab::Page(3))] {
        assert_eq!(App::foreground_tab(exe,title),Some(tab));
    }
    assert_eq!(App::foreground_tab("notepad.exe","notes"),None);
    h.app.settings.visible_pages[0]=true;
    h.app.dabai.foreground=Some(Tab::Page(0));
    h.app.open_context_page();
    assert_eq!(h.app.desk.view,View::Original); assert_eq!(h.app.page,0);
    h.app.dabai.foreground=None;h.app.open_context_page();
    assert_eq!(h.app.dabai.last_tab,Some(Tab::Page(0)));
    h.app.dabai.foreground=Some(Tab::Agent);
    h.app.desk.add("飞书","测试","消息",target(),false);
    let id=h.app.desk.inbox[0].id;h.app.desk.message_focus=Some(id);h.app.open_context_page();
    assert_eq!(h.app.desk.selected,Some(id));assert_eq!(h.app.desk.view,View::Messages);
}

#[test]
fn capsule_desk_indicators_share_centerline_and_keep_content_clear() {
    use crate::{activity_indicators::{layout,Form},model::Dock,privacy_activity::{CAMERA,MICROPHONE,LOCATION}};
    let mut settings=crate::dabai::Preferences::default();
    let screen=Rect::from_min_size(Pos2::ZERO,egui::vec2(450.0,300.0));
    let body=Rect::from_min_size(egui::pos2(100.0,0.0),egui::vec2(180.0,32.0));
    assert_eq!(settings.privacy_mask(),CAMERA|MICROPHONE|LOCATION);
    settings.mic_light=false;
    let geometry=layout(body,body,screen,Dock::Top,Form::Capsule,false,settings.privacy_mask(),1.0,2);
    let points=geometry.lights().collect::<Vec<_>>();
    assert_eq!(points.len(),2);
    assert!(points.iter().all(|p| (p.bounds.center().y-body.center().y).abs()<0.01 && !p.bounds.intersects(body)));
    assert!(!points[0].bounds.intersects(points[1].bounds));
    settings.privacy_lights=false;
    assert_eq!(layout(body,body,screen,Dock::Top,Form::Capsule,true,settings.privacy_mask(),1.0,2).lights().count(),1);
}

#[test]
fn capsule_desk_quota_strip_reacts_to_add_hide_remove_without_restart() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.dabai.agent=true;h.app.settings.dabai.quota=true;
    h.app.dabai.foreground=Some(crate::dabai::Tab::Agent);
    h.app.choose_tab(&crate::dabai::Tab::Agent);h.app.reveal_unread();
    h.hover(Pos2::new(WIN_W/2.0,12.0),1.0);
    h.app.quota.config.accounts.clear();
    let id=h.app.quota.config.connect_workbuddy("demo".into(),"测试余额".into());
    let visible=|h:&H|h.shapes.iter().any(|shape|matches!(&shape.shape,egui::Shape::Text(t) if t.galley.text().contains("测试余额")));
    h.frame(vec![]);assert!(visible(&h));
    h.app.settings.dabai.hidden_agent_quotas.push(id.clone());h.app.settings.save();
    h.frame(vec![]);assert!(!visible(&h));
    assert!(crate::model::Settings::load().dabai.hidden_agent_quotas.contains(&id));
    h.app.settings.dabai.hidden_agent_quotas.clear();h.frame(vec![]);assert!(visible(&h));
    h.app.quota.config.accounts.retain(|a|a.id!=id);h.frame(vec![]);assert!(!visible(&h));
}

#[test]
fn capsule_desk_hover_selects_the_account_under_the_pointer() {
    use crate::{bar_layout, dabai::Tab, quota::{Account, Provider, Snapshot, Window}};
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.visible_pages[6]=true;
    h.app.settings.show_clock=true;
    h.app.settings.skin=crate::model::Skin::GlassDark;
    h.app.settings.settings_theme=crate::settings_theme::SettingsTheme::Dark;
    h.app.settings.visible_pages[0]=true;
    h.media=crate::smtc::NowPlaying{title:"示例歌曲".into(),artist:"示例音乐人".into(),source:"Spotify.exe".into(),playing:true,playback_type:crate::smtc::MediaKind::Music,..Default::default()};
    h.app.settings.dabai.jimeng_enabled=true;
    h.app.settings.dabai.jimeng_pinned=true;
    h.app.dabai.jimeng.last=Some(Instant::now());
    h.app.dabai.jimeng.balance=Some(1053.0);
    h.app.dabai.jimeng.checked="09:41".into();
    for (id,provider) in [("Codex",Provider::Codex),("WorkBuddy",Provider::WorkBuddy)] {
        h.app.quota.config.accounts.push(Account{id:id.into(),provider,alias:id.into(),source:Default::default(),slot:None,enabled:true,pinned:true});
        let now=chrono::Utc::now().timestamp();
        let snapshot=if provider==Provider::Codex {Snapshot{plan:"Plus".into(),at:now,windows:vec![
            Window{label:"5 小时".into(),seconds:Some(18_000),remaining:79.0,reset:Some(now+4500),amount:None},
            Window{label:"本周".into(),seconds:Some(604_800),remaining:53.0,reset:Some(now+259200),amount:None}],..Default::default()}}
            else{crate::quota::workbuddy::parse(&serde_json::json!({"code":0,"data":{"Packages":[{"CycleRemainCapacity":3331.61}],
                "CreditGroups":[{"Kind":"plan_base","CycleRemainCapacity":3000},{"Kind":"benefit","CycleRemainCapacity":331.61}]}})).unwrap()};
        h.app.quota.rows.insert(id.into(),Ok(snapshot));
    }
    let win=Rect::from_min_size(Pos2::ZERO,egui::vec2(WIN_W,WIN_H));
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    h.app.reveal_unread();h.app.show_page(6);
    capture(&mut h,&mut raster,"");
    for (slot,page,source,shot) in [
        (bar_layout::CLOCK,1,None,None),
        (bar_layout::MUSIC,0,None,None),
        (bar_layout::quota_slot(0),6,Some("Codex"),Some("v13-codex.png")),
        (bar_layout::quota_slot(1),6,Some("WorkBuddy"),Some("v13-workbuddy.png")),
        (bar_layout::quota_slot(2),6,Some("@jimeng"),Some("v13-jimeng.png"))] {
        h.hover(Pos2::new(1.0,WIN_H-2.0),5.0);
        assert!(!h.app.open,"resident slot {slot} should be closed before testing hover");
        if slot==bar_layout::CLOCK {
            h.app.settings.show_performance=true;h.app.settings.visible_pages[9]=true;
            h.app.settings.performance_bar=crate::performance::BarStyle::Gauges;
            h.app.performance.latest.cpu=Some(7.0);h.app.performance.latest.gpu=Some(1.0);h.app.performance.latest.memory=Some((53,100));
            capture_at(&mut h,&mut raster,"resident-readouts.png",None);
            let numbers=["1.1k","3.3k","7%","1%","53%"].map(|expected|h.shapes.iter().find_map(|s|match &s.shape{
                egui::Shape::Text(t) if t.galley.text()==expected=>Some((t.visual_bounding_rect().center().y,t.galley.job.sections[0].format.font_id.clone())),_=>None
            }).unwrap_or_else(||panic!("missing compact readout {expected}")));
            for (cy,font) in &numbers{assert!((cy-numbers[0].0).abs()<0.8);assert_eq!(font,&numbers[0].1);}
        }
        let layout=h.app.resident.current();
        let pointer=Pos2::new(WIN_W/2.0+layout.x[slot].expect("visible bar item")*h.app.resident_fit(),12.0);
        assert_eq!(h.app.resident_target(pointer,win),Some((Tab::Page(page),source.map(str::to_owned))));
        h.hover(pointer,0.8);
        assert!(h.app.open);assert_eq!(h.app.page(),page);
        if slot==bar_layout::CLOCK{capture(&mut h,&mut raster,"focus-toolbar.png");}
        if let Some(name)=shot {
            assert_eq!(h.app.dabai.jimeng.selected,source==Some("@jimeng"));
            if !h.app.dabai.jimeng.selected {assert_eq!(Some(h.app.quota.config.selected.as_str()),source);}
            h.frame(vec![egui::Event::PointerGone]);
            let atlas=h.ctx.fonts(|f|f.image());
            raster.update_textures(&egui::TexturesDelta{set:vec![(egui::TextureId::Managed(0),egui::epaint::ImageDelta::full(atlas,egui::TextureOptions::LINEAR))],free:vec![]});
            capture(&mut h,&mut raster,name);
        }
    }
    let all=h.app.toolbar(true);
    assert_eq!(all.iter().filter(|t|**t==Tab::Page(10)).count(),1);
    for (agent,id,project,stage,task) in [(Agent::Codex,"example-layout","桌面胶囊",Stage::Running,"调整常驻栏间距"),
        (Agent::Claude,"example-review","主题设计",Stage::Waiting,"等待确认配色"),
        (Agent::WorkBuddy,"example-assets","发布素材",Stage::Complete,"图标已整理")] {
        let mut delivery=event(agent,id,stage,task).0;
        delivery.event.workspace=project.into();
        h.app.desk.receive(delivery,false);
    }
    h.app.choose_tab(&Tab::Agent);h.app.reveal_unread();
    capture(&mut h,&mut raster,"v13-overview.png");
}

#[test]
fn capsule_desk_swipe_and_compose_from_the_conversation(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.notification_preview=true;h.app.settings.notifications=true;
    h.app.settings.skin=crate::model::Skin::GlassDark;h.app.settings.island_shape=crate::model::IslandShape::Pill;
    let id="00112233-4455-4677-8899-aabbccddeeff";
    for (turn,body) in [("one","第一条演示回复"),("two","第二条演示回复")]{
        let mut d=event(Agent::Codex,id,Stage::Complete,"").0;
        d.event.reply=crate::agent_reply::ReplyText::new(body,Some(turn));h.app.desk.receive(d,false);
    }
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    capture(&mut h,&mut raster,"");
    let point=h.shapes.iter().find_map(|s|match &s.shape{
        egui::Shape::Text(t) if t.galley.text()=="第二条演示回复"=>Some(t.visual_bounding_rect().center()),_=>None}).unwrap();
    let start=point+egui::vec2(70.,0.);
    h.cursor=Some(start);h.frame(vec![egui::Event::PointerMoved(start)]);
    let button=|pos,pressed|egui::Event::PointerButton{pos,pressed,button:egui::PointerButton::Primary,modifiers:Default::default()};
    h.frame(vec![button(start,true)]);h.cursor=Some(point);h.frame(vec![egui::Event::PointerMoved(point)]);h.frame(vec![button(point,false)]);
    for _ in 0..12{h.frame(vec![]);}
    h.click_text("删除");h.frame(vec![]);
    assert_eq!(h.app.desk.replies.len(),1);assert_eq!(h.app.desk.replies[0].text,"第一条演示回复");
    h.click_text("回复");h.frame(vec![]);
    let draft=h.app.desk.composer.as_ref().expect("composer opened in-place");
    assert_eq!((draft.agent,draft.id.as_str()),(Agent::Codex,id));assert!(h.app.is_editing());
    h.frame(vec![egui::Event::Text("测试草稿".into())]);
    assert_eq!(h.app.desk.composer.as_ref().unwrap().draft,"测试草稿");assert!(h.app.desk.sending.is_none());
}

#[test]
fn capsule_desk_late_body_read_clear_and_distinct_toasts(){
    for (client,key) in [(crate::messenger::Messenger::Wechat,"微信"),(crate::messenger::Messenger::DingTalk,"钉钉")]{
        let target=||Target::Windows{app_id:key.into(),client:Some(client),unread:None,chat:String::new()};
        let mut desk=Desk::default();
        desk.add_message(key,"","",target(),true,false,Some((10,71)));
        let id=desk.inbox[0].id;desk.mark_read(id);
        desk.add_message(key,"示例联系人","第一行\n第二行",target(),false,false,Some((10,71)));
        assert_eq!(desk.inbox[0].id,id);assert!(!desk.inbox[0].unread);assert!(!desk.inbox[0].generic);
        desk.add_message(key,"示例联系人","第一行\n第二行",target(),false,false,Some((11,72)));
        assert_eq!(desk.inbox.len(),2);assert!(desk.inbox[0].unread);
        desk.clear_inbox();
        desk.add_message(key,"示例联系人","第一行\n第二行",target(),false,false,Some((10,71)));
        assert!(desk.inbox.is_empty() && desk.pending.is_none());
        desk.add_message(key,"隐藏","私密",target(),false,false,Some((12,73)));
        desk.add_message(key,"隐藏","晚到的正文",target(),false,false,Some((12,73)));
        assert!(!desk.inbox[0].generic);
    }
}

#[test]
fn capsule_desk_reply_history_deletes_locally_and_keeps_provider_identity(){
    let mut desk=Desk::default();
    for (agent,turn,text) in [(Agent::Codex,"1","第一条"),(Agent::Codex,"2","第二条"),(Agent::Claude,"3","其他来源")]{
        let mut delivery=event(agent,"thread-a",Stage::Complete,"").0;
        delivery.event.reply=crate::agent_reply::ReplyText::new(text,Some(turn));
        desk.receive(delivery,false);
    }
    assert_eq!((desk.sessions.len(),desk.replies.len(),desk.reply_queue.len()),(2,3,2));
    let id=desk.replies.iter().find(|r|r.text=="第一条").unwrap().id;
    desk.dismiss_reply(id);
    let mut replay=event(Agent::Codex,"thread-a",Stage::Complete,"").0;
    replay.event.reply=crate::agent_reply::ReplyText::new("第一条",Some("1"));desk.receive(replay,false);
    assert_eq!(desk.replies.len(),2);
    desk.dismiss_thread(Agent::Codex,"thread-a");
    assert_eq!(desk.sessions.len(),1);assert!(desk.replies.iter().all(|r|r.agent==Agent::Claude));
}

#[test]
fn capsule_desk_each_system_overlay_keeps_resting_capsule_height(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.notifications=true;h.app.settings.pet=false;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;h.app.settings.minimal=false;
    for title in ["系统音量","大写锁定","小键盘锁定","键盘输入语言","网络连接","电源已连接","已切换电池供电","蓝牙设备"] {
        h.app.alert(title,"86%",5,false);
        for _ in 0..32{h.frame(vec![]);}
        assert!((h.app.h.target-crate::app::BAR_H).abs()<0.01,"{title}");
        assert!((h.app.h.pos-crate::app::BAR_H).abs()<0.25,"{title}");
    }
}

#[test]
fn capsule_desk_old_page_order_recovers_one_wireless_page() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    let dir=std::path::PathBuf::from(std::env::var_os("DAOZAI_DATA_DIR").unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.txt"),"page_order=1,0,2,3,4,6,7,8,9,10,10\n").unwrap();
    h.app.settings=crate::model::Settings::load();
    let sorted=&h.app.settings.page_order;
    assert_eq!(&sorted[..2],&[1,0]);
    for i in 0..sorted.len(){assert_eq!(sorted.iter().filter(|&&p|p==i).count(),1);}
    let all=h.app.toolbar(true);
    assert_eq!(all.iter().filter(|t|**t==crate::dabai::Tab::Page(10)).count(),1);
}

#[test]
fn capsule_desk_new_reply_reads_ai_content_independently_of_chat_privacy() {
    use crate::{agent_reply::ReplyText, dabai::Tab};
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.notifications=true;
    h.app.settings.notification_preview=true;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.skin=crate::model::Skin::GlassDark;
    h.app.settings.settings_theme=crate::settings_theme::SettingsTheme::Dark;
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    let send=|h:&mut H,body:&str,turn:&str|{
        let mut d=event(Agent::Codex,"example-review",Stage::Complete,"").0;
        d.event.reply=ReplyText::new(body,Some(turn));
        h.app.desk.receive(d,false);
    };
    let painted=|h:&H,needle:&str|h.shapes.iter().any(|item|matches!(&item.shape,
        egui::Shape::Text(t) if t.galley.text().contains(needle)));
    let body="两处调整已完成。\n\n常驻栏的积分与性能读数已对齐，展开后可以查看完整积分。\n\n日历和列表已经移到左上角，新增日程在右侧。";
    assert!(!h.app.open);
    send(&mut h,body,"first");
    capture(&mut h,&mut raster,"agent-reply.png");
    assert!(h.app.open && painted(&h,"新增日程在右侧"));
    send(&mut h,body,"first");
    assert_eq!(h.app.desk.replies.len(),1);
    assert!(h.app.desk.reply_queue.is_empty());
    h.click_text("‹ 会话");h.frame(vec![]);
    assert!(h.app.desk.reply_selected.is_none());
    h.click_text("Jino的小岛");h.frame(vec![]);
    assert_eq!(h.app.desk.test_jump.take(),Some((Agent::Codex,"example-review".into())));
    assert!(h.app.desk.reply_selected.is_none());
    h.click_text("1 条回复");h.frame(vec![]);
    assert!(painted(&h,"新增日程在右侧"));
    h.app.choose_tab(&Tab::Page(1));
    h.app.settings.notification_preview=false;
    send(&mut h,"示例主对话的最终答复可以直接阅读。","second");
    capture(&mut h,&mut raster,"");
    assert!(painted(&h,"最终答复可以直接阅读"));
    h.app.choose_tab(&Tab::Page(1));
    h.app.settings.dabai.reply_popup=false;
    send(&mut h,"保存在会话里的第三条回复。","third");
    h.frame(vec![]);assert!(h.app.desk.reply_selected.is_none());
    assert!(h.app.desk.replies[0].text.contains("第三条"));
}

#[test]
fn capsule_desk_strip_wakes_to_resident_then_waits_for_new_hover() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for mode in ["manual", "timed", "browser", "click"] {
        let mut h = H::new();
        h.app.settings.pet = false;
        h.app.settings.minimal = mode == "manual";
        h.app.settings.dabai.auto_edge = mode != "manual";
        h.app.settings.browser_minimal = mode == "browser";
        h.app.settings.dabai.click_only = mode == "click";
        h.app.settings.dabai.edge_delay = 5;
        h.app.settings.dabai.dwell = 0.65;
        h.browser_at_top = Some(mode == "browser");
        let away = Pos2::new(1.0,WIN_H-2.0);
        h.hover(away, 6.2);
        assert!(h.app.effective_minimal(), "{mode}: strip");
        let center = h.hit.center();
        if mode == "click" {
            h.hover(center, 1.2);
            assert!(h.app.effective_minimal(), "click-only strip ignored hover");
            h.click(center);
        }
        h.hover(center, 0.46);
        assert!(!h.app.open && !h.app.effective_minimal(), "{mode}: resident must be visible first");
        assert!((h.app.h.pos-crate::app::BAR_H).abs()<2.0, "{mode}: actual resident geometry {}",h.app.h.pos);
        h.hover(away, 0.8);
        assert!(!h.app.open, "{mode}: pointer departure cancels the card");
        h.hover(away, 6.2);
        let center=h.hit.center();
        if mode == "click" { h.click(center); }
        h.hover(center, 0.52);
        assert!(!h.app.open, "{mode}: dwell starts after the resident materializes");
        h.hover(center, 1.1);
        assert!(h.app.open, "{mode}: continued hover reaches the card");
        assert_eq!(h.app.desk.view,crate::capsule_desk::View::Home,"{mode}: stationary strip hover should open Home");
    }
}

#[test]
fn capsule_desk_source_disabled_dismisses_pending_detail_and_badge() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.notifications=true;
    h.app.settings.wechat_notifications=true;
    h.frame(vec![]);
    let target=Target::Windows{client:Some(crate::messenger::Messenger::Wechat),unread:None,app_id:String::new(),chat:String::new()};
    h.app.desk.add("微信","","",target.clone(),true);
    let id=h.app.desk.inbox[0].id;
    h.app.desk.pending=None;
    h.app.desk.select_message(id);
    h.app.desk.add("微信","设计小组","原型已更新",target.clone(),false);
    assert_eq!(h.app.desk.inbox.len(),1);
    assert_eq!(h.app.desk.inbox[0].id,id);
    assert!(!h.app.desk.inbox[0].generic);
    assert!(h.app.desk.pending.is_none());
    h.app.settings.wechat_notifications=false;
    h.frame(vec![]);
    assert!(h.app.desk.selected.is_none() && h.app.desk.unread_sources().is_empty());
    h.app.desk.inbox.clear();
    h.app.desk.add("微信","","",target.clone(),true);
    h.app.desk.add("微信","设计小组","私密正文",target,false);
    assert!(!h.app.desk.inbox[0].generic);
    assert_eq!(h.app.desk.inbox[0].source,"微信");
}

#[test]
fn capsule_desk_strip_wakes_at_each_docked_edge() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    use crate::model::Dock;
    for dock in [Dock::Bottom, Dock::Left, Dock::Right] {
        let mut h=H::new();
        h.app.settings.dock=dock;
        h.app.settings.minimal=true;
        h.app.settings.pet=false;
        for _ in 0..90 {h.frame(vec![]);}
        let point=h.hit.center();
        h.hover(point,0.55);
        assert!(!h.app.open && !h.app.effective_minimal(),"{dock:?}: expected resident capsule");
        h.hover(point,1.25);
        assert!(h.app.open,"{dock:?}: card after fresh hover");
    }
}

#[test]
fn capsule_desk_native_wake_and_weather_gallery() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let Some(dir)=std::env::var_os("CAPSULE_DESK_SHOTS") else {return};
    let mut h=H::new();
    h.app.settings.skin=crate::model::Skin::GlassDark;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.minimal=true;
    h.app.settings.pet=false;
    h.app.settings.dabai.dwell=0.65;
    h.app.dabai.last_tab=Some(crate::dabai::Tab::Agent);
    h.app.desk.receive(event(Agent::Codex,"demo-review",Stage::Running,"正在检查日历布局").0,true);
    h.app.desk.activity_alert=None;
    h.preview_textures=Some(Default::default());
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    h.hover(Pos2::new(1.,WIN_H-2.),2.0);
    let center=h.hit.center();
    for frame in 0..=100 {
        if frame>=7 {h.cursor=Some(center);}
        h.frame(vec![]);
        raster.update_textures(&std::mem::take(h.preview_textures.as_mut().unwrap()));
        if frame%3!=0 {continue;}
        raster.buf.fill([0.;4]);
        raster.draw(&h.ctx.tessellate(h.shapes.clone(),1.0),1.0);
        let rgba=transparent_rgba(&raster);
        image::save_buffer(std::path::Path::new(&dir).join(format!("wake-{frame:03}.png")), &rgba,WIN_W as u32,WIN_H as u32,image::ColorType::Rgba8).unwrap();
    }
    assert!(h.app.open);
    h.app.settings.minimal=false;
    let days=["今天","明天","周三","周四","周五","周六","周日"].into_iter().enumerate()
        .map(|(i,label)|crate::weather::Day{label:label.into(),date:format!("2026-12-{:02}",i+1),high:[19.,20.,18.,16.,15.,17.,18.][i],low:[12.,13.,11.,10.,9.,10.,11.][i],code:[2,1,3,61,3,2,1][i],rain:[5,5,15,70,20,5,5][i]}).collect();
    let day_start=chrono::DateTime::parse_from_rfc3339("2026-11-30T00:00:00+08:00").unwrap().timestamp();
    let sun=crate::weather::SunTimes{day_start,day_end:day_start+86400,sunrise:day_start+6*3600+52*60,sunset:day_start+18*3600+11*60,timezone:"Asia/Shanghai".into()};
    h.app.weather.snapshot=Some(crate::weather::Snapshot{place:"杭州".into(),temp:19.,day:true,code:2,feels:Some(18.),humidity:Some(57),wind:Some(12.),high:Some(19.),low:Some(12.),days,sunrise:Some("06:52".into()),sunset:Some("18:11".into()),sun_times:Some(sun),at:day_start+17*3600+42*60,..Default::default()});
    h.app.show_page(8);
    capture(&mut h,&mut raster,"weather-overview.png");
    let tile=h.ctx.read_response(egui::Id::new(("card",true,"weather-sun-tile"))).unwrap().interact_rect.center();
    h.click(tile);
    assert!(h.app.weather.solar_open);
    capture(&mut h,&mut raster,"weather-solar.png");
}

#[cfg(all(windows, feature = "sdk-material"))]
#[test]
fn unread_source_uses_the_same_plate_as_the_resident_capsule() {
    use crate::model::{IslandShape, Skin};
    use crate::material::Appearance;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());
    for skin in [Skin::GlassDark, Skin::Liquid] {
        let mut h = H::new();
        h.app.settings.island_shape = IslandShape::Pill;
        h.app.settings.skin = skin;
        h.app.settings.notifications = true;
        h.app.settings.wechat_notifications = true;
        h.app.settings.dabai.jimeng_enabled = true;
        h.app.settings.dabai.jimeng_pinned = true;
        h.app.dabai.jimeng.balance = Some(749.);
        h.app.dabai.jimeng.last = Some(std::time::Instant::now());
        h.quota_accounts(1);
        let wallet = h.app.quota.config.connect_workbuddy("fixture".into(), "WorkBuddy".into());
        h.app.quota_event(crate::quota::Event { id: wallet, result: crate::quota::workbuddy::parse(
            &serde_json::json!({"code":0,"data":{"Packages":[{"CycleRemainCapacity":3800}]}})) });
        h.app.settings.visible_pages[crate::app::PAYROLL_PAGE] = true;
        h.app.settings.dabai.payroll = serde_json::from_value(serde_json::json!({
            "pin":true,"monthly":7200,"start":"00:00","end":"23:59","days":[true,true,true,true,true,true,true],"breaks":[],"remind":false
        })).unwrap();
        h.app.desk.add("微信","示例联系人","测试消息",Target::Windows {
            client:Some(crate::messenger::Messenger::Wechat), unread:None, app_id:String::new(), chat:String::new(),
        }, false);
        h.app.desk.pending=None;
        let win = Rect::from_min_size(Pos2::ZERO, egui::vec2(WIN_W, WIN_H));
        let ppp = 2.;
        let mut raster = crate::preview_raster::Raster::new((WIN_W*ppp) as usize, (WIN_H*ppp) as usize);
        let gpu = skin == Skin::Liquid;
        for frame in 0..65 {
            let env = Env { t:frame as f64 / 60., clock:"17:00".into(), backdrop:Some([0.21,0.17,0.27]),
                material_active:gpu, material_appearance:Appearance {ready:gpu,glass_foreground:gpu,..Default::default()}, ..Default::default() };
            let mut raw = egui::RawInput { screen_rect:Some(win),time:Some(env.t),..Default::default() };
            raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point=Some(ppp);
            let mut hits = Vec::new();
            let out = h.ctx.run(raw, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    hits = h.app.frame(ui, win, &env).source_hits;
                });
            });
            raster.update_textures(&out.textures_delta);
            if frame == 64 {
                assert_eq!(hits.len(), 1);
                let badge = hits[0];
                let mut rects = Vec::new();
                fn surfaces(shape:&egui::Shape, rects:&mut Vec<(Rect,egui::Color32)>) {
                    match shape {
                        egui::Shape::Rect(r) if r.fill.a() > 0 => rects.push((r.rect,r.fill)),
                        egui::Shape::Circle(c) if c.fill.a() > 0 => rects.push((Rect::from_center_size(c.center,Vec2::splat(c.radius*2.)),c.fill)),
                        egui::Shape::Vec(group) => group.iter().for_each(|shape| surfaces(shape,rects)),
                        _ => {}
                    }
                }
                for item in &out.shapes { surfaces(&item.shape, &mut rects); }
                let fill = rects.iter().rev().find(|(r,_)| (r.center()-badge.center()).length()<0.1 && (r.width()-badge.width()).abs()<0.1)
                    .expect("visible source plate").1;
                assert!(fill.a() < 240);
                assert!(rects.iter().any(|(r,c)| r.width() > 100. && (r.center().y-badge.center().y).abs()<0.1 && *c==fill),
                    "the capsule and source should share their surface");
                if !gpu {
                    if let Some(dir)=std::env::var_os("CAPSULE_DESK_SHOTS") {
                        raster.buf.fill([0.23,0.19,0.29,1.]);
                        raster.draw(&h.ctx.tessellate(out.shapes,ppp),ppp);
                        let mut rgba=Vec::new();raster.to_rgba8(&mut rgba);
                        let image=image::RgbaImage::from_raw(raster.w as u32,raster.h as u32,rgba).unwrap();
                        let h=((badge.bottom()+6.)*ppp).ceil() as u32;
                        image::imageops::crop_imm(&image,0,0,image.width(),h).to_image()
                            .save(std::path::Path::new(&dir).join("jino-v103-resident.png")).unwrap();
                    }
                }
            }
            raster.free_textures(&out.textures_delta);
        }
    }
}
