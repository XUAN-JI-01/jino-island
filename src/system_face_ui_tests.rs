#[test]
fn capsule_desk_v302_notice_actual_system_input_beats_ai_and_charging() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.power = (None, true); // A desktop on mains has no charging battery.
    h.frame(vec![]);
    assert_eq!(h.app.face_index(), 0);
    h.power = (Some(71), true);
    h.frame(vec![]);
    assert_eq!(h.app.face_index(), 29);
    h.app.desk.receive(event(Agent::Codex, "foreground", Stage::Running, "工作中").0, false);
    h.frame(vec![]);
    assert_eq!(h.app.face_index(), 10);

    for (title, body, expected) in [
        ("键盘输入语言", "中文", "切换到中文"), ("键盘输入语言", "英语", "切换到英文"),
        ("大写锁定", "已开启", "大写开启"), ("大写锁定", "已关闭", "小写输入"),
        ("小键盘锁定", "已开启", "数字键开启"), ("小键盘锁定", "已关闭", "数字键关闭"),
        ("系统音量", "音量 31%", "轻声"), ("系统音量", "音量 86%", "大音量"),
        ("系统音量", "已静音", "静音"),
    ] {
        h.app.alert(title, body, 5, false);
        h.frame(vec![]);
        assert_eq!(h.app.notice.as_ref().unwrap().body, body);
        assert_eq!(crate::dabai_face::NAMES[h.app.pet.dabai_face], expected);
        assert!(h.app.alerts.is_empty(), "rapid input must show the current event");
    }
    // Dragging the volume slider on the capsule unmutes before Windows echoes
    // the new volume. The eyes and slider should agree on that very frame.
    h.app.volume_ui = Some((42, false));
    h.frame(vec![]);
    assert_eq!(h.app.pet.dabai_face, 44);
    h.t += 3.0;
    for _ in 0..70 { h.frame(vec![]); }
    assert_eq!(h.app.pet.dabai_face, 10, "restore the running AI session");
}

#[test]
fn capsule_desk_v302_notice_queue_preferences_and_music_recovery() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.media = crate::smtc::NowPlaying { title:"Track".into(), artist:"Artist".into(), playing:true,
        duration:120., ..Default::default() };
    h.app.settings.island_lyrics = true;
    for _ in 0..30 { h.frame(vec![]); } // The resident bar starts at zero opacity.
    assert_eq!(h.app.pet.dabai_face, 13);
    h.app.alert("待办到时间了", "确认日程", 4, false);
    h.app.alert("系统音量", "音量 40%", 5, false);
    h.app.alert("键盘输入语言", "中文", 5, false);
    h.frame(vec![]);
    assert_eq!(h.app.pet.dabai_face, crate::dabai_face::TASK, "queued language must not overrule the current task reminder");
    assert_eq!(h.app.alerts.len(), 1, "the stale volume change must not reappear after the newer input");
    h.t += 8.5;
    h.frame(vec![]);
    assert_eq!(h.app.pet.dabai_face, 54);
    h.app.settings.input_language_hud = false;
    h.frame(vec![]);
    assert!(h.app.notice.is_none() && h.app.hud_notice.is_none());
    assert_eq!(h.app.pet.dabai_face, 13);
    h.app.settings.system_hud = false;
    h.app.alert("大写锁定", "已开启", 5, false);
    h.frame(vec![]);
    assert_eq!(h.app.pet.dabai_face, 13);
    h.app.settings.system_hud = true;
    for (title, body, expected) in [
        ("电源已连接", "当前电量 71%", crate::dabai_face::POWER_IN),
        ("已切换电池供电", "当前电量 70%", 53),
        ("网络连接", "以太网 · 网络已断开", 56),
        ("网络连接", "Wi-Fi · 网络已连接", 51),
    ] {
        h.app.alert(title, body, 5, false);
        h.frame(vec![]);
        assert_eq!(h.app.pet.dabai_face, expected, "{title} {body}");
        h.t += 3.0;
        for _ in 0..65 { h.frame(vec![]); }
        assert_eq!(h.app.pet.dabai_face, 13);
    }
    h.app.settings.notifications = false;
    h.app.alert("系统音量", "已静音", 5, false);
    h.frame(vec![]);
    assert!(h.app.notice.is_none());
    assert_eq!(h.app.pet.dabai_face, 13);
}

