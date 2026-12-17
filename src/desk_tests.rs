use super::*;
include!("revision_tests.rs");
include!("v3_ui_tests.rs");
include!("system_face_ui_tests.rs");
include!("home_display_tests.rs");
include!("inbox_toolbar_tests.rs");
include!("payroll_ui_tests.rs");
use crate::{agent_bridge::{Agent,Delivery,Event,Stage},capsule_desk::{Desk,Target,View}};
use std::{sync::{atomic::AtomicBool,mpsc,Arc},time::Instant};

fn event(agent:Agent,session:&str,stage:Stage,activity:&str)->(Delivery,mpsc::Receiver<u8>){
    let (tx,rx)=mpsc::sync_channel(1);
    (Delivery{event:Event{agent,session:session.into(),workspace:"Jino的小岛".into(),origin:Default::default(),produced_at:None,stage,activity:activity.into(),
        reply:None,details:if stage==Stage::Approval{"{\n  \"command\": \"cargo check --offline\"\n}".into()}else{String::new()}},
        reply:(stage==Stage::Approval).then_some(tx),expires:Instant::now()+crate::agent_bridge::WAIT,alive:Arc::new(AtomicBool::new(true))},rx)
}
fn target()->Target{Target::Windows{app_id:String::new(),client:Some(crate::messenger::Messenger::Feishu),unread:None,chat:"项目协作组".into()}}
#[test]
fn capsule_desk_concurrent_requests_expiry_and_lock(){
    let mut desk=Desk::default();let (first,rx_a)=event(Agent::Claude,"claude-a",Stage::Approval,"Bash");
    let (second,rx_b)=event(Agent::Codex,"codex-b",Stage::Approval,"apply_patch");
    desk.receive(first,false);desk.receive(second,false);
    let a=desk.approvals[0].id;let b=desk.approvals[1].id;
    desk.decide(b,false);assert_eq!(rx_b.recv().unwrap(),2);assert!(rx_a.try_recv().is_err());
    desk.decide(b,true);desk.decide(a,true);assert_eq!(rx_a.recv().unwrap(),1);
    let (mut expired,rx)=event(Agent::Codex,"expired",Stage::Approval,"Bash");expired.expires=Instant::now();desk.receive(expired,false);
    desk.poll(false);assert!(desk.approvals.is_empty());assert!(rx.recv().is_err());
    let (waiting,rx)=event(Agent::Claude,"locked",Stage::Approval,"Write");desk.receive(waiting,false);desk.poll(true);
    assert!(desk.approvals.is_empty());assert!(rx.recv().is_err());
}
#[test]
fn capsule_desk_muted_mentions_privacy_and_long_reading(){
    let mut d=Desk::default();d.add("飞书","测试群","普通消息",target(),false);
    let key=d.inbox[0].group.clone();d.toggle_mute(&key);d.pending=None;
    d.add("飞书","测试群","@其他人 今晚审核",target(),false);assert!(d.pending.is_none());
    d.add("飞书","测试群","[@所有人] 今晚审核",target(),false);assert!(d.pending.is_none());
    let full="[有人@我] 请核对第三项。\n".repeat(65)+"最后一行";
    d.add("飞书","测试群",&full,target(),false);let id=d.pending.take().unwrap().0;d.select_message(id);
    assert_eq!(d.height(),155.0);assert!(d.inbox[0].mentioned);
    d.add("飞书","测试群","私密内容",target(),false);assert!(d.inbox[0].quiet);
}
#[test]
fn capsule_desk_config_merges_existing_hooks_and_removes_only_its_handlers(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let dir=std::env::temp_dir().join(format!("capsule-cfg-test-{}-{}",std::process::id(),rand_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let original=serde_json::json!({"theme":"dark","hooks":{"Stop":[{"hooks":[{"type":"command","command":"example-existing-handler"}]}]}});
    for (agent,key,file) in [(Agent::Claude,"CLAUDE_CONFIG_DIR","settings.json"),(Agent::Codex,"CODEX_HOME","hooks.json")]{
        let previous=std::env::var_os(key);std::env::set_var(key,&dir);
        let path=dir.join(file);std::fs::write(&path,serde_json::to_vec(&original).unwrap()).unwrap();
        crate::capsule_desk::configure(agent,true).unwrap();
        let once=std::fs::read(&path).unwrap();crate::capsule_desk::configure(agent,true).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(),once);
        crate::capsule_desk::configure(agent,false).unwrap();
        let value:serde_json::Value=serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["theme"],"dark");assert_eq!(value["hooks"]["Stop"],original["hooks"]["Stop"]);
        if let Some(old)=previous{std::env::set_var(key,old);}else{std::env::remove_var(key);}
    }
}
#[test]
fn capsule_desk_one_click_connections_show_actual_first_session(){
    use crate::capsule_desk::Connection;
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    let profile=std::env::temp_dir().join(format!("dabai-connect-{}-{}",std::process::id(),rand_id()));
    let claude=profile.join(".claude");
    let codex=profile.join(".codex");
    for dir in [&claude,&codex]{std::fs::create_dir_all(dir).unwrap();}
    std::fs::write(claude.join("settings.json"),b"{\"theme\":\"dark\"}").unwrap();
    struct Restore(Vec<(&'static str,Option<std::ffi::OsString>)>);
    impl Drop for Restore{
        fn drop(&mut self){for (key,previous) in self.0.drain(..){match previous{
            Some(value)=>std::env::set_var(key,value),None=>std::env::remove_var(key)
        }}}
    }
    let mut restore=Restore(Vec::new());
    for (key,path) in [("USERPROFILE",&profile),("CLAUDE_CONFIG_DIR",&claude),("CODEX_HOME",&codex)]{
        restore.0.push((key,std::env::var_os(key)));std::env::set_var(key,path);
    }
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.settings_theme=crate::settings_theme::SettingsTheme::Dark;
    h.app.dabai.foreground=Some(crate::dabai::Tab::Agent);
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    h.app.choose_tab(&crate::dabai::Tab::Agent);h.app.reveal_unread();
    capture(&mut h,&mut raster,"agent-start.png");
    assert!(!codex.join("hooks.json").exists());
    h.click_text("连接已检测工具");
    for agent in [Agent::Claude,Agent::Codex]{
        assert!(h.app.desk.connections.as_ref().unwrap().contains(&(agent,Connection::Configured)));
    }
    assert!(h.app.desk.connection_feedback.contains("/hooks"));
    assert!(!profile.join(".codebuddy").exists()&&!profile.join(".kimi-code").exists());
    let labels=|h:&H|h.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text().to_owned()),_=>None}).collect::<Vec<_>>();
    capture(&mut h,&mut raster,"agent-waiting.png");assert!(labels(&h).iter().any(|s|s=="等待最终答复"));
    h.app.desk.receive(event(Agent::Claude,"real-hook",Stage::Running,"检查音乐界面").0,false);
    capture(&mut h,&mut raster,"agent-connected.png");h.click_text("接入工具");
    capture(&mut h,&mut raster,"agent-connections.png");
    assert!(h.app.desk.setup);
    for expected in ["已收到工具事件","等待首个事件","未发现配置","API 接入"]{
        assert!(labels(&h).iter().any(|label|label==expected),"{expected}");
    }
    h.click_text("移除钩子");
    assert!(h.app.desk.connections.as_ref().unwrap().contains(&(Agent::Claude,Connection::Available)));
    let persisted:serde_json::Value=serde_json::from_slice(&std::fs::read(claude.join("settings.json")).unwrap()).unwrap();
    assert_eq!(persisted["theme"],"dark");
    capture(&mut h,&mut raster,"agent-disconnected.png");
    h.click_text("返回会话");assert!(!h.app.desk.setup);
    let file=codex.join("hooks.json");
    let mut doc:serde_json::Value=serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    doc["hooks"].as_object_mut().unwrap().remove("Stop");
    std::fs::write(&file,serde_json::to_vec(&doc).unwrap()).unwrap();
    h.app.desk.detect_connections();assert!(h.app.desk.connections.as_ref().unwrap().contains(&(Agent::Codex,Connection::Partial)));
    std::fs::write(&file,b"invalid-json").unwrap();
    h.app.desk.connect_detected(&h.app.settings.dabai);
    assert!(h.app.desk.connections.as_ref().unwrap().contains(&(Agent::Codex,Connection::Unreadable)));
    assert_eq!(std::fs::read(&file).unwrap(),b"invalid-json");
}
fn transparent_rgba(raster:&crate::preview_raster::Raster)->Vec<u8>{
    raster.buf.iter().flat_map(|p|{
        let [r,g,b,a]=p.map(|v|(v.clamp(0.0,1.0)*255.0).round() as u8);
        egui::Color32::from_rgba_premultiplied(r,g,b,a).to_srgba_unmultiplied()
    }).collect()
}
fn capture(h:&mut H, raster:&mut crate::preview_raster::Raster, filename:&str){
    capture_at(h,raster,filename,Some(Pos2::new(WIN_W/2.0,12.0)));
}
fn capture_at(h:&mut H, raster:&mut crate::preview_raster::Raster, filename:&str,cursor:Option<Pos2>){
    capture_frames(h,raster,filename,cursor,60);
}
fn capture_frames(h:&mut H, raster:&mut crate::preview_raster::Raster, filename:&str,cursor:Option<Pos2>,frames:usize){
    let width=WIN_W as usize;let height=WIN_H as usize;
    let mut final_shape=None;
    let pending=h.preview_textures.get_or_insert_with(Default::default);
    raster.update_textures(&std::mem::take(pending));
    for frame in 0..frames{
        h.t+=1.0/60.0;
        let env=Env{t:h.t,clock:"17:49:00".into(),today:"2026-11-30".into(),date:"11月30日 周一".into(),cursor,volume:(h.app.desk.view==View::Controls).then_some((38,false)),..Default::default()};
        let events=if frame==0{vec![egui::Event::PointerGone]}else{vec![]};
        let out=h.ctx.run(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(WIN_W,WIN_H))),time:Some(h.t),focused:true,events,..Default::default()},|ctx|{
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx,|ui|{h.app.frame(ui,Rect::from_min_size(Pos2::ZERO,Vec2::new(WIN_W,WIN_H)),&env);});
        });
        raster.update_textures(&out.textures_delta);final_shape=Some(out.shapes);
    }
    h.shapes=final_shape.unwrap();
    if let Some(dir)=std::env::var_os("CAPSULE_DESK_SHOTS").filter(|_|!filename.is_empty()){
        // Pointer frames handled by the interaction harness may have uploaded new glyphs.
        let atlas=h.ctx.fonts(|fonts|fonts.image());
        raster.update_textures(&egui::TexturesDelta{set:vec![(egui::TextureId::Managed(0),egui::epaint::ImageDelta::full(atlas,egui::TextureOptions::LINEAR))],free:vec![]});
        raster.buf.fill([0.;4]);raster.draw(&h.ctx.tessellate(h.shapes.clone(),1.0),1.0);
        let rgba=transparent_rgba(raster);
        let im=image::RgbaImage::from_raw(width as u32,height as u32,rgba).unwrap();
        let rect=if h.app.dabai.peek.is_some()&&!h.app.open{
            let (w,h)=crate::desk_ui::MESSAGE_BANNER;
            Rect::from_min_size(egui::pos2((WIN_W-w)/2.0-1.0,0.0),egui::vec2(w+2.0,h+12.0))
        }else if !h.app.open{Rect::from_min_size(Pos2::ZERO,egui::vec2(WIN_W,40.0))}
        else{egui::Rect::from_min_size(egui::pos2((WIN_W-crate::app::PW)/2.0-9.0,0.0),egui::vec2(crate::app::PW+18.0,h.app.expanded_height()+12.0))};
        let shot=image::imageops::crop_imm(&im,rect.left().max(0.0) as u32,0,rect.width() as u32,rect.height() as u32).to_image();
        shot.save(std::path::Path::new(&dir).join(filename)).unwrap();
    }
}
#[test]
fn capsule_desk_native_hover_preemption_and_actions(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.notification_preview=true;h.app.settings.notifications=true;
    h.app.settings.read_notifications=true;h.app.settings.feishu_notifications=true;
    for (p,values) in [(crate::quota::Provider::Claude,[62.0,46.0]),(crate::quota::Provider::Codex,[79.0,53.0])]{
        let id=p.name().to_owned();
        h.app.quota.config.accounts.push(crate::quota::Account{id:id.clone(),provider:p,alias:id.clone(),source:Default::default(),slot:None,enabled:true,pinned:false});
        let windows=values.into_iter().zip([("5 小时",18000),("7 天",604800)]).map(|(remaining,(label,seconds))|
            crate::quota::Window{remaining,label:label.into(),seconds:Some(seconds),reset:None,amount:None}).collect();
        h.app.quota.rows.insert(id,Ok(crate::quota::Snapshot{windows,..Default::default()}));
    }
    for (agent,id,stage,title,activity) in [
        (Agent::Claude,"cc-8e40b12",Stage::Running,"导航布局","正在检查新版导航的布局"),
        (Agent::Codex,"cx-72ac934",Stage::Waiting,"设置页回归","需要你确认测试范围"),
        (Agent::Codex,"cx-ac64d31",Stage::Complete,"整理应用图标","已完成图标资源整理"),
    ] {
        let mut delivery=event(agent,id,stage,activity).0;
        delivery.event.origin.set_title(title,2);
        h.app.desk.receive(delivery,false);
    }
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    h.app.choose_tab(&crate::dabai::Tab::Agent);h.app.reveal_unread();
    capture(&mut h,&mut raster,"agent.png");assert_eq!(h.app.desk.view,View::Agent);assert!(h.app.progress()>0.95);
    let (pending,rx)=event(Agent::Claude,"cc-8e40b12",Stage::Approval,"Bash");h.app.desk.receive(pending,false);
    capture(&mut h,&mut raster,"approval.png");h.click_text("拒绝");assert_eq!(rx.try_recv().unwrap(),2);
    h.app.receive_notification("飞书".into(),"Feishu".into(),"项目协作组\n评审移到下午三点。设计稿里的新图标和消息交互都已更新，请看完最后一条批注。".into());
    capture(&mut h,&mut raster,"message.png");assert_eq!(h.app.desk.view,View::Messages);assert!(h.app.desk.selected.is_some());
    h.app.settings.wechat_notifications=true;
    h.app.receive_notification("微信".into(),"WeChat".into(),"家人\n下班顺路带点水果。".into());
    h.app.receive_notification("QQ".into(),"QQ".into(),"设计讨论组\n新的交互说明收到了。".into());
    h.frame(vec![]);h.app.desk.selected=None;
    capture(&mut h,&mut raster,"inbox.png");
    let id=h.app.desk.inbox.iter().find(|m|m.source=="飞书").unwrap().id;h.app.desk.select_message(id);
    h.app.settings.notification_preview=false;capture(&mut h,&mut raster,"private.png");
    let texts=h.shapes.iter().filter_map(|s|if let egui::Shape::Text(t)=&s.shape{Some(t.galley.text())}else{None}).collect::<Vec<_>>();
    assert!(texts.contains(&"收到一条新消息"));assert!(!texts.iter().any(|t|t.contains("项目协作组")||t.contains("三点")));
    h.app.show_page(4);assert_eq!(h.app.desk.view,View::Original);
}

