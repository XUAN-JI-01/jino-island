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
    assert_eq!(h.app.face_index(), 109);
    let path = crate::model::config_dir().join("expression-transfer.txt");
    std::fs::write(&path, "sample").unwrap();
    h.app.on_drop(vec![path.clone()]);
    assert_eq!(h.app.face_index(), 108);
    h.app.dabai.reaction=None;
    h.app.on_drop(vec![path]);
    assert_ne!(h.app.face_index(), 108, "an existing shelf entry is not a second transfer");
    h.app.pomo.running = true;
    h.app.pomo.phase = crate::app::Phase::Focus;
    h.app.pomo.remaining = 59.;
    assert_eq!(h.app.face_index(), 28);
    h.app.pomo.phase = crate::app::Phase::Rest;
    assert_ne!(h.app.face_index(), 28, "a short break is not a focus sprint");
    h.app.alert("专注计时", "该休息了", 1, false);
    h.frame(vec![]);
    assert_eq!(h.app.face_index(), 76);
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
    assert!(!text(&h,"—"));
    let mut raster=feature_raster();
    if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
        shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),"receiver-pending",6,None,"2026-12-12");
    }
    h.t += 3.6;
    h.frame(vec![]);
    assert!(h.app.notice.as_ref().unwrap().awaiting_power);
    h.receivers[0].battery=Some(96);
    for (charging,shot) in [(false,"receiver-96"),(true,"mouse-charge")] {
        h.receivers[0].reading=Some(BatteryReading::new(96,BatterySource::UsbReceiver,std::time::Instant::now(),Some(charging)));
        h.frame(vec![]);
        assert_eq!(text(&h,"96%"),!charging);
        assert!(!text(&h,"—"));
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),shot,6,None,"2026-12-12");
        }
    }
    let n = h.app.notice.as_ref().unwrap();
    assert!(!n.awaiting_power && n.duration > 7.5 && n.duration < 8.5);
    let until = n.at + n.duration;
    h.t = until - 0.2;
    h.frame(vec![]);
    assert!(h.app.notice.is_some());
    h.t = until + 0.1;
    h.frame(vec![]);
    assert!(h.app.notice.is_none());
}

#[test]
fn device_capsule_wait_is_bounded_and_only_single_members_supply_power() {
    use crate::bt::{Device,DeviceKind};
    use crate::extras::WirelessEvent::{Connected,ReceiverInserted,ReceiverRemoved};
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.pet=true;
    h.app.settings.bluetooth_notifications=true;
    h.app.settings.bluetooth_battery_notifications=false;
    h.app.settings.notifications=true;
    h.app.settings.visible_pages.fill(true);
    h.frame(vec![]);
    let id = "usb:fixture";
    h.app.bluetooth_link_notice(DeviceKind::Mouse,Connected,"USB 有线鼠标 · 已连接".into(),None,Some(id));
    for _ in 0..40 {h.frame(vec![]);}
    if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
        shoot_feature(&mut h,&mut feature_raster(),std::path::Path::new(&dir),"wired-pending",8,None,"2026-12-12");
    }
    assert!(h.app.notice.is_some());
    h.t += 5.1;
    h.frame(vec![]);
    assert!(h.app.notice.is_none());
    h.app.bluetooth_link_notice(DeviceKind::Receiver24G,ReceiverInserted,"接收器 · 已接入".into(),None,Some(id));
    h.frame(vec![]);
    h.receivers.push(Device{id:format!("{id}#mouse"),battery:Some(0),kind:DeviceKind::Receiver24G,..Default::default()});
    h.receivers.push(Device{id:format!("{id}#keyboard"),battery:Some(72),kind:DeviceKind::Receiver24G,..Default::default()});
    h.frame(vec![]);
    assert!(h.app.notice.as_ref().unwrap().awaiting_power);
    h.receivers.pop();
    h.frame(vec![]);
    assert!(!h.app.notice.as_ref().unwrap().awaiting_power);
    h.app.bluetooth_link_notice(DeviceKind::Mouse,ReceiverRemoved,"接收器 · 已拔出".into(),Some(0),Some(id));
    h.frame(vec![]);
    assert_eq!(h.app.notice.as_ref().unwrap().bluetooth,Some((DeviceKind::Mouse,ReceiverRemoved)));
}

#[cfg(windows)]
#[test]
#[ignore = "read-only local USB inventory and device page"]
fn live_receiver_card_capture() {
    use std::time::{Duration, Instant};
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.skin=crate::model::Skin::Classic;
    h.app.settings.pet=true;
    h.app.settings.minimal=false;
    h.app.settings.notifications=true;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.pet=true;
    h.app.settings.bluetooth_notifications=true;
    h.app.settings.bluetooth_battery_notifications=false;
    h.app.settings.visible_pages.fill(true);
    let start = Instant::now();
    let service=crate::bt::spawn_receivers(crate::bt::compat::Store::shipped(),||{});
    let mut raster=feature_raster();
    let dest=std::env::var_os("JINO_STATUS_SHOTS").unwrap();
    let dir=std::path::Path::new(&dest);
    std::fs::create_dir_all(dir).unwrap();
    while start.elapsed()<Duration::from_secs(4) {
        if let Ok(rows)=service.rx.recv_timeout(Duration::from_millis(150)) {
            eprintln!("USB at {:?}: {:?}",start.elapsed(),rows.iter().map(|d|(&d.name,d.usb_model,d.peer_online,d.battery,crate::bluetooth_ui::charge(d,None))).collect::<Vec<_>>());
            h.receivers=rows;
        }
    }
    h.frame(vec![]);
    eprintln!("Visible UI rows: {:?}",h.app.wireless_devices.iter().map(|d|&d.name).collect::<Vec<_>>());
    if let Some(d)=h.app.wireless_devices.iter().find(|d|d.icon_kind()==crate::bt::DeviceKind::Mouse).cloned(){
        h.app.bluetooth_link_notice(d.icon_kind(),crate::extras::WirelessEvent::Connected,format!("{} · 已连接",d.name),None,Some(&d.id));
        shoot_feature(&mut h,&mut raster,dir,"live-mouse",44,None,"2026-12-12");
    }
    h.app.show_page(crate::app::BLUETOOTH_PAGE);
    h.app.forced_open_until = h.t + 5.;
    shoot_feature(&mut h,&mut raster,dir,"live-card",90,None,"2026-12-12");
    for frame in 0..144 {
        shoot_feature(&mut h,&mut raster,dir,&format!("live-charge-{frame:03}"),1,None,"2026-12-12");
    }
}

