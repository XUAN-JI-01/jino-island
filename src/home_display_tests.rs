#[test]
fn idle_strip_survives_hours_on_every_edge_and_keeps_fullscreen_content_quiet() {
    use crate::model::Dock;
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for dock in [Dock::Top, Dock::Bottom, Dock::Left, Dock::Right] {
        let mut h = H::new();
        h.app.settings.dock = dock;
        h.app.settings.skin = match dock {
            Dock::Top => crate::model::Skin::Classic,
            Dock::Left => crate::model::Skin::GlassDark,
            Dock::Right | Dock::Bottom => crate::model::Skin::Liquid,
        };
        h.app.settings.dabai.auto_edge = true;
        h.app.settings.dabai.edge_delay = 5;
        h.app.settings.minimal = false;
        h.app.settings.browser_minimal = false;
        let size = if dock.is_side() { egui::vec2(crate::side_dock::SIDE_W, crate::side_dock::SIDE_H) }
            else { egui::vec2(WIN_W, WIN_H) };
        let win = Rect::from_min_size(Pos2::ZERO, size);
        let mut raster = crate::preview_raster::Raster::new(size.x as usize, size.y as usize);
        let mut sample = |time: f64, locked, fullscreen| {
            let backdrop = if time >= 7200. { 0.85 } else { 0.07 };
            let env = Env { t: time, today: "2026-12-03".into(), clock: "11:00:00".into(),
                backdrop: Some([backdrop; 3]), screen_locked: locked, fullscreen_hidden: fullscreen, ..Default::default() };
            let mut bounds = None;
            let output = h.ctx.run(egui::RawInput { screen_rect: Some(win), time: Some(time), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let out = h.app.frame(ui, win, &env);
                    bounds = out.collapsed_strip;
                    assert_eq!(out.visible_region(true, fullscreen), None);
                    assert_eq!(out.visible_region(false, true), bounds);
                    if !locked && !fullscreen { assert_eq!(out.visible_region(false, false), Some(out.region)); }
                });
            });
            raster.update_textures(&output.textures_delta);
            if let Some(rect) = bounds.filter(|_| time >= 120.) {
                raster.buf.fill([backdrop, backdrop, backdrop, 1.]);
                raster.draw(&h.ctx.tessellate(output.shapes, 1.), 1.);
                let mut visible_pixels = 0;
                for y in rect.top().max(0.) as usize..(rect.bottom().ceil() as usize).min(raster.h) {
                    for x in rect.left().max(0.) as usize..(rect.right().ceil() as usize).min(raster.w) {
                        if (raster.buf[y * raster.w + x][1] - backdrop).abs() > 0.12 { visible_pixels += 1; }
                    }
                }
                assert!(visible_pixels >= 20, "{dock:?} strip lost contrast on background {backdrop}");
            }
            bounds
        };
        assert!(sample(0., false, false).is_none());
        for n in 0..120 { sample(6. + n as f64 / 60., false, false); }
        let strip = sample(8., false, false).expect("idle timeout must leave a visible edge handle");
        assert!(strip.is_positive() && win.contains_rect(strip));
        assert!((strip.width().min(strip.height()) - crate::app::BAR_H_MIN).abs() < 0.6);
        for (time, fullscreen) in [(120., false), (3600., true), (7200., false)] {
            let still = sample(time, false, fullscreen).expect("idle and fullscreen must preserve the strip");
            assert!((still.center() - strip.center()).length() < 1.);
        }
        assert!(sample(7201., true, false).is_none());
    }
}

#[test]
fn live_portraits_deliver_idle_blinks_without_input() {
    use crate::{app::PAYROLL_PAGE, dabai_gestures::Surface};
    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !crate::bar_layout::animations_enabled() { return; }
    for surface in [Surface::Resident, Surface::Home, Surface::Payroll] {
        let mut h = H::new();
        h.app.settings.pet = true;
        h.app.settings.skin = crate::model::Skin::Classic;
        h.app.settings.island_shape = crate::model::IslandShape::Pill;
        match surface {
            Surface::Home => { h.app.show_page(1); h.app.choose_tab(&crate::dabai::Tab::Home); },
            Surface::Payroll => {
                h.app.settings.visible_pages[PAYROLL_PAGE] = true;
                h.app.settings.dabai.payroll.monthly = 7200.;
                h.app.show_page(PAYROLL_PAGE);
            }
            Surface::Resident => {}
        }
        if surface != Surface::Resident { h.app.forced_open_until = 30.; }
        for _ in 0..72 { h.frame(Vec::new()); }
        let win = Rect::from_min_size(Pos2::ZERO, egui::vec2(WIN_W, WIN_H));
        let mut sample = |time: f64, locked, hidden, reduced| {
            let env = Env { t: time, today: "2026-12-02".into(), clock: "09:41:00".into(),
                screen_locked: locked, fullscreen_hidden: hidden, ..Default::default() };
            let mut result = (false, std::time::Duration::ZERO);
            let _ = h.ctx.run(egui::RawInput { screen_rect: Some(win), time: Some(time), ..Default::default() }, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    if reduced { ui.style_mut().animation_time = 0.; }
                    let out = h.app.frame(ui, win, &env);
                    result = (out.face_blinking, out.repaint_after);
                });
            });
            result
        };
        let mut time = 2.;
        let mut saw_blink = false;
        let mut returned_to_rest = false;
        while time < 9. {
            let (blinking, next) = sample(time, false, false, false);
            if blinking { saw_blink = true; }
            else if saw_blink { returned_to_rest = true; break; }
            time += next.as_secs_f64().max(0.001) + 0.015;
        }
        assert!(saw_blink, "visible portrait must blink with no cursor or input");
        assert!(returned_to_rest, "the capsule should deliver the open pose and idle again");
        // Each interval spans at least one scheduled blink.
        for (locked, hidden, reduced) in [(true,false,false),(false,true,false),(false,false,true)] {
            for _ in 0..65 {
                time += 0.1;
                let (blinking, _) = sample(time, locked, hidden, reduced);
                assert!(!blinking, "the face must release its animation demand");
            }
        }
    }
}

