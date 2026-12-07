use super::*;
use crate::{
    bar_layout::{self as bar, ResidentItem as Item},
    bt::{Device, DeviceKind},
    model::{Dock, Settings},
};

fn source_id(ui: &egui::Ui, item: &Item) -> egui::Id {
    match item {
        Item::Builtin(slot) => ui.id().with(("resident-icon", slot)),
        _ => ui.id().with(("resident-source", item)),
    }
}

fn settings_frame(h: &mut H, width: f32, events: Vec<egui::Event>, items: &[Item]) -> Vec<Rect> {
    let mut cells = Vec::new();
    h.t += 1. / 60.;
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 250.))),
        time: Some(h.t),
        events,
        focused: true,
        ..Default::default()
    };
    let out = h.ctx.run(raw, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            h.app.resident_order_settings(ui);
            cells = items
                .iter()
                .map(|item| {
                    ctx.read_response(source_id(ui, item))
                        .expect("each candidate has a drag target")
                        .rect
                })
                .collect();
        });
    });
    h.shapes = out.shapes;
    cells
}

fn mouse(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

#[test]
fn dormant_payroll_and_ai_title_appear_where_their_settings_chips_were_dropped() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.quota_accounts(1);
    h.app.set_page_visible(6, true);
    h.app.settings.dabai.jimeng_enabled = true;
    h.app.settings.dabai.jimeng_pinned = true;
    h.app.settings.pet = false;
    let account = Item::Account("preview-0".into());
    let pay = Item::Builtin(bar::PAYROLL);
    let ai = Item::Builtin(bar::AGENT_TITLE);
    let keys = [account.clone(), pay.clone(), ai.clone(), Item::Jimeng];
    let frame = |h: &mut H, events| settings_frame(h, 1320., events, &keys);
    frame(&mut h, Vec::new());
    for (from, to) in [(2, 0), (1, 2), (0, 1)] {
        let cells = frame(&mut h, Vec::new());
        let start = cells[from].center();
        let target = cells[to].center() - egui::vec2(1., 0.);
        frame(
            &mut h,
            vec![egui::Event::PointerMoved(start), mouse(start, true)],
        );
        frame(
            &mut h,
            vec![egui::Event::PointerMoved(start + egui::vec2(0., 8.))],
        );
        frame(&mut h, vec![egui::Event::PointerMoved(target)]);
        frame(&mut h, Vec::new());
        frame(&mut h, vec![mouse(target, false)]);
    }
    assert!(h.app.resident_session_title().is_none() && !h.app.payroll_pinned());
    assert_eq!(
        h.app
            .settings
            .resident_order
            .iter()
            .filter(|k| keys.contains(k))
            .cloned()
            .collect::<Vec<_>>(),
        keys
    );
    assert_eq!(
        Settings::load().resident_order,
        h.app.settings.resident_order
    );
    h.app.set_page_visible(crate::app::PAYROLL_PAGE, true);
    h.app.settings.dabai.payroll =
        serde_json::from_value(serde_json::json!({"pin":true,"monthly":5000})).unwrap();
    h.app.settings.dabai.show_session_title = true;
    let now = std::time::Instant::now();
    h.app.desk.sessions.push_back(crate::capsule_desk::Session {
        event: serde_json::from_value(serde_json::json!({
            "agent":"Codex","stage":"Running","session":"fixture", "workspace":"fly-island","activity":"","details":""
        })).unwrap(),
        seen: now, first: now, at: chrono::Utc::now().timestamp(),
    });
    for _ in 0..12 {
        h.frame(Vec::new());
    }
    assert_eq!(h.app.resident_session_title(), Some("fly-island"));
    let physical = keys.map(|key| {
        h.app.resident.target.x[h.app.slot_for_resident_item(key.as_key()).unwrap()].unwrap()
    });
    assert!(
        physical.windows(2).all(|pair| pair[0] < pair[1]),
        "reappearing chips must use their saved order, got {physical:?}"
    );
}