#[test]
fn device_rings_share_one_geometry_for_usb_charging_and_full() {
    use crate::bt::{Device,DeviceKind,BatteryReading,BatterySource};
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.skin=crate::model::Skin::Classic;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.visible_pages.fill(true);
    h.app.settings.bluetooth_notifications=false;
    h.app.settings.bluetooth_battery_notifications=false;
    h.receivers.push(Device {id:"usb:keyboard".into(),name:"XS98T".into(),kind:DeviceKind::Keyboard,..Default::default()});
    for (id, name, code, charging) in [
        ("usb:wired","英菲克 IN9（有线）",*b"M909",true),
        ("usb:other","英菲克 A9 接收器",*b"M900",false)
    ] {
        let source=if charging { BatterySource::UsbCable } else { BatterySource::UsbReceiver };
        h.receivers.push(Device { id:id.into(), name:name.into(), usb_model:Some(code),
            kind:if charging { DeviceKind::Mouse } else { DeviceKind::Receiver24G },
            receiver_icon_kind:Some(DeviceKind::Mouse), battery:Some(100),
            reading:Some(BatteryReading::new(100,source,std::time::Instant::now(),Some(charging))),
            ..Default::default() });
    }
    h.app.show_page(crate::app::BLUETOOTH_PAGE);
    h.hover(H::local(208.,171.),1.6);
    for label in ["已连接","充电中","100%","英菲克 IN9","英菲克 A9"] {
        assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==label)), "{label}");
    }
    let rings=h.shapes.iter().filter_map(|s| match &s.shape {
        egui::Shape::Path(p) if p.points.len()>=80 && p.stroke.width==4. => Some(p),
        _=>None,
    }).collect::<Vec<_>>();
    assert!(rings.len()>=3);
    if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
        shoot_feature(&mut h,&mut feature_raster(),std::path::Path::new(&dir),"device-rings",12,None,"2026-12-12");
    }
}

#[test]
fn feedback_capsule_edit_cycle_suppression_and_restore() {
    use crate::app::feedback::Action::*;
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.settings.pet = true;
    h.app.settings.minimal = false;
    h.app.settings.clipboard_history = false;
    h.app.settings.island_lyrics = true;
    h.media = crate::smtc::NowPlaying { title:"Track".into(), artist:"Artist".into(), playing:true,
        duration:120., ..Default::default() };
    for _ in 0..60 {h.frame(vec![]);}
    assert_eq!(h.app.pet.dabai_face,13);
    h.app.feedback(Copy);
    h.app.feedback(Paste);
    for _ in 0..58 {h.frame(vec![]);}
    assert_eq!(h.app.pet.dabai_face,92);
    for _ in 0..70 {h.frame(vec![]);}
    assert_eq!(h.app.pet.dabai_face,94);
    h.t += 3.;
    h.frame(vec![]);
    assert_eq!(h.app.pet.dabai_face,13);
    h.app.feedback(Delete);
    h.app.alert("系统音量", "音量 42%", 5, false);
    h.frame(vec![]);
    assert_eq!(h.app.pet.dabai_face,44);
    h.screen_locked = true;
    h.frame(vec![]);
    assert_eq!(h.app.dabai.feedback.face(h.t),None);
    h.app.feedback(Cut);
    h.frame(vec![]);
    h.screen_locked = false;
    h.t += 5.;
    h.frame(vec![]);
    assert_ne!(h.app.face_index(),93);
    assert!(h.app.clipboard.lock().items.is_empty());
}

#[test]
fn feedback_media_switches_and_native_commands_reach_the_painted_face() {
    use crate::app::feedback::Action::*;
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.settings.pet = true;
    h.app.settings.minimal = false;
    h.app.settings.notifications = true;
    h.app.settings.system_hud = true;
    h.app.settings.action_faces = true;
    h.app.settings.island_lyrics = true;
    h.media = crate::smtc::NowPlaying {title:"Track".into(), artist:"Artist".into(), playing:true,
        duration:120., published:Some(crate::smtc::Published { status:true, repeat:Some(false),
        shuffle:Some(false), ..Default::default() }), ..Default::default()};
    for _ in 0..40 {h.frame(vec![]);}
    h.media.playing = false;
    h.frame(vec![]);
    assert_eq!(h.app.pet.dabai_face,Pause as usize);
    h.t += 3.;
    h.frame(vec![]);
    h.media.published.as_mut().unwrap().shuffle = Some(true);
    h.frame(vec![]);
    assert_eq!(h.app.pet.dabai_face,Shuffle as usize);
    h.t += 3.;
    h.frame(vec![]);
    h.media.published.as_mut().unwrap().repeat = Some(true);
    h.frame(vec![]);
    assert_eq!(h.app.pet.dabai_face,Repeat as usize);
    #[cfg(windows)]
    {
        use crate::input::actions;
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        actions::enable(true);
        for (key, mods, id) in [(VK_C,4,92),(VK_X,4,93),(VK_V,4,94),(VK_Z,4,95),
            (VK_Y,4,96),(VK_N,4,97),(VK_F2,0,98),(VK_S,4,100),(VK_DELETE,0,101),
            (VK_F,4,103),(VK_MEDIA_NEXT_TRACK,0,124),(VK_MEDIA_PREV_TRACK,0,125)] {
            h.t += 3.;
            h.frame(vec![]);
            actions::shortcut(key.0.into(), mods);
            h.frame(vec![]);
            assert_eq!(h.app.pet.dabai_face,id, "{}", crate::dabai_face::NAMES[id]);
        }
        actions::enable(false);
        h.t += 3.;
        h.frame(vec![]);
        actions::shortcut(VK_C.0.into(),4);
        h.frame(vec![]);
        assert_ne!(h.app.pet.dabai_face,92);
    }
}