#[test]
fn capsule_desk_message_banner_stays_inside_during_expansion() {
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.wechat_notifications=true;
    h.app.settings.minimal=true;
    for _ in 0..90 { h.frame(vec![]); }
    let target=Target::Windows{app_id:String::new(),client:Some(crate::messenger::Messenger::Wechat),unread:None,chat:String::new()};
    h.app.desk.add("微信","","",target,false);
    let mut visible=0;
    for _ in 0..50 {
        h.frame(vec![]);
        for s in &h.shapes {
            if let egui::Shape::Text(t)=&s.shape {
                if matches!(t.galley.text(),"查看"|"已读"|"关闭") {
                    visible+=1;
                    assert!(s.clip_rect.contains_rect(t.visual_bounding_rect()),"{} cropped during expansion",t.galley.text());
                }
            }
        }
    }
    assert!(visible>=90);
}

#[test]
fn capsule_desk_message_banner_privacy_read_and_close() {
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.wechat_notifications=true;
    h.app.settings.notification_preview=false;
    h.app.settings.skin=crate::model::Skin::GlassDark;
    h.app.settings.settings_theme=crate::settings_theme::SettingsTheme::Dark;
    let wechat=||Target::Windows{app_id:String::new(),client:Some(crate::messenger::Messenger::Wechat),unread:None,chat:String::new()};
    h.app.desk.add("微信","示例联系人","这段话不应显示",wechat(),false);
    let mut raster=crate::preview_raster::Raster::new(WIN_W as usize,WIN_H as usize);
    capture(&mut h,&mut raster,"peek.png");
    assert!(h.app.dabai.peek.is_some()&&!h.app.open);
    let labels:Vec<_>=h.shapes.iter().filter_map(|s|match &s.shape{egui::Shape::Text(t)=>Some(t.galley.text()),_=>None}).collect();
    assert!(labels.contains(&"微信") && labels.contains(&"收到一条新消息") && labels.contains(&"查看") && labels.contains(&"已读") && labels.contains(&"关闭"));
    assert!(!labels.iter().any(|x|x.contains("联系人")||x.contains("这段话")||x.contains("定位原会话")));
    assert_eq!((h.app.w.target,h.app.h.target),crate::desk_ui::MESSAGE_BANNER);
    h.click_text("关闭");h.frame(vec![]);
    assert!(!h.app.open && h.app.dabai.peek.is_none() && h.app.desk.inbox[0].unread);
    assert_eq!(crate::visual::emission::count(&h.ctx),0,"closing a banner must not dissolve the inbox");
    h.app.settings.notification_preview=true;
    h.app.desk.add("微信","项目协作组","明天下午的方案评审改在三号会议室，记得带电脑。",wechat(),false);
    capture(&mut h,&mut raster,"peek-content.png");
    assert!(!h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("项目协作组") || t.galley.text().contains("明天下午"))));
    let texts=["收到一条新消息","查看","关闭"].map(|label|h.shapes.iter().find_map(|s|match &s.shape{
        egui::Shape::Text(t) if t.galley.text().starts_with(label)=>Some(t.visual_bounding_rect()),_=>None}).unwrap());
    assert!(texts[0].right()<texts[1].left() && texts[1].right()<texts[2].left());
    h.frame(vec![]);h.click(h.hit.center()-egui::vec2(15.0,0.0));h.frame(vec![]);
    assert!(h.app.open && h.app.dabai.peek.is_none());assert_eq!(h.app.desk.view,View::Messages);
    assert_eq!(h.app.desk.selected,Some(h.app.desk.inbox[0].id));
}

