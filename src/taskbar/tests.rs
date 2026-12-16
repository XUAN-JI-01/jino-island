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
    for size in [0, 1, 2, 255] {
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
                    assert!(l.width <= width);
                    assert!(l.slots <= 32);
                    assert_eq!(l.overflow, l.slots < count);
                    assert!(l.slots > 0 || count == 0);
                    let icon_end =
                        54. + l.pitch * l.slots as f32 + if l.overflow { 42. } else { 0. };
                    assert!(icon_end + 6. <= l.width - 49. - if l.clock { 66. } else { 0. });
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
    let layout = Layout::new(&Preferences::default(), 2, 500.);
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
                            Look {
                                dark: true,
                                classic: true,
                                festival: false,
                            },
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
        (25., Button::Primary, Action::Home),
        (78., Button::Primary, Action::Launch(0)),
        (126., Button::Secondary, Action::Pin(1)),
        (190., Button::Primary, Action::Time),
        (248., Button::Primary, Action::Settings),
    ] {
        frame(x, None);
        frame(x, Some((button, true)));
        assert_eq!(frame(x, Some((button, false))), Some(want));
    }
    frame(78., None);
    frame(78., Some((Button::Primary, true)));
    frame(126., None);
    assert_eq!(
        frame(126., Some((Button::Primary, false))),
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