#[test]
fn feedback_actual_capsule_frames() {
    let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS") else {return;};
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.settings.skin=crate::model::Skin::Classic;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.app.settings.pet=true;
    h.app.settings.minimal=false;
    h.app.settings.clipboard_history=false;
    let dir=std::path::Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    let mut raster = feature_raster();
    shoot_feature(&mut h,&mut raster,dir,"edit-idle",60,None,"2026-12-12");
    use crate::app::feedback::Action::*;
    for (name,action) in [("copy",Copy),("paste",Paste),("cut",Cut),("delete",Delete),("undo",Undo),
        ("redo",Redo),("save",Save),("rename",Rename),("search",Search),("next",Next),("pause",Pause),
        ("screen",Screenshot),("camera",CameraOn),("brightness",Brighter),("unlock",Unlock)] {
        h.app.feedback(action);
        shoot_feature(&mut h,&mut raster,dir,&format!("edit-{name}"),85,None,"2026-12-12");
        assert_eq!(h.app.pet.dabai_face,action as usize, "{name}");
    }
}

#[test]
fn feedback_privacy_transitions_distinguish_muting_from_closing() {
    use crate::privacy_activity::{MICROPHONE, CAMERA, MUTE_KNOWN, MUTED};
    let _lock=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.pet=true;
    h.app.settings.dabai.privacy_lights=true;
    h.app.settings.dabai.mic_light=true;
    h.app.settings.dabai.camera_light=true;
    for _ in 0..45 { h.frame(vec![]); }
    for (bits, expected) in [(MICROPHONE|MUTE_KNOWN,Some(129)),(MICROPHONE|MUTE_KNOWN|MUTED,Some(130)),
        (0,None),(CAMERA,Some(131)),(0,Some(132))] {
        h.t+=3.;
        h.frame(vec![]);
        h.app.dabai.privacy.bits.store(bits,std::sync::atomic::Ordering::Release);
        h.frame(vec![]);
        assert_eq!(h.app.dabai.feedback.face(h.t), expected);
    }
}

#[test]
fn music_resident_keeps_one_portrait_and_a_clickable_lyric_slot() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (pet, minimal, shot) in [
        (true, false, "music-row"),
        (true, true, "music-pill"),
        (false, false, "music-standalone"),
    ] {
        let mut h = H::new();
        h.app.settings.skin = crate::model::Skin::Classic;
        h.app.settings.pet = pet;
        h.app.settings.minimal = minimal;
        h.app.settings.island_shape = crate::model::IslandShape::Pill;
        h.app.settings.island_lyrics = true;
        h.app.settings.show_weather = true;
        h.app.weather.snapshot = Some(crate::weather::Snapshot {
            temp: -1., code: 73, day: true, ..Default::default()
        });
        h.quota_accounts(3);
        use crate::bar_layout::{ResidentItem, PET, QUOTA, MUSIC, WEATHER, CLOCK};
        h.app.settings.resident_order = [PET, QUOTA, MUSIC, WEATHER, CLOCK].map(ResidentItem::Builtin).to_vec();
        h.media = crate::smtc::NowPlaying {
            title: "沿着月光航行 - Jino".into(), artist: "Jino".into(), playing: true,
            position: 3., duration: 240., ..Default::default()
        };
        for _ in 0..105 { h.frame(vec![]); }
        if let Some(dir) = std::env::var_os("JINO_STATUS_SHOTS") {
            let mut raster = feature_raster();
            let dir = std::path::Path::new(&dir);
            shoot_feature(&mut h, &mut raster, dir, shot, 12, None, "2026-12-12");
            if pet && !minimal {
                for (skin, name) in [(crate::model::Skin::GlassDark, "music-glass"), (crate::model::Skin::Liquid, "music-liquid")] {
                    h.app.settings.skin = skin;
                    shoot_feature(&mut h, &mut raster, dir, name, 36, None, "2026-12-12");
                }
                h.app.settings.skin = crate::model::Skin::Classic;
                for _ in 0..36 { h.frame(vec![]); }
            }
        }
        let row = h.app.resident.current();
        let resident = pet && !minimal;
        assert_eq!(row.x[crate::bar_layout::PET].is_some(), resident, "{shot}");
        let width = row.widths[crate::bar_layout::MUSIC];
        if resident {
            assert_eq!(width, crate::resident_lyric::TEXT_WIDTH + 24., "no empty portrait slot");
            let centers = [PET, QUOTA, MUSIC, WEATHER, CLOCK].map(|slot| row.x[slot].unwrap());
            assert!(centers.windows(2).all(|c| c[0] < c[1]));
        } else {
            assert!(width > crate::resident_lyric::TEXT_WIDTH + 24.);
        }
        for i in 0..240 {
            h.t += 0.08;
            h.frame(vec![]);
            let portraits = h.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Mesh(m)
                if m.vertices.iter().filter(|v| v.color == egui::Color32::from_rgb(255,219,98)).count() >= 4*18
            )).count();
            assert_eq!(portraits, 1, "{shot}, frame {i}, time {}", h.t);
        }
        let hit = h.ctx.read_response(egui::Id::new(("card",true,"resident-music-open"))).unwrap().interact_rect;
        h.click(egui::pos2(hit.right()-9.,hit.center().y));
        assert!(h.app.open && h.app.page()==crate::app::MUSIC_PAGE);
        assert!(!h.cmds.contains(&crate::app::Cmd::Media(crate::smtc::Transport::Toggle)));
    }
}