#[test]
fn capsule_desk_home_face_contrast_and_size_at_native_dpi() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (scale, backdrop, light) in [(1.0, 0.9, true), (1.25, 0.12, false), (2.0, 0.9, true)] {
        let mut h = H::new();
        h.app.settings.skin = crate::model::Skin::Liquid;
        h.app.settings.island_shape = crate::model::IslandShape::Pill;
        h.app.settings.dabai.home_enabled = true;
        h.app.show_page(1);
        h.app.choose_tab(&crate::dabai::Tab::Home);
        h.app.forced_open_until = 15.0;
        h.app.react_face(0);
        let win = Rect::from_min_size(Pos2::ZERO, egui::vec2(WIN_W, WIN_H));
        let w = (WIN_W * scale).ceil() as usize;
        let height = (WIN_H * scale).ceil() as usize;
        let mut image = crate::preview_raster::Raster::new(w, height);
        let mut shapes = vec![];
        for _ in 0..80 {
            h.t += 1.0 / 60.0;
            let input = egui::RawInput {
                screen_rect: Some(win), time: Some(h.t), focused: true,
                viewports: std::iter::once((egui::ViewportId::ROOT, egui::ViewportInfo {
                    native_pixels_per_point: Some(scale), ..Default::default()
                })).collect(),
                ..Default::default()
            };
            let env = Env { t: h.t, clock: "09:41:00".into(), today: "2026-12-02".into(), date: "12月2日 周三".into(),
                backdrop: Some([backdrop; 3]), ..Default::default() };
            let out = h.ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    h.app.frame(ui, win, &env);
                });
            });
            assert!((out.pixels_per_point - scale).abs() < 0.001);
            image.update_textures(&out.textures_delta);
            shapes = out.shapes;
        }
        image.buf.fill([backdrop, backdrop, backdrop, 1.0]);
        image.draw(&h.ctx.tessellate(shapes, scale), scale);
        let hit = h.ctx.read_response(egui::Id::new(("card-drag", true, "home-dabai")))
            .expect("Home face must have an interactive area").rect;
        let physical = |p: f32| (p * scale).round() as usize;
        let cx = hit.center().x;
        let cy = hit.center().y;
        let mut left = w;
        let mut right = 0;
        let mut core_pixels = 0;
        for y in physical(cy - 31.0)..physical(cy + 31.0) {
            let neutral = image.buf[y*w + physical(cx - 125.0)][1];
            for x in physical(cx - 100.0)..physical(cx + 100.0) {
                let delta = image.buf[y*w + x][1] - neutral;
                if (if light { -delta } else { delta }) > 0.29 {
                    left = left.min(x); right = right.max(x); core_pixels += 1;
                }
            }
        }
        assert!(core_pixels > (85.0 * scale * scale) as usize, "face lost contrast at {scale}× (light={light}, pixels={core_pixels})");
        assert!(right.saturating_sub(left) >= physical(84.0), "face too small at {scale}×: {left}..{right}");
        if let Some(dir) = std::env::var_os("CAPSULE_DESK_SHOTS") {
            let pixels = image::RgbaImage::from_raw(w as u32, height as u32, transparent_rgba(&image)).unwrap();
            let width = physical(crate::app::PW + 18.0);
            let crop = image::imageops::crop_imm(&pixels, ((w-width)/2) as u32, 0, width as u32, physical(h.app.expanded_height()+12.0) as u32).to_image();
            crop.save(std::path::Path::new(&dir).join(format!("v301-home-{}-{}.png", if light { "light" } else { "dark" }, (scale*100.0) as u32))).unwrap();
        }
    }
}