#[test]
fn capsule_desk_dabai_real_hooks_off_idle_and_theme() {
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();
    let (tx,rx)=mpsc::channel();h.app.desk.receiver=Some(rx);
    tx.send(event(Agent::Claude,"test",Stage::Running,"工作中").0).unwrap();h.frame(vec![]);
    assert_eq!(h.app.face_index(),10);
    let (wait,response)=event(Agent::Claude,"test",Stage::Approval,"需要确认");tx.send(wait).unwrap();h.frame(vec![]);
    assert_eq!(h.app.face_index(),5);
    h.app.settings.dabai.agent=false;h.frame(vec![]);
    assert!(response.recv().is_err());assert_eq!(h.app.face_index(),0);
    assert!(!h.app.toolbar(false).contains(&crate::dabai::Tab::Agent));
    assert!(h.app.desk.approvals.is_empty());
    tx.send(event(Agent::Codex,"ignored",Stage::Running,"ignored").0).unwrap();h.frame(vec![]);
    assert!(!h.app.desk.sessions.iter().any(|s|s.event.session=="ignored"));
    h.app.open=false;h.app.settings.dabai.auto_edge=true;h.app.settings.dabai.edge_delay=5;
    h.app.dabai.last_touch=Some(0.0);h.app.idle_edge(&h.ctx,false,7.0,false);assert!(h.app.dabai.hidden);
    h.app.pomo.running=true;h.app.idle_edge(&h.ctx,false,8.0,false);assert!(!h.app.dabai.hidden);
    h.app.settings.dabai.auto_edge=false;h.app.pomo.running=false;h.app.idle_edge(&h.ctx,false,20.0,false);assert!(!h.app.dabai.hidden);
    h.app.settings.settings_theme=crate::settings_theme::SettingsTheme::Light;assert!(h.app.island_palette().unwrap().paper[0]>230);
    h.app.settings.settings_theme=crate::settings_theme::SettingsTheme::Dark;assert!(h.app.island_palette().is_none());
}