#[test]
fn netease_compatibility_card_keeps_transport_and_does_not_offer_seeking() {
    use crate::smtc::{NowPlaying, Published, Transport};
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.opts.fetch_lyrics = false;
    h.app.settings.island_lyrics = true;
    h.app.show_lyrics = true;
    h.media = NowPlaying {
        source: "cloudmusic.exe".into(), title: "沿着月光航行".into(),
        artist: "Jino".into(), playing: true, volume: Some((60, false)),
        published: Some(Published { window_controls: true, ..Default::default() }),
        ..Default::default()
    };
    h.app.show_page(crate::app::MUSIC_PAGE);
    h.hover(H::local(250., 60.), 1.);
    let mut raster = feature_raster();
    use crate::smtc::LyricFallback::{AwaitingLine, Estimated};
    for (timing, shot) in [(AwaitingLine, "netease-card"), (Estimated, "netease-lyrics")] {
        h.media.published.as_mut().unwrap().lyric_fallback = Some(timing);
        h.media.published.as_mut().unwrap().rate = 1.;
        h.media.position = if timing == Estimated { 6. } else { 0. };
        h.app.set_lyrics("沿着月光航行", "Jino", 0., crate::lyrics::parse_lrc(
            "[00:00]风吹过蓝色的海面\n[00:04]沿着月光航行\n[00:10]远处有一座小岛"));
        h.hover(H::local(250., 60.), 0.5);
        if let Some(dir) = std::env::var_os("JINO_STATUS_SHOTS") {
            shoot_feature(&mut h, &mut raster, std::path::Path::new(&dir), shot,
                48, Some(H::local(250., 60.)), "2026-12-14");
        }
        assert_eq!(h.app.island_lyric().is_some(), timing == Estimated);
        assert!(h.ctx.read_response(egui::Id::new(("card-drag", true, "m-seek"))).is_none());
        for (id, action) in [("m-play", Transport::Toggle), ("m-next", Transport::Next), ("m-prev", Transport::Prev)] {
            h.cmds.clear();
            h.click_card_control(id);
            assert_eq!(h.cmds.iter().filter(|c| **c == crate::app::Cmd::Media(action)).count(), 1, "{id}");
        }
        if timing == AwaitingLine {
            h.hover(H::local(310., 88.), 0.5);
            h.wheel(-40.);
            h.hover(H::local(310., 88.), 0.5);
            assert_eq!(h.app.page(), crate::app::MUSIC_PAGE);
            assert_eq!(h.app.ly.browsing_line.map(|v| v.0), Some(1));
            h.cmds.clear();
            h.click_card_control(("lyrics-align", 1usize));
            assert!(h.cmds.iter().all(|c| !matches!(c, crate::app::Cmd::Media(_))));
            assert_eq!(h.app.island_lyric(), Some((1,"沿着月光航行")));
            h.media.playing = false;
            h.frame(vec![]);
            let freeze = h.app.lyric_position();
            h.t += 2.;
            h.frame(vec![]);
            assert_eq!(h.app.lyric_position(), freeze);
            h.media.playing = true;
        }
    }
    h.media.published = Some(Published { timeline: true, status: true, rate: 1., ..Default::default() });
    h.media.position = 11.;
    h.media.duration = 180.;
    h.media.sampled_at = Some(std::time::Instant::now());
    h.frame(vec![]);
    assert!(h.app.ly.line_anchor.is_none());
}

#[test]
fn music_gallery_127(){
 let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
 let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS") else{return};
 let mut h=H::new();h.app.settings.skin=crate::model::Skin::Classic;
 h.app.opts.fetch_lyrics=false;
 h.app.settings.island_lyrics=true;h.app.show_lyrics=true;
 h.media=crate::smtc::NowPlaying{title:"沿途的风".to_owned(),artist:"演示音乐".into(),source:"cloudmusic.exe".into(),duration:240.,position:77.,playing:true,volume:Some((62,false)),..Default::default()};
 h.app.show_page(0);
 h.hover(H::local(160.,64.),0.6);
 h.app.set_lyrics("沿途的风","演示音乐",240.,crate::lyrics::parse_lrc("[01:11]云慢慢越过山坡\n[01:15]沿途的风吹过我身旁\n[01:20]海浪在远处合唱"));
 let mut raster=feature_raster();
 for name in ["music-card","music-volume","music-hidden"]{
    h.app.music_volume_open=name=="music-volume";
    if name=="music-hidden"{h.app.show_lyrics=false;}
    shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),name,64,Some(H::local(160.,64.)),"2026-12-14");
 }
}
#[test]
fn focus_gallery_127(){
 let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
 let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS") else{return};
 let mut h=H::new();h.app.settings.skin=crate::model::Skin::Classic;
 h.app.settings.focus_minutes=25;
 h.app.show_page(1);
 h.app.pomo.remaining=635.;h.app.pomo.running=true;
 let mut raster=feature_raster();
 for name in ["focus-running","focus-paused","focus-break"]{
    if name=="focus-paused"{h.app.pomo.running=false;}
    if name=="focus-break"{h.app.pomo.phase=crate::app::Phase::Rest;h.app.pomo.remaining=140.;}
    shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),name,64,Some(H::local(300.,74.)),"2026-12-14");
 }
}
#[test]
fn live_weather_only_127(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    let report=crate::weather::Snapshot {place:"杭州".into(),temp:14.,feels:Some(13.),code:63,day:true,
        humidity:Some(78),wind:Some(16.),high:Some(18.),low:Some(11.),sunrise:Some("06:48".into()),sunset:Some("17:19".into()),
        days:["今天","明天","周三","周四","周五","周六","周日"].into_iter().map(|label|crate::weather::Day{label:label.into(),high:19.,low:11.,code:2,..Default::default()}).collect(),
        at:chrono::Utc::now().timestamp(),..Default::default()};
    h.app.weather.snapshot=Some(report.clone());h.app.settings.skin=crate::model::Skin::Classic;
    h.app.show_page(8);if std::env::var_os("JINO_STATUS_SHOTS").is_none(){h.hover(H::local(250.,60.),1.);}
    let mut raster=feature_raster();
    let shoot=|h:&mut H,raster:&mut crate::preview_raster::Raster,name:&str|{
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            shoot_feature(h,raster,std::path::Path::new(&dir),name,66,Some(H::local(250.,60.)),"2026-12-14");
        }
    };
    shoot(&mut h,&mut raster,"weather-live");
    assert!(h.ctx.read_response(egui::Id::new(("weather-tour",true))).is_none());
    assert_eq!(h.app.weather.snapshot,Some(report));
}
#[test]
fn island_122_active_row_and_trial_restore_without_changing_themes(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    use crate::bar_layout::{PET,MUSIC,WEATHER,CLOCK};
    let mut h=H::new();
    h.app.settings.skin=crate::model::Skin::Classic;
    h.app.settings.pet=true;h.app.settings.minimal=false;h.app.settings.island_lyrics=true;
    h.app.settings.dabai.atmosphere.active=true;
    h.app.atmosphere.trial=Some((crate::atmosphere::NEW_YEAR,h.t+3.));
    h.media=crate::smtc::NowPlaying{title:"沿着月光航行".into(),artist:"Jino".into(),playing:true,position:3.,duration:240.,..Default::default()};
    let mut raster=feature_raster();
    let shoot=|h:&mut H,raster:&mut crate::preview_raster::Raster,name:&str|{
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            shoot_feature(h,raster,std::path::Path::new(&dir),name,12,None,"2026-12-14");
        }
    };
    for _ in 0..70{h.frame(vec![]);}
    shoot(&mut h,&mut raster,"simple");
    let row=h.app.resident.current();
    assert!(row.x[PET].is_some()&&row.x[MUSIC].is_some());
    assert!(row.x[CLOCK].is_none()&&row.x[WEATHER].is_none());
    h.media=Default::default();
    for _ in 0..150{h.frame(vec![]);}
    assert!(h.app.atmosphere.trial.is_none());assert!(!h.app.ambient_enabled());
    shoot(&mut h,&mut raster,"simple-idle");
    h.app.settings.dabai.atmosphere.active=false;
    h.app.atmosphere.test_transfer=Some(h.t+7.);
    for _ in 0..130{h.frame(vec![]);}
    shoot(&mut h,&mut raster,"downloading");
    assert!(h.app.download_banner());
    h.app.atmosphere.test_transfer=Some(h.t+1.);
    shoot(&mut h,&mut raster,"complete");
    assert!(h.app.download_link());
    for _ in 0..96{h.frame(vec![]);}
    assert!(h.app.resident.current().x[CLOCK].is_some());
    assert!(!h.app.download_banner());
    h.app.settings.minimal=true;h.app.settings.dabai.atmosphere.ambient=true;
    for _ in 0..80{h.frame(vec![]);}
    shoot(&mut h,&mut raster,"strip");
    h.app.settings.dabai.atmosphere.quiet=true;h.app.pomo.running=true;h.app.pomo.phase=crate::app::Phase::Focus;
    assert!(h.app.focus_quiet());h.app.pomo.running=false;assert!(!h.app.focus_quiet());
}

