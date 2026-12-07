use super::{egui, ENV_LOCK, H};
use crate::{bar_layout as bar, idle_resident::Preferences, model::Dock, side_dock::SideItem};

fn configure(h: &mut H) {
    h.app.settings.pet = true;
    h.app.settings.show_clock = true;
    h.app.settings.show_battery = true;
    h.app.settings.minimal = false;
    h.app.settings.dabai.auto_edge = false;
    h.app.settings.dabai.idle_fold = Preferences {
        enabled: true, delay: 5, keep: vec![bar::CLOCK.to_string()], ..Default::default()
    };
    h.power = (Some(74), false);
    h.frame(vec![]);
}

#[test]
fn idle_fold_four_docks_restore_on_hover_and_keep_saved_order() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for dock in [Dock::Top, Dock::Bottom, Dock::Left, Dock::Right] {
        let mut h = H::new();
        h.app.settings.dock = dock;
        h.app.settings.resident_order = vec![bar::BATTERY.into(), bar::CLOCK.into(), bar::PET.into()];
        configure(&mut h);
        let order = h.app.settings.resident_order.clone();
        assert!(!h.app.folding_residents());
        h.t += 5.1;
        h.frame(vec![]);
        assert!(h.app.folding_residents(), "{dock:?}");
        if dock.is_side() {
            assert_eq!(h.app.side_resident_rows(None).as_slice(), &[(SideItem::Clock, 32.)]);
        } else {
            let row = &h.app.resident.target;
            assert!(row.x[bar::CLOCK].is_some());
            assert!(row.x[bar::PET].is_none() && row.x[bar::BATTERY].is_none());
        }
        let point = h.hit.center();
        h.cursor = Some(point);
        h.frame(vec![egui::Event::PointerMoved(point)]);
        assert!(!h.app.folding_residents(), "{dock:?} hover");
        assert_eq!(h.app.settings.resident_order, order);
        if dock.is_side() {
            let rows = h.app.side_resident_rows(None);
            assert_eq!(rows[0].0, SideItem::Battery);
            assert_eq!(rows[1].0, SideItem::Clock);
            assert_eq!(rows[2].0, SideItem::Pet);
        } else {
            let row = &h.app.resident.target;
            assert!(row.x[bar::BATTERY] < row.x[bar::CLOCK] && row.x[bar::CLOCK] < row.x[bar::PET]);
        }
    }
}

#[test]
fn idle_fold_rotation_keeps_the_frame_and_fixed_items_stationary() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for dock in [Dock::Top, Dock::Left] {
        let mut h = H::new();
        h.app.settings.dock = dock;
        configure(&mut h);
        h.app.settings.dabai.idle_fold.rotate = true;
        h.app.settings.dabai.idle_fold.interval = 3;
        h.t += 5.2;
        h.frame(vec![]);
        for _ in 0..75 { h.frame(vec![]); }
        let geometry = |h: &H| {
            if dock.is_side() {
                let rows=h.app.side_resident_rows(None);
                assert_eq!(rows.len(), 2);
                assert_eq!(rows[0].0, SideItem::Clock);
                (h.app.side_bar_len(), rows[0].1, rows[1].0 == SideItem::Pet)
            } else {
                let row=h.app.resident.current();
                assert_eq!(row.x.iter().flatten().count(), 2);
                (row.width, row.x[bar::CLOCK].unwrap(), row.x[bar::PET].is_some())
            }
        };
        let first = geometry(&h);
        h.t += 3.;
        h.frame(vec![]);
        let next = geometry(&h);
        assert_eq!(first.0, next.0);
        assert!((first.1-next.1).abs()<0.05, "fixed item moved visually: {first:?} -> {next:?}");
        assert_ne!(first.2,next.2);
        h.t += 3.;
        h.frame(vec![]);
        let again=geometry(&h);
        assert_eq!((again.0,again.2), (first.0,first.2));
        assert!((again.1-first.1).abs()<0.05);
    }
}