#[test]
fn capsule_desk_v302_notice_eyes_are_painted_inside_the_banner_on_all_docks() {
    use crate::model::{Dock, IslandShape};
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for dock in [Dock::Top, Dock::Bottom, Dock::Left, Dock::Right] {
        let mut h = H::new();
        h.app.settings.dock = dock;
        h.app.settings.island_shape = IslandShape::Pill;
        h.app.settings.resident_order = vec![
            crate::bar_layout::ResidentItem::Builtin(crate::bar_layout::CLOCK),
            crate::bar_layout::ResidentItem::Builtin(crate::bar_layout::PET),
        ];
        let frame = |h: &mut H| if dock.is_side() { side_frame(h, None); } else { h.frame(vec![]); };
        for _ in 0..40 { frame(&mut h); }
        h.app.alert("系统音量", "已静音", 5, false);
        for _ in 0..65 { frame(&mut h); }
        let size = if dock.is_side() {
            egui::vec2(crate::side_dock::SIDE_W, crate::side_dock::SIDE_H)
        } else { egui::vec2(WIN_W, WIN_H) };
        let panel = h.app.island_rect(Rect::from_min_size(Pos2::ZERO, size), h.app.w.pos, h.app.h.pos);
        let slot = Rect::from_min_size(panel.min, egui::vec2(44., panel.height()));
        let eyes = h.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id==egui::TextureId::default() &&
                slot.contains_rect(s.shape.visual_bounding_rect()) => Some(mesh),
            _ => None,
        });
        assert!(eyes.map(|m|m.calc_bounds()).any(|r|r.width()>10. && r.height()>3. && slot.contains_rect(r)),
            "{dock:?}: matrix face must fit within its leading slot {slot:?}");
        assert_eq!(h.app.pet.dabai_face, 46);
    }
}

#[test]
fn capsule_desk_v303_file_focus_device_and_alert_contexts() {
    use crate::extras::WirelessEvent;
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.frame(vec![]);
    h.app.drag_hot = true;
    assert_eq!(h.app.face_index(), 27);
    h.app.on_drop(vec![crate::model::config_dir().join("nonexistent-drop.txt")]);
    assert_eq!(h.app.face_index(), 21);
    let path = crate::model::config_dir().join("expression-transfer.txt");
    std::fs::write(&path, "sample").unwrap();
    h.app.on_drop(vec![path.clone()]);
    assert_eq!(h.app.face_index(), 24);
    h.app.dabai.reaction=None;
    h.app.on_drop(vec![path]);
    assert_ne!(h.app.face_index(), 24, "an existing shelf entry is not a second transfer");
    h.app.pomo.running = true;
    h.app.pomo.phase = crate::app::Phase::Focus;
    h.app.pomo.remaining = 59.;
    assert_eq!(h.app.face_index(), 28);
    h.app.pomo.phase = crate::app::Phase::Rest;
    assert_ne!(h.app.face_index(), 28, "a short break is not a focus sprint");
    h.app.alert("专注计时", "该休息了", 1, false);
    h.frame(vec![]);
    assert_eq!(h.app.face_index(), 22);
    let alert = h.app.notice.as_mut().unwrap();
    alert.title = "蓝牙设备".into();
    alert.bluetooth = Some((crate::bt::DeviceKind::Mouse, WirelessEvent::LowBattery));
    assert_eq!(h.app.face_index(), 8);
    h.app.notice.as_mut().unwrap().bluetooth = Some((crate::bt::DeviceKind::Mouse, WirelessEvent::CriticalBattery));
    assert_eq!(h.app.face_index(), 7);
    h.app.notice.as_mut().unwrap().bluetooth = Some((crate::bt::DeviceKind::Mouse, WirelessEvent::Full));
    assert_eq!(h.app.face_index(), 22);
}

#[test]
fn capsule_desk_v303_mains_does_not_block_idle_but_new_activity_resumes() {
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.power = (Some(79),true);
    h.frame(vec![]);
    let now=h.app.t;
    h.app.dabai.gestures.observe(now,crate::dabai_gestures::Surface::Resident,
        Rect::from_min_size(Pos2::ZERO,egui::vec2(46.,28.)), Some(egui::pos2(20.,12.)),Some((400,20)),1.,false);
    h.app.t = now+36.;
    assert_eq!(h.app.face_index(), crate::dabai_face::BORED);
    h.app.desk.receive(event(Agent::Codex,"new",Stage::Running,"工作中").0,false);
    assert_eq!(h.app.face_index(), 10);
}