#[test]
fn island_122_drag_begins_on_the_strip_and_never_opens_a_card(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let bounds=crate::display_layout::Bounds{left:0,top:0,right:1920,bottom:1080};
    for dock in crate::model::Dock::ALL {
        let mut h=H::new();
        h.app.settings.dock=dock;
        h.app.settings.pet=false;
        h.app.settings.minimal=true;
        h.app.settings.island_shape=crate::model::IslandShape::Pill;
        let mut screen=Rect::NOTHING;
        for _ in 0..70 {screen=island_drag_frame(&mut h,bounds,1.,None,None);}
        let mut center=h.hit.center()-screen.min.to_vec2();
        if dock==crate::model::Dock::Top{center.y=h.hit.bottom()-3.-screen.min.y;}
        if dock==crate::model::Dock::Bottom{center.y=h.hit.top()+3.-screen.min.y;}
        island_drag_frame(&mut h,bounds,1.,Some(center),Some(true));
        let moved=center+if dock.is_side(){Vec2::new(0.,82.)}else{Vec2::new(82.,0.)};
        for _ in 0..40 {island_drag_frame(&mut h,bounds,1.,Some(moved),None);}
        assert!(h.app.dragging_position(),"{dock:?} {center:?} {:?}",h.hit);
        assert!(!h.app.open && !h.app.effective_minimal());
        assert!(h.hit.width().min(h.hit.height())>=crate::app::BAR_H-2.,"{dock:?} {:?}",h.hit);
        island_drag_frame(&mut h,bounds,1.,Some(moved),Some(false));
        assert!(!h.app.dragging_position()&&!h.app.open&&h.app.settings.minimal);
        assert_ne!(h.app.settings.island_offset,0);
        for _ in 0..45 {island_drag_frame(&mut h,bounds,1.,None,None);}
        assert!(h.app.effective_minimal());
    }
}
#[test]
fn island_122_hover_clock_starts_after_a_pause(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.minimal=false;h.app.settings.pet=true;
    assert_eq!(crate::dabai::Preferences::default().dwell,0.35);
    h.app.settings.dabai.dwell=0.35;
    for _ in 0..60{h.frame(vec![]);}
    let center=h.hit.center();h.hover(center,0.26);assert!(!h.app.open);
    h.hover(center,0.18);assert!(h.app.open);
}

#[test]
fn island_122_compact_input_and_message_light(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.pet=true;h.app.settings.minimal=false;h.app.settings.island_lyrics=true;
    h.app.settings.notifications=true;h.app.settings.system_hud=true;
    h.app.settings.island_shape=crate::model::IslandShape::Pill;
    h.media=crate::smtc::NowPlaying{title:"月光航行".into(),artist:"Jino".into(),playing:true,position:3.,duration:240.,..Default::default()};
    let mut raster=feature_raster();
    for _ in 0..65{h.frame(vec![]);}
    for (k,v,name,key) in [("键盘输入语言","英语","compact-en","英"),("小键盘锁定","已开启","compact-num","1")]{
        h.app.alert(k,v,5,false);
        for _ in 0..12{h.frame(vec![]);}
        assert!(h.app.compact_notices());
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),name,15,None,"2026-12-14");
        }
        assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()==key)),"{key}");
        for _ in 0..150{h.frame(vec![]);}
    }
}