#[test]
fn idle_fold_precedes_edge_docking_then_notifications_restore_the_whole_row() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h=H::new();
    configure(&mut h);
    h.app.settings.dabai.auto_edge = true;
    h.app.settings.dabai.edge_delay = 5;
    h.t += 5.2;
    h.frame(vec![]);
    assert!(h.app.folding_residents() && !h.app.dabai.hidden);
    h.t += 3.8;
    h.frame(vec![]);
    assert!(h.app.folding_residents() && !h.app.dabai.hidden);
    h.t += 2.;
    h.frame(vec![]);
    assert!(h.app.dabai.hidden);
    h.app.settings.wechat_notifications=true;
    h.app.receive_wechat_reminder();
    h.frame(vec![]);
    assert!(!h.app.dabai.hidden);
    assert!(!h.app.folding_residents());
    h.frame(vec![]);
    let row=&h.app.resident.target;
    assert!(row.x[bar::PET].is_some() && row.x[bar::CLOCK].is_some() && row.x[bar::BATTERY].is_some());
}

#[test]
fn idle_fold_preserves_unknown_saved_choices_and_skips_missing_music() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h=H::new();
    configure(&mut h);
    let prefs=&mut h.app.settings.dabai.idle_fold;
    prefs.keep=vec![bar::MUSIC.to_string(),"account:offline".into(),"future:next".into()];
    h.app.settings.save();
    let restored=crate::model::Settings::load();
    assert_eq!(restored.dabai.idle_fold, h.app.settings.dabai.idle_fold);
    let legacy:crate::dabai::Preferences=serde_json::from_str(r#"{"edge_delay":84,"auto_edge":true}"#).unwrap();
    assert!(!legacy.idle_fold.enabled && legacy.auto_edge && legacy.edge_delay==84);
    h.t+=5.1;
    h.frame(vec![]);
    let row=&h.app.resident.target;
    assert_eq!(row.x.iter().flatten().count(),1);
    assert!(row.x[bar::MUSIC].is_none());
    h.app.settings.dabai.idle_fold.enabled=false;
    h.frame(vec![]);
    assert!(h.app.resident.target.x.iter().flatten().count()>=3);
}

#[test]
fn idle_fold_settings_switches_select_multiple_items_and_expose_the_interval() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    fn draw(h: &mut H, events: Vec<egui::Event>) -> Vec<(String, egui::Pos2)> {
        h.t += 0.2;
        let raw = egui::RawInput {
            time: Some(h.t), events, focused: true,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640., 1500.))),
            ..Default::default()
        };
        let out=h.ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| h.app.idle_fold_settings(ui));
        });
        out.shapes.into_iter().filter_map(|s| match s.shape {
            egui::Shape::Text(t) => Some((t.galley.text().to_owned(),t.visual_bounding_rect().center())),
            _ => None,
        }).collect()
    }
    fn click(h:&mut H, label:&str) {
        let labels=draw(h,vec![]);
        let pos=labels.iter().rev().find(|(text,_)|text==label)
            .unwrap_or_else(||panic!("missing {label} in {labels:?}")).1;
        draw(h,vec![egui::Event::PointerMoved(pos)]);
        for pressed in [true,false] {
            draw(h,vec![egui::Event::PointerButton{pos,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}]);
        }
        draw(h,vec![]);
    }
    draw(&mut h,vec![]);
    assert!(!h.app.settings.dabai.idle_fold.enabled);
    click(&mut h,"闲置时折叠");
    assert!(h.app.settings.dabai.idle_fold.enabled);
    click(&mut h,"折叠时保留的内容");
    click(&mut h,"音乐和歌词");
    let prefs=&h.app.settings.dabai.idle_fold;
    for id in [bar::PET,bar::CLOCK,bar::MUSIC] {assert!(prefs.keeps(bar::ResidentKey::Builtin(id)));}
    click(&mut h,"Jino");
    assert!(!h.app.settings.dabai.idle_fold.keeps(bar::ResidentKey::Builtin(bar::PET)));
    click(&mut h,"轮播其余内容");
    assert!(h.app.settings.dabai.idle_fold.rotate);
    assert!(draw(&mut h,vec![]).iter().any(|(text,_)|text=="轮播间隔"));
}