#[test]
fn capsule_desk_dabai_reorders_by_holding_real_handle() {
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();
    let render=|h:&mut H,time,events|h.ctx.run(egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,egui::vec2(520.0,790.0))),time:Some(time),events,..Default::default()},|ctx|{
        egui::CentralPanel::default().show(ctx,|ui|h.app.toolbar_settings(ui));
    });
    render(&mut h,0.0,vec![]);let output=render(&mut h,0.1,vec![]);
    let row=|label:&str|output.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label=>Some(t.visual_bounding_rect().center().y),_=>None}).unwrap();
    let start=egui::pos2(18.0,row("AI Agent"));let end=egui::pos2(18.0,row("消息"));
    let button=|p,on|egui::Event::PointerButton{pos:p,button:egui::PointerButton::Primary,pressed:on,modifiers:Default::default()};
    render(&mut h,0.2,vec![egui::Event::PointerMoved(start),button(start,true)]);
    render(&mut h,0.49,vec![egui::Event::PointerMoved(end)]);render(&mut h,0.52,vec![button(end,false)]);
    assert_eq!(&h.app.toolbar(false)[..3],&[crate::dabai::Tab::Home,crate::dabai::Tab::Messages,crate::dabai::Tab::Agent]);
    h.app.settings.save();let back=crate::model::Settings::load();assert_eq!(&back.dabai.toolbar[..3],&["home","messages","agent"]);
}