#[test]
fn island_122_overview_and_free_canvas(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    assert_eq!(h.app.settings.island_shape,crate::model::IslandShape::Pill);
    assert_eq!(h.app.settings.skin,crate::model::Skin::Classic);
    h.app.settings.visible_pages.fill(true);
    h.app.settings.dabai.controls_enabled=true;
    h.app.settings.dabai.home_widgets=vec![8,4,1,0];
    h.app.settings.dabai.home_tile_positions.insert(100,[0,130,0]);
    h.app.settings.dabai.home_tile_positions.insert(0,[1,0,0]);
    h.app.settings.dabai.home_tile_sizes.insert(100,[187,95]);
    h.app.settings.dabai.home_tile_sizes.insert(8,[162,45]);
    h.app.settings.dabai.home_tile_sizes.insert(0,[131,36]);
    h.app.dabai.controls=crate::control_page::State::preview(true,true,&[("screen","内置屏幕",Some(68),false)],true);
    h.bt=vec![crate::bt::Device{id:"keyboard".into(),name:"XS98T".into(),connected:true,kind:crate::bt::DeviceKind::Keyboard,..Default::default()}];
    h.power=(Some(89),false);
    h.media.volume=Some((53,false));
    h.app.show_page(8);h.app.choose_tab(&crate::dabai::Tab::Home);h.app.forced_open_until=100.;
    h.hover(H::local(203.,60.),1.);
    h.app.performance.latest.cpu=Some(37.);
    h.app.performance.latest.cpu_mhz=Some(3200.);
    for n in [12.,29.,41.,81.,46.,22.,31.,59.,47.,37.]{
        let mut r=h.app.performance.latest.clone();r.cpu=Some(n);
        h.app.performance.history.push_back((std::time::Instant::now(),r));
    }
    h.app.dabai.home.storage=Some((h.t,256<<30,177<<30));
    let mut raster=feature_raster();
    if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
        shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),"home122",42,None,"2026-12-14");
    }
    h.hover(H::local(103.,58.),0.3);
    h.click_card_control("home-mute");
    assert!(h.cmds.contains(&crate::app::Cmd::ToggleMute));
    for i in [0usize,1] {
        let r=h.ctx.read_response(egui::Id::new(("card-drag",true,("home-level",i)))).unwrap();
        assert!(r.interact_rect.is_positive());
        h.click(r.interact_rect.center());
    }
    assert!(h.cmds.iter().any(|cmd|matches!(cmd,crate::app::Cmd::SetVolume(48..=52))));
    h.click_card_control("home-layout");h.hover(H::local(200.,143.),0.8);
    assert!(h.app.overview_mode());
    h.click_card_control("home-mode");h.hover(H::local(200.,143.),0.4);
    assert!(!h.app.overview_mode());
    let (layout,width)=h.app.home_canvas(h.app.expanded_width());
    assert_eq!(layout.pages,1);
    assert!(width>=h.app.expanded_width());
    assert!(h.ctx.read_response(egui::Id::new(("card",true,"home-widget-next"))).is_none());
    if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
        shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),"custom122",42,None,"2026-12-14");
    }
    h.click_card_control("home-layout");h.hover(H::local(200.,39.),0.6);
    assert!(h.app.overview_mode());
    assert_eq!(h.app.settings.dabai.home_tile_positions[&100],[0,130,0]);
}
#[test]
fn island_122_music_yi_fallback(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.island_lyrics=true;
    h.media=crate::smtc::NowPlaying{title:"月光航行".into(),artist:"Jino".into(),playing:true,position:6.,duration:120.,..Default::default()};
    h.app.set_lyrics("月光航行","Jino",120.,crate::lyrics::parse_lrc("[00:04]ꆈꌠꁱꂷ · 彝文 2026\n[00:28]小岛"));
    for _ in 0..60{h.frame(vec![]);}
    assert_eq!(h.app.island_lyric().map(|(_,l)|l),Some("ꆈꌠꁱꂷ · 彝文 2026"));
    if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
        shoot_feature(&mut h,&mut feature_raster(),std::path::Path::new(&dir),"music-yi",45,None,"2026-12-14");
    }
}

#[test]
fn island_122_weather_warning_gallery(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for (text,name) in [("寒潮蓝色预警","cold"),("高温橙色预警","heat"),("雷暴黄色预警","storm"),("暴雨红色预警","rain")]{
        let mut h=H::new();
        h.app.settings.notifications=true;h.app.settings.visible_pages.fill(true);
        h.app.settings.pet=true;h.app.settings.island_shape=crate::model::IslandShape::Pill;
        for _ in 0..32{h.frame(vec![]);}
        h.app.alert("天气预警",format!("{text}\n演示数据 · 和风天气"),crate::app::WEATHER_PAGE,false);
        for _ in 0..40{h.frame(vec![]);}
        assert!(h.app.notice.as_ref().is_some_and(|a|a.slim_reminder()&&crate::app::App::priority_alert(a)));
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            shoot_feature(&mut h,&mut feature_raster(),std::path::Path::new(&dir),&format!("warn-{name}"),20,None,"2026-12-14");
        }
        h.click_card_control("slim-reminder");
        assert_eq!(h.app.page(),crate::app::WEATHER_PAGE);
    }
}

#[test]
fn island_122_lyric_alignment_gallery(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.island_lyrics=true;
    h.media=crate::smtc::NowPlaying{title:"试听".into(),artist:"Jino".into(),playing:true,position:6.,duration:120.,..Default::default()};
    let mut raster=feature_raster();
    for (name,line) in [("credits","作曲 : 刘葛吾"),("ko","조건 (LOVE OPTIONS)"),("jp","さくら、空の下で。"),("thai","คืนนี้ที่เชียงใหม่"),("tibet","བཀྲ་ཤིས་བདེ་ལེགས།"),("ui","بەبە بۆبۆ بڭب بھب"),("num","第 3 段 · 09:41 / 56%"),("mix","春日 (Live) · 第 2 季")] {
        h.app.set_lyrics("试听","Jino",120.,crate::lyrics::parse_lrc(&format!("[00:04]{line}\n[00:28]下一行")));
        for _ in 0..16{h.frame(vec![]);}
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),&format!("lyric-{name}"),48,None,"2026-12-14");
        }
    }
}