#[test]
fn last_hidden_chip_can_be_reached_by_dragging_at_the_edge_and_persists_on_release() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.quota_accounts(7);
    h.app.quota.config.accounts.last_mut().unwrap().pinned = false;
    let source = Item::Builtin(bar::BATTERY);
    let last = Item::Builtin(bar::AGENT_TITLE);
    let lookup = [
        source.clone(),
        last.clone(),
        Item::Builtin(bar::PAYROLL),
        Item::Builtin(bar::BELL),
        Item::Account("preview-6".into()),
        Item::Jimeng,
    ];
    let width = 326.;
    let frame = |h: &mut H, events| settings_frame(h, width, events, &lookup);
    frame(&mut h, Vec::new());
    let before = frame(&mut h, Vec::new());
    assert!(before[0].min.x > 0. && before[1].min.x > width);
    let start = before[0].center();
    frame(
        &mut h,
        vec![egui::Event::PointerMoved(start), mouse(start, true)],
    );
    frame(
        &mut h,
        vec![egui::Event::PointerMoved(start + egui::vec2(9., 0.))],
    );
    let edge = egui::pos2(width - 13., start.y);
    frame(&mut h, vec![egui::Event::PointerMoved(edge)]);
    let mut cells = before;
    for _ in 0..170 {
        cells = frame(&mut h, Vec::new());
        if cells[1].center().x < width - 16. {
            break;
        }
    }
    assert!(
        cells[1].center().x < width - 12.,
        "right edge should have scrolled the actual last cell into view: {:?}",
        cells[1]
    );
    let drop_at = cells[1].center() + egui::vec2(2., 0.);
    frame(&mut h, vec![egui::Event::PointerMoved(drop_at)]);
    frame(&mut h, Vec::new());
    frame(&mut h, vec![mouse(drop_at, false)]);
    assert_eq!(h.app.settings.resident_order.last(), Some(&source));
    assert_eq!(
        Settings::load().resident_order,
        h.app.settings.resident_order,
        "release must save without an extra click"
    );
}

