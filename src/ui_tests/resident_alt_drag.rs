use super::{egui, island_drag_frame, Env, ENV_LOCK, H, WIN_H, WIN_W};
use crate::{
    bar_layout::{ResidentItem, CLOCK, PET},
    display_layout::{self, Bounds},
    model::{Dock, IslandShape, Settings, Skin},
    side_dock,
};
use egui::{Pos2, Rect, Vec2};

const MONITOR: Bounds = Bounds {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1080,
};

#[derive(Clone, Copy)]
enum Alt {
    Up,
    Native,
    Egui,
}
#[derive(Clone, Copy)]
enum Input {
    Move,
    Press,
    Release,
    Escape,
}

fn frame(h: &mut H, cursor: Option<Pos2>, alt: Alt, input: Input) {
    let dock = h.app.settings.dock;
    let size = if dock.is_side() {
        egui::vec2(side_dock::SIDE_W, side_dock::SIDE_H)
    } else {
        egui::vec2(WIN_W, WIN_H)
    };
    let offset = h.app.placement_offset();
    let (x, y) = if dock.is_side() {
        display_layout::side_origin(
            MONITOR,
            dock,
            (size.x, size.y),
            side_dock::SIDE_HALF_EXTENT,
            1.,
            offset,
        )
    } else {
        display_layout::horizontal_origin(MONITOR, dock, 1., offset)
    }
    .unwrap();
    let origin = egui::vec2(x as f32, y as f32) + h.app.drag_window_offset();
    let screen = Rect::from_min_max(Pos2::ZERO - origin, egui::pos2(1920., 1080.) - origin);
    let win = Rect::from_min_size(Pos2::ZERO, size);
    let modifiers = egui::Modifiers {
        alt: matches!(alt, Alt::Egui),
        ..Default::default()
    };
    let mut events = cursor
        .map(egui::Event::PointerMoved)
        .into_iter()
        .collect::<Vec<_>>();
    match input {
        Input::Press | Input::Release => events.push(egui::Event::PointerButton {
            pos: cursor.unwrap(),
            button: egui::PointerButton::Primary,
            pressed: matches!(input, Input::Press),
            modifiers,
        }),
        Input::Escape => events.push(egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: Some(egui::Key::Escape),
            pressed: true,
            repeat: false,
            modifiers,
        }),
        Input::Move => {}
    }
    h.t += 1. / 60.;
    let raw = egui::RawInput {
        screen_rect: Some(win),
        time: Some(h.t),
        events,
        modifiers,
        focused: true,
        ..Default::default()
    };
    let env = Env {
        t: h.t,
        clock: "09:41:00".into(),
        today: "2026-12-04".into(),
        cursor,
        screen: Some(screen),
        desktop_cursor: cursor.map(|p| {
            (
                (p.x + origin.x).round() as i32,
                (p.y + origin.y).round() as i32,
            )
        }),
        resident_alt_down: matches!(alt, Alt::Native),
        bt_ready: true,
        ..Default::default()
    };
    let output = h.ctx.run(raw, |ctx| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                let out = h.app.frame(ui, win, &env);
                h.hit = out.hit;
                h.cmds.extend(out.cmds);
            });
    });
    h.shapes = output.shapes;
}

fn fixture(dock: Dock) -> H {
    let mut h = H::new();
    let settings = &mut h.app.settings;
    settings.skin = Skin::Classic;
    settings.island_shape = IslandShape::Pill;
    settings.dock = dock;
    settings.island_offset = 0;
    settings.pet = true;
    settings.minimal = false;
    settings.show_clock = true;
    settings.clock_seconds = false;
    settings.dabai.auto_edge = false;
    settings.dabai.jimeng_enabled = false;
    // Preserve a disconnected device while rearranging the two items we can actually see.
    settings.resident_order = vec![
        PET.into(),
        ResidentItem::Wireless("offline-fixture".into()),
        CLOCK.into(),
    ];
    settings.save();
    for _ in 0..70 {
        frame(&mut h, None, Alt::Up, Input::Move);
    }
    h
}

