use super::*;

fn pin(path: &str) -> Shortcut {
    Shortcut {
        label: "app".into(),
        target: path.into(),
    }
}
fn win(handle: isize, path: &str) -> Window {
    Window {
        path: path.into(),
        handle,
        pid: handle as u32,
    }
}
#[test]
fn upgrade_is_opt_in_and_preserves_home_order() {
    let mut old: crate::dabai::Preferences =
        serde_json::from_str(r#"{"home_apps":[{"label":"编辑器","target":"C:/test.exe"}]}"#)
            .unwrap();
    assert!(!old.taskbar.enabled);
    old.taskbar.enabled = true;
    old.taskbar.size = 2;
    old.taskbar.fold = true;
    let bytes = serde_json::to_vec(&old).unwrap();
    assert_eq!(
        serde_json::from_slice::<crate::dabai::Preferences>(&bytes).unwrap(),
        old
    );
}
#[test]
fn matching_groups_windows_without_moving_their_launcher() {
    let pins = [pin("D:/tools/my.lnk"), pin("D:/other/paint.exe")];
    let links = HashMap::from([(pins[0].target.clone(), PathBuf::from(r"D:\paint.exe"))]);
    let a = win(8, "d:/PAINT.exe");
    let b = win(4, "d:/paint.exe");
    let c = win(7, "D:/first.exe");
    let d = win(9, "D:/second.exe");
    let old = group(
        &pins,
        vec![c.clone(), a.clone(), d.clone(), b.clone()],
        &links,
        true,
        &[],
    );
    assert_eq!(old.len(), 4);
    assert_eq!(old[0].windows, vec![b, a]);
    assert!(old[1].windows.is_empty());
    let next = group(&pins, vec![d.clone(), c], &links, true, &old);
    assert_eq!(next[2].app, old[2].app);
    assert_eq!(group(&pins, vec![d], &links, false, &old).len(), 2);
}
#[test]
fn compact_and_wide_layouts_have_a_whole_number_of_slots() {
    for size in [0,80,85,100,110,115,140,255] {
        for clock in [false, true] {
            for width in [208., 238., 299., 320., 480., 810., 1720., 3840.] {
                for count in 0..70 {
                    let l = Layout::new(
                        &Preferences {
                            clock,
                            size,
                            ..Default::default()
                        },
                        count,
                        width,
                    );
                    assert!(l.width <= width + 0.001);
                    assert!(l.slots <= 32);
                    assert_eq!(l.overflow, l.slots < count);
                    assert!(l.slots > 0 || count == 0);
                    let icon_end =
                        l.left + l.pitch * l.slots as f32 + if l.overflow { 42.*l.zoom } else { 0. };
                    assert!(icon_end <= l.width - l.right + 0.001);
                }
            }
        }
    }
    assert_eq!(clock_text("00:07:55", true), "12:07");
    assert_eq!(clock_text("23:12:10", false), "23:12");
}
#[test]
fn dock_hits_and_drag_reorder_dispatch_only_the_intended_action() {
    use egui::{Event, PointerButton as Button};
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    egui_extras::install_image_loaders(&ctx);
    let pins = [pin("A"), pin("B")];
    let mut state = Runtime {
        items: group(&pins, vec![win(1, "B")], &Links::new(), true, &[]),
        ..Default::default()
    };
    let layout = Layout::new(&Preferences::default(), 2, 800.);
    let b = Rect::from_min_size(pos2(0., 0.), vec2(layout.width, layout.height));
    let mut frame = |x: f32, button: Option<(Button, bool)>| {
        let pos = pos2(x, b.center().y);
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some((button, pressed)) = button {
            events.push(Event::PointerButton {
                button,
                pressed,
                pos,
                modifiers: Default::default(),
            });
        }
        let mut action = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(b),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        action = state.draw(
                            ui,
                            b,
                            layout,
                            view::paint_capsule(
                                ui,
                                b,
                                Look {
                                    dark: true,
                                    classic: true,
                                    liquid: false,
                                    festival: false,
                                },
                            ),
                            1,
                            "09:41",
                            false,
                            true,
                        );
                    });
            },
        );
        action
    };
    frame(25., None);
    for (x, button, want) in [
        (27., Button::Primary, Action::Start),
        (59., Button::Primary, Action::Search),
        (91., Button::Primary, Action::Tasks),
        (137., Button::Primary, Action::Launch(0)),
        (180., Button::Secondary, Action::Pin(1)),
        (224., Button::Primary, Action::Desktop),
        (253., Button::Primary, Action::Tray),
        (281., Button::Primary, Action::Microphone),
        (312., Button::Primary, Action::Volume),
        (343., Button::Primary, Action::Network),
        (374., Button::Primary, Action::Input),
        (405., Button::Primary, Action::Notifications),
        (layout.width - 86., Button::Primary, Action::Time),
        (layout.width - 26., Button::Primary, Action::Settings),
    ] {
        frame(x, None);
        frame(x, Some((button, true)));
        assert_eq!(frame(x, Some((button, false))), Some(want));
    }
    frame(137., None);
    frame(137., Some((Button::Primary, true)));
    frame(180., None);
    assert_eq!(
        frame(180., Some((Button::Primary, false))),
        Some(Action::Move(0, 1))
    );
}

