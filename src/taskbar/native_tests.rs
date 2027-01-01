use super::*;
use crate::control_page::{
    dock_sheet::{Pick, Power, Sheet},
    State,
};
fn sample() -> Preferences {
    let bytes = include_str!("../../assets/capsule-defaults.txt");
    let settings: crate::dabai::Preferences = serde_json::from_str(
        bytes
            .lines()
            .find_map(|v| v.strip_prefix("dabai="))
            .unwrap(),
    )
    .unwrap();
    settings.taskbar
}

#[test]
fn dock_sheet_profile_and_layout() {
    let p = sample();
    assert!(p.native_dock && p.enabled && p.setup && p.magnify);
    assert!(!p.smart && !p.win_numbers);
    for n in [0, 1, 2, 3, 7, 12, 32, 46] {
        for w in [208., 320., 640., 1440., 2560.] {
            for size in [80, 100, 140] {
                let layout = Layout::new(&Preferences { size, ..p.clone() }, n, w);
                assert!(layout.width <= w + 0.01);
                assert!(layout.icon() <= layout.pitch - 4. * layout.zoom + 0.01);
                if w > 640. {
                    assert!(
                        layout.keys[14] > 0.
                            && layout.keys[14] < layout.keys[12]
                            && layout.keys[12] < layout.clock_x
                    );
                }
            }
        }
    }
}

fn demo() -> (State, Env) {
    let state = State::preview(true, true, &[("display", "显示器", Some(70), false)], false);
    let mut env = Env::default();
    env.volume = Some((60, false));
    env.network = Some(true);
    env.media.title = "沿途的风".into();
    env.media.artist = "演示音乐".into();
    env.media.playing = true;
    (state, env)
}

#[test]
fn dock_sheet_hit_targets_commit_and_cancel() {
    let (mut state, env) = demo();
    let ctx = egui::Context::default();
    egui_extras::install_image_loaders(&ctx);
    crate::theme::load_fonts(&ctx);
    let mut sheet = Sheet::new([0, 1, 2, 3]);
    let b = Rect::from_min_size(pos2(0., 0.), vec2(400., 472.));
    let mut t = 0.;
    let mut click = |x, y| {
        let mut action = None;
        for down in [None, Some(true), Some(false)] {
            t += 0.06;
            let pt = pos2(x, y);
            let mut events = vec![egui::Event::PointerMoved(pt)];
            if let Some(pressed) = down {
                events.push(egui::Event::PointerButton {
                    pos: pt,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(b),
                    time: Some(t),
                    events,
                    focused: true,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            action = sheet.draw(
                                ui,
                                b,
                                (Color32::WHITE, Color32::BLUE),
                                &mut state,
                                &[],
                                None,
                                &env,
                                None,
                                1.,
                                true,
                            );
                        });
                },
            );
            if down != Some(false) {
                assert!(action.is_none());
            }
        }
        action
    };
    assert!(matches!(
        click(246., 299.),
        Some(Pick::Command(Cmd::ToggleMute))
    ));
    assert!(matches!(
        click(153., 270.),
        Some(Pick::Command(Cmd::SetVolume(50)))
    ));
    assert!(matches!(
        click(291., 152.),
        Some(Pick::Command(Cmd::Media(_)))
    ));
    assert!(matches!(click(335., 300.), Some(Pick::Settings)));
    assert!(matches!(
        click(108., 140.),
        Some(Pick::Command(Cmd::Open(_)))
    ));
    assert!(click(200., 374.).is_none());
    assert!(click(245., 226.).is_none());
    assert!(click(330., 300.).is_none());
    assert!(matches!(click(200., 374.), Some(Pick::Order([3, 1, 2, 0]))));
    assert!(click(338., 424.).is_none());
    assert!(click(108., 278.).is_none());
    assert!(click(63., 424.).is_none());
    assert!(matches!(click(292., 278.), Some(Pick::Power(Power::Lock))));
}