#[test]
fn redesigned_status_capsules_render_from_the_notice_queue() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let cases=[
        ("键盘输入语言","中文","language"),("键盘输入语言","英语","english"),("大写锁定","已开启","caps"),
        ("小键盘锁定","已关闭","num"),("系统音量","音量 50%","volume"),
        ("电源已连接","当前电量 75%","power"),("充电完成","100%","full"),("电量偏低","剩余 15%","low"),
        ("网络连接","Wi-Fi · 网络已连接","wifi"),("网络连接","以太网 · 网络已断开","ethernet"),
        ("蓝牙已开启","","radio-on"),("蓝牙已关闭","","radio-off"),
        ("USB 已接入","","usb-in"),("USB 已弹出","","usb-out"),("正在打印","","print"),
        ("打印完成","","printed"),("打印已取消","","cancel"),("喝水时间到了","休息片刻","water"),
        (crate::app::SIT_TITLE,"休息片刻","sit"),("待办到时间了","整理发布会笔记","todo"),("音乐播放","夜航星","music"),
        ("蓝牙设备","耳机 · 已连接 · 72%","headphones"),
        ("蓝牙设备","手机 · 已连接 · 47%","phone"),("蓝牙设备","音响 · 已连接 · 95%","speaker"),
        ("蓝牙设备","鼠标 · 已断开","mouse-off"),("蓝牙设备","键盘 · 已断开","keyboard-off"),
        ("蓝牙设备","未知设备 · 已连接","unknown-device"),("会议提醒","Jino 发布会","meeting"),
    ];
    for (title,body,shot) in cases {
        let mut h=H::new();
        h.app.settings.skin=crate::model::Skin::Classic;
        h.app.settings.island_shape=crate::model::IslandShape::Pill;
        h.app.settings.pet=true;
        h.app.settings.notifications=true;
        h.app.settings.system_hud=true;
        h.app.settings.bluetooth_notifications=true;
        h.app.settings.bluetooth_battery_notifications=true;
        h.app.settings.island_lyrics=false;
        h.app.settings.visible_pages.fill(true);
        h.frame(vec![]);
        h.app.alert(title,body,if shot=="todo"{crate::app::TODO_PAGE}else{5},false);
        h.frame(vec![]);
        if title=="蓝牙设备" {
            use crate::bt::DeviceKind::*;
            use crate::extras::WirelessEvent::{Connected,Disconnected};
            let (kind,event,last)=match shot {
                "headphones"=>(Headphones,Connected,None), "phone"=>(Phone,Connected,None),
                "speaker"=>(Speaker,Connected,None), "mouse-off"=>(Mouse,Disconnected,Some(8)),
                "keyboard-off"=>(Keyboard,Disconnected,Some(7)), _=>(Other,Connected,None),
            };
            let item=h.app.notice.as_mut().unwrap();
            item.bluetooth=Some((kind,event));
            item.last_wireless_battery=last;
        }
        if shot=="meeting" {
            let event=crate::mail::Meeting{title:"Jino 发布会".into(),start:chrono::Local::now().timestamp()+600,uid:"review".into(),end:None,all_day:false,at:"09:32".into()};
            h.app.notice.as_mut().unwrap().meeting=Some((event,"本机日程".into()));
        }
        if shot=="music"{h.media=crate::smtc::NowPlaying{playing:true,title:body.into(),artist:"Jino".into(),duration:120.,..Default::default()};}
        if shot=="volume"{h.app.volume_ui=Some((50,false));}
        for _ in 0..36{h.frame(vec![]);}
        let notice=h.app.notice.as_ref().expect(shot);
        assert_eq!(notice.title,title);
        assert!((h.app.w.target-crate::app::HUD_W-h.app.pet_space()).abs()<1. && (h.app.h.target-crate::app::BAR_H).abs()<1.,"{shot}");
        let caption=match shot {
            "wifi"=>Some(("Wi-Fi 已连接",crate::theme::GREEN)),
            "phone"=>Some(("手机已连接",crate::theme::WHITE)),
            "unknown-device"=>Some(("未知设备已连接",crate::theme::WHITE)),
            "speaker"=>Some(("音响已连接",crate::theme::WHITE)),
            "mouse-off"=>Some(("鼠标已断开",egui::Color32::from_gray(178))),
            "keyboard-off"=>Some(("键盘已断开",egui::Color32::from_gray(178))), _=>None
        };
        if let Some((text,ink))=caption {
            assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
                if t.galley.text()==text && t.galley.job.sections.iter().all(|v|v.format.color==ink))),"{shot}");
        }
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            let mut raster=feature_raster();
            shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),shot,12,None,"2026-12-12");
        }
        if shot=="music" {
            let r=h.ctx.read_response(egui::Id::new(("card",true,"music-banner-open"))).unwrap().interact_rect;
            h.click(egui::pos2(r.right()-18.,r.center().y));
            assert!(h.app.open && h.app.page()==crate::app::MUSIC_PAGE);
            assert!(!h.cmds.contains(&crate::app::Cmd::Media(crate::smtc::Transport::Toggle)));
        }
    }
}