#[test]
fn capsule_desk_dabai_windows_cursor_outside_tracks_without_moving_the_headphones() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !crate::bar_layout::animations_enabled() { return; }
    for (home, scale, light) in [(false, 1., false), (false, 1.5, true), (true, 1.25, false), (true, 2., true)] {
        let render = |right: bool| {
            let mut h = H::new();
            h.app.settings.skin = crate::model::Skin::Classic;
            h.app.settings.settings_theme = if light { crate::settings_theme::SettingsTheme::Light } else { crate::settings_theme::SettingsTheme::Dark };
            h.app.settings.island_shape = crate::model::IslandShape::Pill;
            h.app.settings.pet = true;
            if home {
                h.app.show_page(1);
                h.app.choose_tab(&crate::dabai::Tab::Home);
                h.app.forced_open_until = 15.;
            }
            let win = Rect::from_min_size(Pos2::ZERO, egui::vec2(WIN_W, WIN_H));
            let cursor = egui::pos2(if right { WIN_W + 600. } else { -600. }, WIN_H + 140.);
            let media = crate::smtc::NowPlaying {
                title: "示例歌曲".into(), artist: "示例音乐人".into(), source: "Spotify.exe".into(), playing: true,
                playback_type: crate::smtc::MediaKind::Music, ..Default::default()
            };
            let mut raster = crate::preview_raster::Raster::new((WIN_W * scale).ceil() as usize, (WIN_H * scale).ceil() as usize);
            let mut shapes = vec![];
            let mut watching = false;
            let mut island = Rect::NOTHING;
            for i in 0..85 {
                let t = i as f64 / 60.;
                // A transparent window doesn't receive PointerMoved outside its region.
                // The only position provided is the desktop sample.
                let mut raw = egui::RawInput { screen_rect: Some(win), time: Some(t), ..Default::default() };
                raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
                let env = Env { t, cursor: Some(cursor), media: media.clone(), clock: "12:00:00".into(),
                    today: "2026-12-02".into(), date: "12月2日 周三".into(), ..Default::default() };
                let frame = h.ctx.run(raw, |ctx| {
                    egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                        let out = h.app.frame(ui, win, &env);
                        watching = out.face_gaze.is_some_and(|watch| {
                            !watch.moved_by(Vec2::ZERO) && !watch.moved_by(egui::vec2(0.1, 0.1))
                                && watch.moved_by(egui::vec2(if right { -1800. } else { 1800. }, 0.))
                        });
                        island = out.hit;
                    });
                });
                raster.update_textures(&frame.textures_delta);
                shapes = frame.shapes;
            }
            assert!(watching, "visible face must wake for desktop motion, then rest");
            assert_eq!(h.app.face_index(), 13, "playing real media selects the music expression");
            assert!(h.ctx.pointer_hover_pos().is_none());
            let id = if home { ("card-drag", true, "home-dabai") } else { ("card", true, "dabai-pet-touch") };
            let face = h.ctx.read_response(egui::Id::new(id)).unwrap().rect;
            let prim = h.ctx.tessellate(shapes, scale);
            raster.buf.fill(if light { [0.82, 0.86, 0.90, 1.] } else { [0.04, 0.07, 0.10, 1.] });
            raster.draw(&prim, scale);
            let image = image::RgbaImage::from_raw(raster.w as u32, raster.h as u32, transparent_rgba(&raster)).unwrap();
            if let Some(dir) = std::env::var_os("CAPSULE_DESK_SHOTS") {
                let crop = island.expand(4.).intersect(win);
                let name = format!("v302-dabai-{}-{}-{}.png", if home { "home" } else { "music" },
                    if right { "right" } else { "left" }, (scale*100.) as u32);
                image::imageops::crop_imm(&image, (crop.left()*scale) as u32, (crop.top()*scale) as u32,
                    (crop.width()*scale) as u32, (crop.height()*scale) as u32).to_image()
                    .save(std::path::Path::new(&dir).join(name)).unwrap();
            }
            let mut headphones = Rect::NOTHING;
            let mut eyes = [Rect::NOTHING; 2];
            for y in (face.top()*scale).max(0.) as u32..(face.bottom()*scale).ceil() as u32 {
                for x in (face.left()*scale).max(0.) as u32..(face.right()*scale).ceil() as u32 {
                    let [r,g,b,_] = image.get_pixel(x,y).0;
                    let point = egui::pos2((x as f32+0.5)/scale, (y as f32+0.5)/scale);
                    if g.saturating_sub(r)>45 && b.saturating_sub(g)>8 && b>105 {
                        headphones.extend_with(point);
                    } else if (light && r < 46 && g < 57 && b < 63) || (!light && r > 216 && g > 230 && b > 216) {
                        eyes[usize::from(point.x >= face.center().x)].extend_with(point);
                    }
                }
            }
            assert!(eyes.iter().all(Rect::is_positive), "no eye cores inside {face:?}: {eyes:?}");
            let eye_center = eyes[0].center() + (eyes[1].center() - eyes[0].center()) * 0.5;
            assert!(headphones.is_positive());
            let centerline = if home { face.center().y } else { island.center().y };
            let tolerance = if home { 2.5 } else { 1.5 };
            assert!((headphones.center().y-centerline).abs() < tolerance,
                "headphone silhouette {headphones:?} drifted off {centerline} at {scale}×, home={home}");
            (eye_center, headphones)
        };
        let (left, left_band) = render(false);
        let (right, right_band) = render(true);
        assert!(right.x-left.x > if home { 12. } else { 4. }, "eyes {left:?} → {right:?}");
        assert_eq!(left_band, right_band, "fixed headset must not follow the eyes");
    }
}