#[test]
fn dock_sheet_gallery() {
    let Some(dir) = std::env::var_os("CAPSULE_DESK_SHOTS").map(PathBuf::from) else {
        return;
    };
    for dpi in [100, 125, 150, 200] {
        let scale = dpi as f32 / 100.;
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        egui_extras::install_image_loaders(&ctx);
        ctx.set_pixels_per_point(scale);
        let pref = sample();
        let mut pins = crate::island_home::defaults();
        let dirwin = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
        for path in [r"System32\mstsc.exe", r"System32\taskmgr.exe"] {
            pins.insert(
                1,
                Shortcut {
                    label: "App".into(),
                    target: dirwin.join(path),
                },
            );
        }
        let mut dock = Runtime {
            items: group(&pins, vec![], &Links::new(), false, &[]),
            ..Default::default()
        };
        dock.status.date = "2026-12-31".into();
        dock.status.network = Some(true);
        dock.status.volume = Some((60, false));
        let mut l = Layout::new(&pref, pins.len(), 1600.);
        let canvas = Rect::from_min_size(pos2(0., 0.), vec2(800., 636.));
        let mut sheet = Sheet::new(pref.quick_order);
        let (mut controls, env) = demo();
        let mut raster =
            crate::preview_raster::Raster::new((800. * scale) as usize, (636. * scale) as usize);
        for frame in 0..22 {
            let light = frame >= 16;
            l.liquid = !light;
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(canvas),
                    time: Some(frame as f64 / 60.),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.painter().rect_filled(
                                canvas,
                                0.,
                                if light {
                                    Color32::from_rgb(206, 215, 234)
                                } else {
                                    Color32::from_rgb(32, 39, 58)
                                },
                            );
                            let skin = if light {
                                crate::model::Skin::GlassLight
                            } else {
                                crate::model::Skin::Liquid
                            };
                            let look = Look::new(skin, !light).preview();
                            let dock_b =
                                Rect::from_center_size(pos2(340., 557.), vec2(l.width, l.height));
                            let b = Rect::from_min_size(
                                pos2(dock_b.right() - l.right / 2. - 200., dock_b.top() - 482.),
                                vec2(400., 472.),
                            );
                            let colors = view::paint_surface(ui, b, look, 26.);
                            let _ = sheet.draw(
                                ui,
                                b,
                                colors,
                                &mut controls,
                                &[],
                                None,
                                &env,
                                None,
                                1.,
                                true,
                            );
                            let colors = view::paint_capsule(ui, dock_b, look);
                            let _ = dock.draw(ui, dock_b, l, colors, 0, "09:41", false, false);
                        });
                },
            );
            raster.update_textures(&out.textures_delta);
            if frame == 15 || frame == 21 {
                raster.draw(
                    &ctx.tessellate(out.shapes, out.pixels_per_point),
                    out.pixels_per_point,
                );
                let mut rgba = vec![];
                raster.to_rgba8(&mut rgba);
                image::save_buffer(
                    dir.join(format!(
                        "sheet-{}-{dpi}.png",
                        if light { "light" } else { "dark" }
                    )),
                    &rgba,
                    raster.w as u32,
                    raster.h as u32,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
            raster.free_textures(&out.textures_delta);
            if frame < 15 {
                std::thread::sleep(Duration::from_millis(14));
            }
        }
    }
}

#[test]
fn guide_steps_change_real_preferences_and_finish() {
    let Some(dir) = std::env::var_os("CAPSULE_DESK_SHOTS").map(PathBuf::from) else {
        return;
    };
    for dpi in [100, 125, 150, 200] {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        egui_extras::install_image_loaders(&ctx);
        let scale = dpi as f32 / 100.;
        ctx.set_pixels_per_point(scale);
        let mut prefs = crate::model::Settings::default();
        prefs.language = crate::locale::Language::Chinese;
        prefs.skin = crate::model::Skin::Liquid;
        let mut p = sample();
        p.initialize(&crate::island_home::defaults());
        prefs.dabai.taskbar = p;
        let mut state = Runtime::default();
        state.status.volume = Some((60, false));
        let mut guide = setup::Guide::default();
        let b = Rect::from_min_size(pos2(0., 0.), vec2(556., 462.));
        let mut raster = crate::preview_raster::Raster::new(
            (556. * scale) as usize,
            (462. * scale).ceil() as usize,
        );
        let mut t = 0.;
        // The first RawInput after set_pixels_per_point uses the previous
        // viewport extent. Settle the DPI change before sending pointer events.
        for _ in 0..2 {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(b),
                    time: Some(t),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            guide.draw(ui, &mut prefs, &mut state);
                        });
                },
            );
            raster.update_textures(&out.textures_delta);
            raster.free_textures(&out.textures_delta);
            t += 0.05;
        }
        let mut done = false;
        for (i, (page, x, y)) in [
            (0, 462., 410.),
            (1, 448., 224.),
            (1, 458., 410.),
            (2, 471., 172.),
            (2, 462., 410.),
            (3, 470., 173.),
            (3, 394., 225.),
            (3, 462., 410.),
            (4, 82., 410.),
            (3, 462., 410.),
            (4, 462., 410.),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(guide.page, page);
            for down in [None, Some(true), Some(false)] {
                t += 0.05;
                let pt = pos2(x, y);
                let mut events = vec![egui::Event::PointerMoved(pt)];
                if let Some(pressed) = down {
                    events.push(egui::Event::PointerButton {
                        pos: pt,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    });
                }
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(b),
                        time: Some(t),
                        events,
                        focused: true,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                done = guide.draw(ui, &mut prefs, &mut state);
                            });
                    },
                );
                raster.update_textures(&out.textures_delta);
                if down.is_none() && [0, 2, 4, 7, 10].contains(&i) {
                    raster.buf.fill([0.06, 0.08, 0.12, 1.]);
                    raster.draw(
                        &ctx.tessellate(out.shapes, out.pixels_per_point),
                        out.pixels_per_point,
                    );
                    let mut bytes = vec![];
                    raster.to_rgba8(&mut bytes);
                    image::save_buffer(
                        dir.join(format!("guide-{page}-{dpi}.png")),
                        &bytes,
                        raster.w as u32,
                        raster.h as u32,
                        image::ColorType::Rgba8,
                    )
                    .unwrap();
                }
                raster.free_textures(&out.textures_delta);
                assert_eq!(done, i == 10 && down == Some(false));
            }
        }
        let mut p = prefs.dabai.taskbar;
        assert!(p.glass_tiles && p.fold && p.magnify);
        assert_eq!(p.display, "all");
        assert_eq!(p.size, 115);
        p.setup = false;
        let saved = serde_json::to_string(&p).unwrap();
        let reopened: Preferences = serde_json::from_str(&saved).unwrap();
        assert_eq!(reopened, p);
        assert!(!reopened.setup);
    }
}