#[test]
fn market_123_edit_home_saves_only_on_command(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.visible_pages.fill(true);
    h.app.settings.dabai.home_widgets=vec![8,4,1,0];
    h.preview_textures=Some(Default::default());
    h.app.settings.dabai.atmosphere.overview=Some(true);
    h.app.settings.save();
    h.app.show_page(8);h.app.choose_tab(&crate::dabai::Tab::Home);
    h.app.forced_open_until=50.;
    let settle=|h:&mut H|h.hover(H::local(209.,33.),0.5);
    let mut raster=feature_raster();
    let shoot=|h:&mut H,raster:&mut crate::preview_raster::Raster,name:&str|{
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            shoot_feature(h,raster,std::path::Path::new(&dir),name,12,None,"2026-12-14");
        }
    };
    settle(&mut h);settle(&mut h);
    h.click_card_control("home-layout");settle(&mut h);
    assert!(h.app.editing_home() && h.app.overview_mode());
    h.click_card_control("home-picker");settle(&mut h);
    h.click_card_control(("pick-board",7usize));settle(&mut h);
    h.click_card_control("home-picker");settle(&mut h);
    assert!(h.app.settings.dabai.atmosphere.board.is_none());
    h.click_card_control("home-mode");settle(&mut h);
    assert!(h.app.editing_home()&&!h.app.overview_mode());
    shoot(&mut h,&mut raster,"editor123");
    let grip=egui::Id::new(("card-drag",true,("home-resize",100usize)));
    let start=h.ctx.read_response(grip).unwrap().rect.center();
    let end=start+egui::vec2(-12.,-10.);
    let mouse=|pos,pressed|egui::Event::PointerButton {pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
    h.hover(start,0.2);h.frame(vec![mouse(start,true)]);h.hover(end,0.2);h.frame(vec![mouse(end,false)]);settle(&mut h);
    assert!(h.app.settings.dabai.home_tile_sizes.is_empty());
    h.click_card_control(("home-remove",8usize));settle(&mut h);
    h.click_card_control("home-picker");settle(&mut h);
    shoot(&mut h,&mut raster,"picker123");
    h.click_card_control(("pick-home",crate::app::PERFORMANCE_PAGE));settle(&mut h);
    h.app.settings.save();
    assert_eq!(crate::model::Settings::load().dabai.home_widgets,vec![8,4,1,0]);
    h.click_card_control("home-picker");settle(&mut h);
    h.click_card_control("home-save");settle(&mut h);
    assert!(!h.app.editing_home()&&!h.app.overview_mode());
    if let Some(pending)=&mut h.preview_textures {
        raster.update_textures(&std::mem::take(pending));
    }
    shoot(&mut h,&mut raster,"saved123");
    let saved=crate::model::Settings::load().dabai;
    assert_eq!(saved.home_widgets,vec![4,1,0,crate::app::PERFORMANCE_PAGE]);
    assert_eq!(saved.home_tile_sizes[&100],[110,85]);
    assert_eq!(saved.atmosphere.overview,Some(false));
    h.click_card_control("home-layout");settle(&mut h);
    h.click_card_control(("home-remove",4usize));settle(&mut h);
    h.click_card_control("home-align");settle(&mut h);
    h.click_card_control("home-layout");settle(&mut h);
    assert!(!h.app.editing_home());
    assert_eq!(h.app.settings.dabai.home_widgets,saved.home_widgets);
    h.click_card_control("home-layout");settle(&mut h);
    h.click_card_control("home-mode");settle(&mut h);
    h.click_card_control("home-save");settle(&mut h);
    assert_eq!(crate::model::Settings::load().dabai.atmosphere.overview,Some(true));
}

#[test]
fn market_123_sweep_selects_the_current_source(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();
    h.app.settings.notifications=true;
    h.app.settings.wechat_notifications=true;
    h.app.settings.dingtalk_notifications=true;
    h.app.settings.dabai.atmosphere.message_light=true;
    for _ in 0..55{h.frame(vec![]);}
    for (source,tag) in [(crate::messenger::Messenger::Wechat,"wechat"),(crate::messenger::Messenger::DingTalk,"ding")]{
        h.app.receive_messenger_reminder(crate::messenger::Unread::of(source));
        h.app.desk.pending.as_mut().unwrap().1=std::time::Instant::now();
        h.frame(vec![]);
        assert!(h.app.dabai.peek.is_some());
        let pal=h.app.atmosphere.brand.unwrap();
        if tag=="wechat"{assert!(pal[1].g()>pal[1].b());}else{assert!(pal[1].b()>pal[1].g());}
        if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
            shoot_feature(&mut h,&mut feature_raster(),std::path::Path::new(&dir),&format!("sweep-{tag}"),46,None,"2026-12-14");
        }
    }
    h.app.desk.add("Test Client","","",crate::capsule_desk::Target::Windows{client:None,unread:None,app_id:"test.unknown".into(),chat:String::new()},true);
    h.app.desk.pending.as_mut().unwrap().1=std::time::Instant::now();
    h.frame(vec![]);
    assert!(h.app.atmosphere.brand.is_none());
    if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
        shoot_feature(&mut h,&mut feature_raster(),std::path::Path::new(&dir),"sweep-default",46,None,"2026-12-14");
    }
}

#[test]
fn market_123_messenger_palettes_are_distinct() {
    use crate::message_source::Source;
    let mut seen=Vec::new();
    for source in Source::all() {
        if source==Source::Mail {
            assert!(source.sweep().is_none());
            continue;
        }
        assert_eq!(Source::identify(source.name(), ""), Some(source));
        let tones=source.sweep().unwrap();
        assert_ne!(tones[0],tones[1]);
        assert_ne!(tones[1],tones[2]);
        assert!(!seen.contains(&tones), "duplicate gradient for {source:?}");
        seen.push(tones);
    }
    assert_eq!(seen.len(),10);
    assert!(Source::Windows(usize::MAX).sweep().is_none());
}

#[test]
fn separate_transfer_127(){
 let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
 let mut h=H::new();h.app.settings.skin=crate::model::Skin::Classic;
 h.app.settings.clipboard_history=true;
 h.app.show_page(3);h.app.forced_open_until=30.;
 let mut raster=feature_raster();
 for name in ["shelf-card","shelf-populated","clip-card","clip-empty-card","clip-off-card"]{
   match name{
     "shelf-populated"=>{h.app.shelf.items=vec!["会议笔记.txt".into(),"出行计划.pdf".into(),"设计稿.svg".into()];},
     "clip-card"=>{
       h.app.set_page_visible(3,false);assert!(h.app.toolbar(false).contains(&crate::dabai::Tab::Clipboard));
       h.app.choose_tab(&crate::dabai::Tab::Clipboard);
       let mut history=h.app.clipboard.lock();
       history.items.clear();
       for (i,t) in ["今天的工作已完成","https://github.com/XUAN-JI-01/jino-island","周三碰面\n记得带上设计稿","新年皮肤配色方案"].iter().enumerate(){history.push(t,&format!("12:3{i}"));}
       history.items[0].pinned=true;
     },
     "clip-empty-card"=>h.app.clipboard.lock().items.clear(),
     "clip-off-card"=>h.app.settings.clipboard_history=false,
     _=>{}
   }
   if let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS"){
     shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),name,45,Some(H::local(150.,64.)),"2026-12-14");
   }else{h.hover(H::local(150.,64.),0.7);}
   assert!(h.ctx.read_response(egui::Id::new(("card",true,("shelf-tab",1usize)))).is_none());
   if name=="clip-card"{assert!(h.ctx.read_response(egui::Id::new(("card",true,"clip-clear"))).is_some());}
 }
}