#[test]
fn embedded_wireless_device_icons_decode_offline() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.frame(vec![]);
    for kind in crate::extras::ALL_DEVICE_KINDS {
        let image=egui::Image::new(crate::extras::device_icon_source(kind));
        assert!(matches!(image.load_for_size(&h.ctx,egui::Vec2::splat(24.)),
            Ok(egui::load::TexturePoll::Ready{..})),"{kind:?}");
    }
}

#[test]
fn music_capsule_opens_from_synced_lyrics() {
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.skin=crate::model::Skin::Classic;
    h.app.settings.minimal=true;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.island_lyrics=true;
    h.media=crate::smtc::NowPlaying{title:"夜航星".into(),artist:"Jino".into(),playing:true,
        position:9.,duration:120.,..Default::default()};
    h.app.set_lyrics("夜航星","Jino",120.,crate::lyrics::parse_lrc("[00:02]沿着月光航行"));
    for _ in 0..90 {h.frame(vec![]);}
    assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="沿着月光航行")));
    if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS") {
        shoot_feature(&mut h,&mut feature_raster(),std::path::Path::new(&dir),"lyrics",12,None,"2026-12-12");
    }
    let wave=h.ctx.read_response(egui::Id::new(("card",true,"resident-music-open"))).unwrap().interact_rect;
    h.click(egui::pos2(wave.right()-9.,wave.center().y));
    assert!(h.app.open && h.app.page()==crate::app::MUSIC_PAGE);
    assert!(!h.cmds.contains(&crate::app::Cmd::Media(crate::smtc::Transport::Toggle)));
}

#[test]
fn receiver_popup_follows_its_own_live_battery_and_charging_ring(){
    use crate::bt::{Device,DeviceKind,BatteryReading,BatterySource};
    use crate::extras::WirelessEvent::ReceiverInserted;
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.skin=crate::model::Skin::Classic;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.pet=true;h.app.settings.notifications=true;h.app.settings.system_hud=true;
    h.app.settings.bluetooth_notifications=true;h.app.settings.bluetooth_battery_notifications=false;
    h.app.settings.visible_pages.fill(true);h.frame(vec![]);
    let id="usb:fixture-117";
    let receiver=Device {id:id.into(),name:"2.4G 鼠标接收器".into(),kind:DeviceKind::Receiver24G,receiver_icon_kind:Some(DeviceKind::Mouse),..Default::default()};
    h.receivers.push(receiver);h.frame(vec![]);
    h.app.bluetooth_link_notice(DeviceKind::Mouse,ReceiverInserted,"2.4G 鼠标接收器 · 已接入".into(),None,Some(id));
    for _ in 0..25 {h.frame(vec![]);}
    let text=|h:&H,expected:&str|h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==expected));
    assert!(text(&h,"—"));
    h.receivers[0].battery=Some(96);
    let mut raster=feature_raster();
    for (charging,shot) in [(false,"receiver-96"),(true,"mouse-charge")] {
        h.receivers[0].reading=Some(BatteryReading::new(96,BatterySource::UsbReceiver,std::time::Instant::now(),Some(charging)));
        h.frame(vec![]);
        assert_eq!(text(&h,"96%"),!charging);
        assert!(!text(&h,"—"));
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),shot,6,None,"2026-12-12");
        }
    }
}