/// Anchor the pointer to the painted clock and the actual face button, independently of the sorter.
fn anchors(h: &H) -> (Pos2, Pos2) {
    let side = h.app.settings.dock.is_side();
    let face_id = if side {
        "dabai-side-pet"
    } else {
        "dabai-pet-touch"
    };
    let pet = h
        .ctx
        .read_response(egui::Id::new(("card", true, face_id)))
        .unwrap()
        .interact_rect
        .center();
    let text_bounds = |label: &str| {
        h.shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(t) if t.galley.text() == label && t.fallback_color.a() > 0 => {
                    Some(t.visual_bounding_rect())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing visible clock text {label}"))
    };
    let clock = if side {
        text_bounds("09").union(text_bounds("41"))
    } else {
        text_bounds("09:41")
    }
    .center();
    assert!(h.hit.contains(pet) && h.hit.contains(clock));
    (pet, clock)
}

fn stationary_capsule(h: &H, dock: Dock) {
    assert!(!h.app.open, "a component drag opened the card");
    assert!(
        !h.app.dragging_position(),
        "a component drag moved the window"
    );
    assert_eq!(h.app.drag_window_offset(), Vec2::ZERO);
    assert_eq!(
        (h.app.settings.dock, h.app.settings.island_offset),
        (dock, 0)
    );
}

#[test]
fn alt_primary_reorders_visible_items_on_every_edge_and_restores_their_order_after_reload() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (dock, alt) in [
        (Dock::Top, Alt::Native),
        (Dock::Bottom, Alt::Egui),
        (Dock::Left, Alt::Egui),
        (Dock::Right, Alt::Native),
    ] {
        let mut h = fixture(dock);
        let (pet, clock) = anchors(&h);
        let along = |p: Pos2| if dock.is_side() { p.y } else { p.x };
        assert!(along(pet) < along(clock), "{dock:?} initial visible order");
        frame(&mut h, Some(clock), alt, Input::Press);
        for step in 1..=8 {
            frame(
                &mut h,
                Some(clock.lerp(pet, step as f32 / 8.)),
                alt,
                Input::Move,
            );
            stationary_capsule(&h, dock);
        }
        frame(&mut h, Some(pet), alt, Input::Release);
        stationary_capsule(&h, dock);
        let stored = Settings::load().resident_order;
        assert_eq!(stored, h.app.settings.resident_order);
        let index = |item: ResidentItem| stored.iter().position(|v| *v == item).unwrap();
        assert!(
            index(CLOCK.into()) < index(PET.into()),
            "{dock:?} drop must move the clock ahead of the face"
        );
        assert!(stored.contains(&ResidentItem::Wireless("offline-fixture".into())));
        for _ in 0..75 {
            frame(&mut h, None, Alt::Up, Input::Move);
        }
        let (pet, clock) = anchors(&h);
        assert!(
            along(clock) < along(pet),
            "{dock:?} painted order must match the persisted order"
        );
        stationary_capsule(&h, dock);
    }
}

#[test]
fn dropping_outside_or_pressing_escape_leaves_the_resident_order_and_window_in_place() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for cancel_with_escape in [false, true] {
        let dock = Dock::Top;
        let mut h = fixture(dock);
        let expected = h.app.settings.resident_order.clone();
        let (pet, clock) = anchors(&h);
        frame(&mut h, Some(clock), Alt::Egui, Input::Press);
        frame(&mut h, Some(pet), Alt::Egui, Input::Move);
        let release = if cancel_with_escape {
            frame(&mut h, Some(pet), Alt::Egui, Input::Escape);
            pet
        } else {
            egui::pos2(pet.x, h.hit.bottom() + 45.)
        };
        frame(&mut h, Some(release), Alt::Egui, Input::Release);
        stationary_capsule(&h, dock);
        assert_eq!(h.app.settings.resident_order, expected);
        assert_eq!(Settings::load().resident_order, expected);
        frame(&mut h, None, Alt::Up, Input::Move);
        let (pet, clock) = anchors(&h);
        assert!(pet.x < clock.x);
    }
}

#[test]
fn dragging_the_same_clock_without_alt_moves_the_capsule_and_preserves_component_order() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = fixture(Dock::Top);
    let original = h.app.settings.resident_order.clone();
    let screen = island_drag_frame(&mut h, MONITOR, 1., None, None);
    let start = anchors(&h).1 - screen.min.to_vec2();
    let end = start + egui::vec2(180., 0.);
    island_drag_frame(&mut h, MONITOR, 1., Some(start), Some(true));
    for n in 1..=12 {
        island_drag_frame(
            &mut h,
            MONITOR,
            1.,
            Some(start.lerp(end, n as f32 / 12.)),
            None,
        );
        assert!(!h.app.open);
    }
    assert!(h.app.dragging_position());
    island_drag_frame(&mut h, MONITOR, 1., Some(end), Some(false));
    assert!(!h.app.dragging_position() && !h.app.open);
    assert!(
        h.app.settings.island_offset > 0,
        "normal dragging along the top edge should move the capsule right"
    );
    let stored = Settings::load();
    assert_eq!(stored.island_offset, h.app.settings.island_offset);
    assert_eq!(stored.resident_order, original);
    assert_eq!(h.app.settings.resident_order, original);
}