#[test]
fn festival_views_127(){
 let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
 let Some(dir)=std::env::var_os("JINO_STATUS_SHOTS")else{return};
 let mut h=H::new();h.app.settings.skin=crate::model::Skin::Classic;
 h.app.settings.dabai.atmosphere.pack=crate::atmosphere::NEW_YEAR;
 h.app.show_page(1);h.app.forced_open_until=10.;
 let mut raster=feature_raster();
 shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),"newyear-focus",54,Some(H::local(248.,73.)),"2026-12-14");
 h.app.choose_tab(&crate::dabai::Tab::Controls);
 shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),"newyear-controls",48,Some(H::local(248.,73.)),"2026-12-14");
 h.app.show_page(crate::app::SHELF_PAGE);
 shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),"newyear-shelf",48,Some(H::local(248.,73.)),"2026-12-14");
 h.app.settings.clipboard_history=true;
 h.app.choose_tab(&crate::dabai::Tab::Clipboard);
 h.app.clipboard.lock().push("新年皮肤配色方案","12:33");
 shoot_feature(&mut h,&mut raster,std::path::Path::new(&dir),"newyear-clipboard",48,Some(H::local(248.,73.)),"2026-12-14");
 let mut h=H::new();
 let mut raster=crate::preview_raster::Raster::new(1200,380);
 for (i,skin) in [crate::model::Skin::Classic,crate::model::Skin::GlassDark,crate::model::Skin::Liquid,crate::model::Skin::Classic].into_iter().enumerate(){
  h.app.settings.skin=skin;
  h.app.settings.island_shape=crate::model::IslandShape::Pill;
  h.app.settings.dabai.atmosphere.pack=if i==3{crate::atmosphere::NEW_YEAR}else{0};
  for frame in 0..31{
    let raw=egui::RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,Vec2::new(600.,190.))),time:Some((frame+31*i) as f64/60.),viewports:std::iter::once((egui::ViewportId::ROOT,egui::ViewportInfo{native_pixels_per_point:Some(2.),..Default::default()})).collect(),..Default::default()};
    let out=h.ctx.run(raw,|ctx|{egui::CentralPanel::default().show(ctx,|ui|{h.app.resident_order_settings(ui);});});
    raster.update_textures(&out.textures_delta);
    if frame==30{
       raster.buf.fill([0.1,0.1,0.1,1.]);raster.draw(&h.ctx.tessellate(out.shapes,out.pixels_per_point),out.pixels_per_point);
       let mut rgba=Vec::new();raster.to_rgba8(&mut rgba);
       image::save_buffer(std::path::Path::new(&dir).join(format!("theme{i}.png")),&rgba,1200,380,image::ColorType::Rgba8).unwrap();
    }
  }
 }
}

#[test]
fn board_127_moves_resizes_and_persists_on_save(){
    let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.settings.dabai.atmosphere.overview=Some(true);
    h.app.show_page(0);h.app.choose_tab(&crate::dabai::Tab::Home);h.app.forced_open_until=100.;
    let settle=|h:&mut H|h.hover(H::local(214.,186.),0.32);
    settle(&mut h);settle(&mut h);
    h.click_card_control("home-layout");settle(&mut h);
    h.click_card_control("home-picker");settle(&mut h);
    h.click_card_control(("pick-board",7usize));settle(&mut h);
    h.click_card_control("home-picker");settle(&mut h);
    let drag=|h:&mut H,id:egui::Id,delta:egui::Vec2|{
        let start=h.ctx.read_response(id).unwrap().interact_rect.center();
        let end=start+delta;
        let button=|pos,pressed|egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()};
        h.hover(start,0.1);h.frame(vec![button(start,true)]);h.hover(start+delta*0.5,0.12);h.hover(end,0.2);h.frame(vec![button(end,false)]);settle(h);
    };
    drag(&mut h,egui::Id::new(("card",true,("overview-slot",4usize))),egui::vec2(121.,5.));
    drag(&mut h,egui::Id::new(("card-drag",true,("slot-size",4usize))),egui::vec2(19.,7.));
    h.app.settings.save();
    assert!(crate::model::Settings::load().dabai.atmosphere.board.is_none());
    h.click_card_control("home-save");settle(&mut h);
    let board=crate::model::Settings::load().dabai.atmosphere.board.unwrap();
    assert_eq!(board.len(),9);
    let t=board.iter().find(|t|t[0]==4).unwrap();
    assert!(t[1]>210 && t[3]>107,"{t:?}");
    h.click_card_control("home-layout");settle(&mut h);
    h.click_card_control("home-picker");settle(&mut h);
    h.click_card_control(("pick-board",3usize));settle(&mut h);
    h.click_card_control("home-layout");settle(&mut h);
    assert_eq!(h.app.settings.dabai.atmosphere.board.as_ref(),Some(&board));
}

#[test]
fn clipboard_independent_127(){
 let _guard=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
 let mut h=H::new();
 h.app.settings.clipboard_history=true;
 h.app.set_page_visible(3,false);
 h.app.settings.save();
 let loaded=crate::model::Settings::load();
 assert!(loaded.clipboard_history&&!loaded.visible_pages[3]);
 let dest=crate::model::config_dir().join("settings.txt");
 let legacy=std::fs::read_to_string(&dest).unwrap().lines().filter(|l|!l.starts_with("clipboard_independent")).collect::<Vec<_>>().join("\n");
 std::fs::write(dest,legacy).unwrap();
 assert!(!crate::model::Settings::load().clipboard_history);
}