#[test]
fn dock_capsule_keeps_full_semicircles_at_every_size() {
    let ctx = egui::Context::default();
    for height in [12., 28., 44., 54., 62., 70.] {
        let b = Rect::from_min_size(
            pos2(4., 4.),
            vec2(if height == 12. { 68. } else { 300. }, height),
        );
        let out = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    view::paint_capsule(
                        ui,
                        b,
                        Look {
                            dark: true,
                            classic: true,
                            liquid: false,
                            festival: false,
                        },
                    );
                });
        });
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
                    if r.rect == b && r.fill != Color32::TRANSPARENT &&
                        r.corner_radius == egui::CornerRadius::same((height * 0.5) as u8)
                )),
            "capsule height {height}"
        );
    }
}

#[test]
fn dodge_requires_edge_intent_then_maintains_drag() {
    let mut d = motion::Dodge::default();
    let now = Instant::now();
    let step = |ms| now + Duration::from_millis(ms);
    assert!(!d.hide(now, false, false, false, false));
    assert!(d.hide(step(1), true, false, true, false));
    assert!(d.hide(step(2), true, true, true, false));
    assert!(!d.hide(step(104), true, true, true, false));
    assert!(!d.hide(step(204), true, false, false, true));
    assert!(!d.hide(step(304), true, false, false, false));
    assert!(d.hide(step(705), true, false, false, false));
    assert!(!d.hide(step(710), false, false, false, false));
}
#[test]
fn crop_tracks_the_visible_bounds_across_scaling_and_docking() {
    let b = Rect::from_min_size(pos2(0., 0.), vec2(620., 60.));
    for bottom in [false, true] {
        for i in 0..=40 {
            let t = i as f32 / 40.;
            let r = motion::bounds(b, t, bottom);
            let [l, y, x, h] = motion::pixels(r, b, 930, 90);
            assert!((l + x - 930).abs() <= 1 && x - l >= 102 && h - y >= 18);
            assert!(if bottom { h == 90 } else { y == 0 });
        }
    }
}