#[test]
fn capsule_desk_dabai_settings_window_pages() {
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.open_settings();h.ctx.set_embed_viewports(false);
    let output=Arc::new(std::sync::Mutex::new(None));let viewport_output=output.clone();
    let events=Arc::new(std::sync::Mutex::new(Vec::new()));let pending=events.clone();
    egui::Context::set_immediate_viewport_renderer(move|ctx,mut viewport|{
        let id=viewport.ids.this;
        let raw=egui::RawInput{viewport_id:id,focused:true,events:std::mem::take(&mut *pending.lock().unwrap()),screen_rect:Some(Rect::from_min_size(Pos2::ZERO,egui::vec2(720.0,620.0))),
            viewports:std::iter::once((id,egui::ViewportInfo{native_pixels_per_point:Some(1.0),..Default::default()})).collect(),..Default::default()};
        *viewport_output.lock().unwrap()=Some(ctx.run(raw,|ctx|(viewport.viewport_ui_cb)(ctx)));
    });
    let mut raster=crate::preview_raster::Raster::new(720,620);
    for (tab,mode,labels) in [(19,crate::settings_theme::SettingsTheme::Dark,vec!["AI 状态感知","Claude Code","Codex","会话来源"]),
        (9,crate::settings_theme::SettingsTheme::Light,vec!["Jino的小岛","XUAN-JI",crate::DISPLAY_VERSION,"更新日志"]),
        (14,crate::settings_theme::SettingsTheme::Dark,vec!["悬停展开延迟","贴边隐藏","闲置时贴边"]),
        (crate::extras::SETTINGS_TAB_PRIVACY,crate::settings_theme::SettingsTheme::Dark,vec!["恢复默认颜色","权限指示点","未读消息","摄像头","橙色","麦克风","绿色","蓝色"]),
        (1,crate::settings_theme::SettingsTheme::Dark,vec!["音乐","灵动胶囊歌词","灵动卡片歌词"]),
        (6,crate::settings_theme::SettingsTheme::Dark,vec!["通知来源","提醒总开关"]),
        (20,crate::settings_theme::SettingsTheme::Dark,vec!["实时工资","月薪"]),
        (10,crate::settings_theme::SettingsTheme::Light,vec!["灵动岛","功能页面","展开时显示功能图标"])]{
        h.app.settings_tab=tab;h.app.settings.settings_theme=mode;h.app.settings.dabai.auto_edge=true;
        // Do not let inertial scrolling from the previous page carry over
        // to the next screenshot.
        *events.lock().unwrap()=vec![egui::Event::PointerGone];
        let mut seen = std::collections::HashSet::new();
        for i in 0..4{
            let world=h.ctx.run(Default::default(),|ctx|h.app.settings_ui(ctx,false));
            let child=output.lock().unwrap().take().unwrap();
            raster.update_textures(&world.textures_delta);raster.update_textures(&child.textures_delta);
            if i==3 {
                for label in &labels {
                    if child.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(label))) {seen.insert(*label);}
                }
                if let Some(dir)=std::env::var_os("CAPSULE_DESK_SHOTS"){
                    raster.buf.fill([0.0,0.0,0.0,1.0]);raster.draw(&h.ctx.tessellate(child.shapes,child.pixels_per_point),child.pixels_per_point);
                    let mut rgba=Vec::new();raster.to_rgba8(&mut rgba);
                    image::save_buffer(std::path::Path::new(&dir).join(format!("settings-{tab}.png")),&rgba,720,620,image::ColorType::Rgba8).unwrap();
                }
            }
            raster.free_textures(&world.textures_delta);raster.free_textures(&child.textures_delta);
        }
        // The MCP panel precedes the session list. At 620 pt tall the latter
        // and other long pages require scrolling; check every expected label.
        for _ in 0..36 {
            if seen.len()==labels.len() { break; }
            *events.lock().unwrap()=vec![egui::Event::PointerMoved(egui::pos2(561.,541.)),egui::Event::MouseWheel {
                unit:egui::MouseWheelUnit::Point,delta:egui::vec2(0.,-55.),modifiers:Default::default()
            }];
            let world=h.ctx.run(Default::default(),|ctx|h.app.settings_ui(ctx,false));
            let frame=output.lock().unwrap().take().unwrap();
            raster.update_textures(&world.textures_delta);raster.update_textures(&frame.textures_delta);
            for label in &labels {
                if frame.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains(label))) {seen.insert(*label);}
            }
            raster.free_textures(&world.textures_delta);raster.free_textures(&frame.textures_delta);
        }
        for label in &labels {assert!(seen.contains(label),"settings tab {tab} missing {label}, visible {seen:?}");}
        if tab==14 {
            let cursor=egui::pos2(560.0,540.0);
            let mut found=false;
            for _ in 0..24 {
                *events.lock().unwrap()=vec![egui::Event::PointerMoved(cursor),egui::Event::MouseWheel {
                    unit:egui::MouseWheelUnit::Point, delta:egui::vec2(0.,-22.), modifiers:Default::default()
                }];
                let _=h.ctx.run(Default::default(),|ctx|h.app.settings_ui(ctx,false));
                let frame=output.lock().unwrap().take().unwrap();
                if frame.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="仅点击唤出")) {found=true;break;}
            }
            assert!(found,"click-only wake should be reachable by scrolling the position page");
        }
    }
    h.app.settings_tab=6;
    for legacy_preview in [true,false] {
        h.app.settings.notification_preview=legacy_preview;
        let _=h.ctx.run(Default::default(),|ctx|h.app.settings_ui(ctx,false));
        let shapes=output.lock().unwrap().take().unwrap().shapes;
        assert!(!shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="消息内容隐身")));
    }
}