#[test]
fn mixed_sources_follow_their_identity_on_all_edges_after_an_account_or_device_goes_away() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.quota_accounts(2);
    let a = Item::Account("preview-0".into());
    let b = Item::Account("preview-1".into());
    h.app.quota.config.accounts[1].provider = h.app.quota.config.accounts[0].provider;
    h.app.quota.config.jimeng_position = Some(1);
    h.app.set_page_visible(6, true);
    h.app.settings.dabai.jimeng_enabled = true;
    h.app.settings.dabai.jimeng_pinned = true;
    h.app.set_page_visible(crate::app::BLUETOOTH_PAGE, true);
    h.app.settings.show_bluetooth = true;
    h.app.settings.pet = false;
    h.app.settings.show_clock = true;
    h.app.settings.show_battery = false;
    let mouse = Item::Wireless("test-mouse".into());
    let keyboard = Item::Wireless("test-keyboard".into());
    h.bt = vec![
        Device {
            id: "test-mouse".into(),
            name: "Mouse".into(),
            kind: DeviceKind::Mouse,
            battery: Some(35),
            ..Default::default()
        },
        Device {
            id: "test-keyboard".into(),
            name: "Keyboard".into(),
            battery: Some(72),
            ..Default::default()
        },
    ];
    let clock = Item::Builtin(bar::CLOCK);
    let ordered = vec![
        keyboard.clone(),
        b.clone(),
        clock.clone(),
        mouse.clone(),
        Item::Jimeng,
        a.clone(),
    ];
    h.app.settings.resident_order = ordered.clone();
    for dock in [Dock::Top, Dock::Bottom, Dock::Left, Dock::Right] {
        h.app.settings.dock = dock;
        for _ in 0..10 {
            if dock.is_side() {
                side_frame(&mut h, None);
            } else {
                h.frame(Vec::new());
            }
        }
        if dock.is_side() {
            let panel = side_frame(&mut h, None).hit;
            let mut seen = Vec::new();
            for y in panel.top().ceil() as i32..panel.bottom().ceil() as i32 {
                let key = h
                    .app
                    .side_resident_slot_at(egui::pos2(panel.center().x, y as f32), panel)
                    .and_then(|slot| h.app.resident_item_for_slot(slot));
                if let Some(key) =
                    key.filter(|key| ordered.contains(key) && seen.last() != Some(key))
                {
                    seen.push(key);
                }
            }
            assert_eq!(
                seen, ordered,
                "side hit areas must follow the visual order on {dock:?}"
            );
        } else {
            let mut painted = ordered
                .iter()
                .map(|key| {
                    let slot = h.app.slot_for_resident_item(key.as_key()).unwrap();
                    assert_eq!(h.app.resident_item_for_slot(slot).as_ref(), Some(key));
                    (h.app.resident.target.x[slot].unwrap(), key.clone())
                })
                .collect::<Vec<_>>();
            painted.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert_eq!(
                painted.into_iter().map(|(_, k)| k).collect::<Vec<_>>(),
                ordered,
                "horizontal chip order"
            );
        }
    }
    h.app.quota.config.accounts[1].pinned = false;
    h.app.settings.show_clock = false;
    h.app.settings.resident_date = crate::model::ResidentDate::Off;
    h.bt[0].connected = false;
    for _ in 0..4 {
        side_frame(&mut h, None);
    }
    assert_eq!(h.app.slot_for_resident_item(b.as_key()), None);
    assert_eq!(
        h.app.resident_item_for_slot(bar::CLOCK),
        None,
        "a vanished side chip cannot finish an in-flight drag"
    );
    assert_eq!(h.app.slot_for_resident_item(mouse.as_key()), None);
    assert!(h.app.slot_for_resident_item(keyboard.as_key()).is_some());
    assert!(
        h.app.settings.resident_order.contains(&mouse)
            && h.app.settings.resident_order.contains(&b)
    );
    h.app.quota.config.accounts[1].pinned = true;
    h.bt[0].connected = true;
    h.bt[0].battery = Some(87);
    for _ in 0..4 {
        side_frame(&mut h, None);
    }
    assert_eq!(
        h.app.slot_for_resident_item(mouse.as_key()),
        Some(bar::SECOND_WIRELESS)
    );
    assert_eq!(
        h.app.slot_for_resident_item(keyboard.as_key()),
        Some(bar::BLUETOOTH)
    );
    assert_eq!(h.app.settings.resident_order, ordered);
}

#[test]
fn stable_ids_with_delimiters_round_trip_and_the_legacy_field_remains_usable() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let first = Item::Account("profile,甲:1".into());
    let second = Item::Wireless("win:key,1\n蓝牙".into());
    let mut keys = bar::DEFAULT_ORDER.map(Item::Builtin).to_vec();
    let quotas = keys
        .iter()
        .position(|e| e == &Item::Builtin(bar::QUOTA))
        .unwrap();
    keys.splice(quotas..=quotas, [first, Item::Jimeng]);
    let device = keys
        .iter()
        .position(|e| e == &Item::Builtin(bar::BLUETOOTH))
        .unwrap();
    keys[device] = second;
    h.app.settings.resident_order = keys.clone();
    h.app.settings.save();
    assert_eq!(Settings::load().resident_order, keys);
    let file = crate::model::config_dir().join("settings.txt");
    let raw = std::fs::read_to_string(&file).unwrap();
    let field = |prefix: &str| raw.lines().find(|l| l.starts_with(prefix)).unwrap();
    let legacy = field("resident_order=");
    let detailed = field("resident_order_items=");
    std::fs::write(&file, format!("{detailed}\n{legacy}\n")).unwrap();
    assert_eq!(Settings::load().resident_order, keys);
    std::fs::write(&file, format!("resident_order_items=broken\n{legacy}\n")).unwrap();
    assert_eq!(
        Settings::load().resident_order,
        bar::DEFAULT_ORDER.map(Item::Builtin)
    );
}