#[test]
fn hovering_apps_keeps_unread_badges_inside_the_capsule() {
    let ctx = egui::Context::default();
    crate::theme::load_fonts(&ctx);
    egui_extras::install_image_loaders(&ctx);
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let pins = [
        r"explorer.exe",
        r"System32\notepad.exe",
        r"System32\calc.exe",
        r"System32\mstsc.exe",
        r"System32\taskmgr.exe",
    ]
    .map(|name| pin(&format!(r"{system}\{name}")));
    let mut state = Runtime {
        items: group(
            &pins,
            vec![
                win(3, &pins[2].target.to_string_lossy()),
                win(4, &pins[1].target.to_string_lossy()),
            ],
            &Links::new(),
            true,
            &[],
        ),
        badges: vec![0, 0, 3, 0, 0],
        status: Status {
            date: "2026-12-16".into(),
            battery: Some(84),
            mic: Some(false),
            ..Default::default()
        },
        ..Default::default()
    };
    let dir = std::env::var_os("CAPSULE_DESK_SHOTS").map(PathBuf::from);
    let mut l = Layout::with_power(&Preferences::default(), 5, 800., true);
    let room = motion::Stretch::room(l, 960.);
    let canvas = Rect::from_min_size(pos2(0., 0.), vec2(l.width, l.height) + room);
    let mut hover = motion::Hover::default();
    let mut b = canvas;
    let mut raster = crate::preview_raster::Raster::new(canvas.width() as usize, canvas.height() as usize);
    for f in 0..55 {
        let x = if (10..34).contains(&f) {
            l.left + 2.5 * l.pitch
        } else if f>=41 {
            26.
        } else {
            -12.
        };
        let px = x + room.x * 0.5;
        state.local_pointer=Some(pos2(px,b.center().y));
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(canvas),
                time: Some(f as f64 / 60.),
                events: vec![egui::Event::PointerMoved(pos2(px, b.center().y))],
                ..Default::default()
            },
            |ctx| {
                l.stretch = hover.advance(ctx, l, room, (x >= 0.).then_some(x), false, true);
                b = l.stretch.rect(canvas, l, true);
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let colors = view::paint_capsule(
                            ui,
                            b,
                            Look {
                                dark: true,
                                classic: true,
                                liquid: false,
                                festival: false,
                            },
                        );
                        let _ = state.draw(ui, b, l, colors, 3, "09:41", false, true);
                    });
            },
        );
        let badge = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == egui::Color32::from_rgb(225, 55, 85) => {
                    Some(r.rect)
                }
                _ => None,
            })
            .expect("missing unread count");
        assert!(b.shrink(2.).contains_rect(badge));
        if f == 32 || f == 54 { assert!(b.width() > l.width + 25. && b.height() > l.height + 10.); }
        if let Some(dir) = &dir {
            raster.update_textures(&out.textures_delta);
            if [9, 13, 19, 32, 40, 54].contains(&f) {
                raster.buf.fill([0.20, 0.24, 0.32, 1.]);
                raster.draw(
                    &ctx.tessellate(out.shapes, out.pixels_per_point),
                    out.pixels_per_point,
                );
                let mut rgba = Vec::new();
                raster.to_rgba8(&mut rgba);
                image::save_buffer(
                    dir.join(format!("dock-lift-{f}.png")),
                    &rgba,
                    raster.w as u32,
                    raster.h as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
            raster.free_textures(&out.textures_delta);
        }
    }
}

#[test]
fn old_shortcuts_seed_the_dock_only_once() {
    let mut old:crate::dabai::Preferences=serde_json::from_str(r#"{"taskbar":{"size":2},"home_apps":[{"label":"旧应用","target":"C:/a.exe"}]}"#).unwrap();
    old.taskbar.initialize(&old.home_apps);
    assert_eq!(old.taskbar.size,115);
    assert_eq!(old.taskbar.apps(),&old.home_apps);
    old.taskbar.apps().clear();
    old.home_apps.push(pin("B"));
    let mut new:crate::dabai::Preferences=serde_json::from_slice(&serde_json::to_vec(&old).unwrap()).unwrap();
    new.taskbar.initialize(&new.home_apps);
    assert!(new.taskbar.apps().is_empty());
    new.taskbar.apps().push(pin("C"));
    assert_eq!(new.home_apps,old.home_apps);
    assert_eq!(new.taskbar.apps(),&vec![pin("C")]);
}
