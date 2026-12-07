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
        ("键盘输入语言", "中文", "切换输入法"), ("键盘输入语言", "英语", "切换输入法"),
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
    assert_eq!(h.app.pet.dabai_face, 28, "queued language must not overrule the current task reminder");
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
        ("电源已连接", "当前电量 71%", 29),
        ("已切换电池供电", "当前电量 70%", 53),
        ("网络连接", "以太网 · 网络已断开", 52),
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
        let bounds:Vec<_>=eyes.filter(|m| m.vertices.len()==5*4 && m.indices.len()==5*6).map(|m|m.calc_bounds()).collect();
        assert!(bounds.iter().any(|r|r.center().x<slot.center().x-2.) &&
                bounds.iter().any(|r|r.center().x>slot.center().x+2.), "{dock:?}: two eyes in {slot:?}");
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
