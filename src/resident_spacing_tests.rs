use super::*;
use crate::{
    bar_layout as bar,
    bt::{BatteryReading, BatterySource, Device, DeviceKind},
    quota::{Account, Provider, Snapshot},
};

#[cfg(windows)]
#[path = "resident_spacing_tests/windows_gpu.rs"]
mod windows_gpu;

#[test]
fn long_capsule_hover_keeps_both_painted_and_clickable_endcaps() {
    use crate::{
        app::{GlassShape, CANVAS_W},
        display_layout::{horizontal_canvas_width, horizontal_origin_for_width, Bounds},
        model::{Dock, IslandShape, ResidentDate},
        performance::{BarStyle, Metric},
    };
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for (dock, scale, offset, display_width) in [
        (Dock::Top, 1.15, 0., 1920),
        (Dock::Top, 1.4375, -1., 2560),
        (Dock::Bottom, 1.725, 1., 2560),
        (Dock::Top, 1.5, 0., 900),
    ] {
        let mut h = H::new();
        h.app.settings.dock = dock;
        h.app.settings.island_shape = IslandShape::Pill;
        h.app.settings.dabai.dwell = 2.;
        h.app.settings.show_battery = true;
        h.app.settings.resident_date = ResidentDate::Lunar;
        h.app.set_page_visible(crate::app::PERFORMANCE_PAGE, true);
        h.app.settings.performance_bar = BarStyle::Custom;
        h.app.settings.performance_temperature = true;
        h.app.settings.performance_metrics = Metric::ALL.iter().fold(0, |bits, m| bits | m.bit());
        h.quota_accounts(5);
        let monitor = Bounds { left: -display_width, top: -240, right: 0, bottom: 1200 };
        let mut width = WIN_W;
        let mut rest = Rect::NOTHING;
        let mut raster = crate::preview_raster::Raster::new(
            ((CANVAS_W + 64.) * scale).ceil() as usize, (WIN_H * scale).ceil() as usize,
        );
        for frame in 0..100 {
            width = horizontal_canvas_width(h.app.requested_horizontal_width(), width, display_width as f32 / scale);
            let origin = horizontal_origin_for_width(monitor, dock, scale, offset, width).unwrap();
            let local = |x, y| egui::pos2((x - origin.0) as f32 / scale, (y - origin.1) as f32 / scale);
            let screen = Rect::from_min_max(local(monitor.left, monitor.top), local(monitor.right, monitor.bottom));
            let backing = Rect::from_min_size(Pos2::ZERO, egui::vec2(width + CANVAS_W - WIN_W, WIN_H));
            let win = Rect::from_min_size(Pos2::ZERO, egui::vec2(width, WIN_H));
            let t = frame as f64 / 60.;
            let env = Env {
                t,
                today: "2026-12-02".into(),
                clock: "09:41:00".into(),
                battery: Some(63),
                cursor: (frame >= 50).then(|| rest.center()),
                screen: Some(screen),
                opaque_surface: true,
                ..Default::default()
            };
            let mut raw = egui::RawInput { screen_rect: Some(backing), time: Some(t), ..Default::default() };
            raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(scale);
            let mut capsule = Rect::NOTHING;
            let output = h.ctx.run(raw, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let out = h.app.frame(ui, win, &env);
                    let GlassShape::Round(cap, _) = out.glass.as_ref().unwrap()[0] else { panic!("round endcaps"); };
                    capsule = cap;
                    if frame < 50 { rest = cap; }
                    if frame >= 50 {
                        // This is the same local-to-desktop translation as the Win32
                        // capture, with the input mask and monitor also intersected.
                        let visible = out.region.intersect(backing).intersect(screen);
                        for tip in [cap.left_center() + Vec2::X, cap.right_center() - Vec2::X] {
                            assert!(visible.contains(tip), "{dock:?} @ {scale}: {tip:?} clipped by {visible:?}");
                            assert!(out.hit.contains(tip), "{dock:?} @ {scale}: {tip:?} outside hit {:?}", out.hit);
                        }
                    }
                });
            });
            raster.update_textures(&output.textures_delta);
            if frame == 99 {
                assert!(rest.width() >= 565., "fixture must saturate a wide row: {rest:?}");
                assert!(capsule.width() > rest.width() + 15., "hover must still swell");
                if display_width > 900 {
                    assert!(capsule.width() >= 650., "full-width anticipation on a roomy monitor");
                }
                raster.draw(&h.ctx.tessellate(output.shapes, scale), scale);
                let edges_at = |y: f32| {
                    let y = (y * scale).floor() as usize;
                    let start = ((capsule.left() * scale).floor() as isize - 2).max(0) as usize;
                    let end = ((capsule.right() * scale).ceil() as usize + 2).min(raster.w);
                    let mut filled = (start..end).filter(|x| raster.buf[y * raster.w + x][3] > 0.8);
                    let first = filled.next().expect("opaque endcap pixels");
                    (first as i32, filled.last().unwrap_or(first) as i32)
                };
                let middle = edges_at(capsule.center().y);
                let shoulder = edges_at(capsule.top() + 2.);
                let left = shoulder.0 - middle.0;
                let right = middle.1 - shoulder.1;
                assert!(left > 3 && (left - right).abs() <= 2, "unequal circular shoulders at {scale}: {left}/{right}");
                if let Some(dir) = std::env::var_os("CAPSULE_DESK_SHOTS") {
                    let dir = std::path::Path::new(&dir);
                    std::fs::create_dir_all(dir).unwrap();
                    let mut rgba = Vec::new();
                    raster.to_rgba8(&mut rgba);
                    let image = image::RgbaImage::from_raw(raster.w as u32, raster.h as u32, rgba).unwrap();
                    let crop = capsule.expand(5.).intersect(backing);
                    let x = (crop.left() * scale).floor() as u32;
                    let y = (crop.top() * scale).floor() as u32;
                    let w = (crop.right() * scale).ceil() as u32 - x;
                    let h = (crop.bottom() * scale).ceil() as u32 - y;
                    image::imageops::crop_imm(&image, x, y, w, h).to_image()
                        .save(dir.join(format!("capsule-hover-{dock:?}-{scale}.png"))).unwrap();
                }
            }
            raster.free_textures(&output.textures_delta);
        }
    }
}

#[test]
fn capsule_desk_resident_visible_edges_at_three_windows_scales() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for scale in [1., 1.25, 1.5] {
        let mut h = H::new();
        h.app.settings.skin = crate::model::Skin::Classic;
        h.app.settings.settings_theme = crate::settings_theme::SettingsTheme::Dark;
        h.app.settings.island_shape = crate::model::IslandShape::Pill;
        h.app.settings.pet = true;
        h.app.settings.show_clock = true;
        h.app.settings.show_bluetooth = true;
        // Crossing 100% and the low-battery threshold must exercise the resident
        // geometry itself, outside the separate transient charge notification.
        h.app.settings.bluetooth_battery_notifications = false;
        h.app.settings.bluetooth_notifications = false;
        h.app.settings.show_battery = false;
        h.app.settings.visible_pages[6] = true;
        h.app.settings.visible_pages[crate::app::BLUETOOTH_PAGE] = true;
        h.app.settings.visible_pages[crate::app::PAYROLL_PAGE] = true;
        h.app.settings.dabai.jimeng_enabled = true;
        h.app.settings.dabai.jimeng_pinned = true;
        h.app.dabai.jimeng.last = Some(std::time::Instant::now());
        h.app.dabai.jimeng.balance = Some(948.);
        h.app.settings.resident_order = [
            bar::PET,
            bar::QUOTA,
            bar::BLUETOOTH,
            bar::BATTERY,
            bar::WEATHER,
            bar::MUSIC,
            bar::FOCUS,
            bar::PERFORMANCE,
            bar::CLOCK,
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        // One whole-number digit from midnight through shift end. Larger
        // salaries intentionally reserve space to the left for digit carries,
        // covered separately by capsule_desk_rotating_payroll_keeps_every_slot_fixed.
        h.app.settings.dabai.payroll=serde_json::from_value(serde_json::json!({
            "enabled":true,"pin":true,"monthly":180,"start":"00:00","end":"23:59","days":[true,true,true,true,true,true,true],"breaks":[],"remind":false
        })).unwrap();
        for provider in [Provider::Codex, Provider::WorkBuddy] {
            let id = provider.display_name().to_owned();
            h.app.quota.config.accounts.push(Account {
                id: id.clone(),
                provider,
                alias: id.clone(),
                source: Default::default(),
                slot: None,
                enabled: true,
                pinned: true,
            });
            let value = if provider == Provider::Codex {
                Snapshot {
                    windows: vec![crate::quota::Window {
                        label: "本周".into(),
                        seconds: Some(604800),
                        remaining: 100.,
                        reset: None,
                        amount: None,
                    }],
                    ..Default::default()
                }
            } else {
                crate::quota::workbuddy::parse(&serde_json::json!({"code":0,"data":{"Packages":[{"CycleRemainCapacity":3331.61}]}})).unwrap()
            };
            h.app.quota.rows.insert(id, Ok(value));
        }
        let mut mouse = Device {
            id: "fixture-mouse".into(),
            name: "测试鼠标".into(),
            battery: Some(71),
            kind: DeviceKind::Mouse,
            reading: Some(BatteryReading::new(
                71,
                BatterySource::Gatt,
                std::time::Instant::now(),
                Some(true),
            )),
            ..Default::default()
        };
        let win = Rect::from_min_size(Pos2::ZERO, egui::vec2(WIN_W, WIN_H));
        let mut pixels =
            crate::preview_raster::Raster::new((WIN_W * scale) as usize, (WIN_H * scale) as usize);
        #[cfg(windows)]
        let mut gpu =
            std::env::var_os("CAPSULE_NATIVE_SPACING").map(|_| windows_gpu::Screenshot::new());
        let mut native_image: Option<image::RgbaImage> = None;
        let mut rect = Rect::NOTHING;
        let balances = [949., 1000., 3331., 99999., 109900., 983123., 0.];
        let hits = [
            egui::Id::new(("card", true, "dabai-pet-touch")),
            egui::Id::new(("card", true, ("quota-pin", "Codex"))),
            egui::Id::new(("card", true, ("quota-pin", "WorkBuddy"))),
            egui::Id::new(("card", true, "jimeng-pin")),
            egui::Id::new(("card", true, ("wireless-resident", "fixture-mouse"))),
            egui::Id::new(("card", true, "payroll-pin")),
        ];
        let mut anchors = None;
        for i in 0..80 + balances.len() {
            if i >= 80 {
                let next = balances[i - 80];
                h.app.dabai.jimeng.balance = Some(next);
                let wallet=crate::quota::workbuddy::parse(&serde_json::json!({"code":0,"data":{"Packages":[{"CycleRemainCapacity":next}]}})).unwrap();
                h.app.quota.rows.insert("WorkBuddy".into(), Ok(wallet));
                let percent = [99, 100, 98, 42, 7, 1, 83][i - 80];
                mouse.battery = Some(percent);
                mouse.reading = Some(BatteryReading::new(
                    percent,
                    BatterySource::Gatt,
                    std::time::Instant::now(),
                    Some(true),
                ));
            }
            let t = i as f64 / 60.;
            let mut raw = egui::RawInput {
                screen_rect: Some(win),
                time: Some(t),
                ..Default::default()
            };
            raw.viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            let env = Env {
                t,
                clock: "18:05:12".into(),
                today: "2026-12-02".into(),
                bt: vec![mouse.clone()],
                bt_ready: true,
                ..Default::default()
            };
            let frame = h.ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        rect = h.app.frame(ui, win, &env).hit;
                    });
            });
            pixels.update_textures(&frame.textures_delta);
            #[cfg(windows)]
            if let Some(gpu) = gpu.as_mut() {
                gpu.upload(&frame.textures_delta);
            }
            if i == 79 {
                let jobs = h.ctx.tessellate(frame.shapes, scale);
                pixels.draw(&jobs, scale);
                #[cfg(windows)]
                if let Some(gpu) = gpu.as_mut() {
                    native_image = Some(gpu.read(&jobs, pixels.w as u32, pixels.h as u32, scale));
                }
            }
            if i >= 79 {
                let targets = hits.map(|hit| {
                    let target = h
                        .ctx
                        .read_response(hit)
                        .expect("resident click target")
                        .interact_rect;
                    (
                        (target.center().x * scale).round() as i32,
                        (target.width() * scale).round() as i32,
                    )
                });
                assert!(
                    targets.windows(2).all(|pair| pair[0].0 < pair[1].0),
                    "custom order must govern painted targets"
                );
                let positions = (h.app.resident.target.x.clone(), targets);
                if let Some(first) = &anchors {
                    assert_eq!(
                        first, &positions,
                        "changing a number shifted a neighbour @ {scale}"
                    );
                } else {
                    anchors = Some(positions);
                }
            }
        }
        let mut bytes = Vec::new();
        pixels.to_rgba8(&mut bytes);
        let image = native_image.unwrap_or_else(|| {
            image::RgbaImage::from_raw(pixels.w as u32, pixels.h as u32, bytes).unwrap()
        });
        if let Some(dir) = std::env::var_os("CAPSULE_DESK_SHOTS") {
            let p = std::path::Path::new(&dir)
                .join(format!("resident-spacing-{}.png", (scale * 100.) as u32));
            image::imageops::crop_imm(&image, 0, 0, image.width(), (52. * scale) as u32)
                .to_image()
                .save(p)
                .unwrap();
        }
        let slots = [
            bar::PET,
            bar::QUOTA,
            bar::quota_slot(1),
            bar::quota_slot(2),
            bar::BLUETOOTH,
            bar::PAYROLL,
            bar::CLOCK,
        ];
        let layout = h.app.resident.current();
        let centers: Vec<_> = slots
            .iter()
            .map(|&n| rect.center().x + layout.x[n].expect("visible item") * h.app.resident_fit())
            .collect();
        let fit = h.app.resident_fit();
        let boundary = |i: usize| {
            (centers[i] + 0.5 * layout.widths[slots[i]] * fit + centers[i + 1]
                - 0.5 * layout.widths[slots[i + 1]] * fit)
                * 0.5
        };
        let mut visible = Vec::new();
        for i in 0..centers.len() {
            let left = if i == 0 {
                rect.left() + 7.
            } else {
                boundary(i - 1)
            };
            let right = if i + 1 == centers.len() {
                rect.right() - 7.
            } else {
                boundary(i)
            };
            let mut ink = Rect::NOTHING;
            for y in
                ((rect.center().y - 10.) * scale) as u32..=((rect.center().y + 10.) * scale) as u32
            {
                for x in (left * scale).round() as u32..(right * scale).round() as u32 {
                    let [red, green, blue, _] = image.get_pixel(x, y).0;
                    if red.max(green).max(blue) > 136 {
                        ink.extend_with(egui::pos2(x as f32, y as f32));
                    }
                }
            }
            assert!(
                ink.is_positive(),
                "missing painted slot {i} @ {scale} in {rect:?}"
            );
            visible.push(ink);
        }
        let mut gaps: Vec<_> = visible
            .windows(2)
            .map(|p| (p[1].left() - p[0].right() - 1.) as i32)
            .collect();
        // The eyes can look away from the edge of their fixed slot. The wireless
        // readout also reserves the third digit of 100% while showing 71%.
        // Neither intentional blank belongs to the following module.
        for i in [0, 4] {
            let end = (centers[i] + 0.5 * layout.widths[slots[i]] * fit) * scale;
            let blank = (end - 1. - visible[i].right()).round().max(0.);
            let limit = if i == 0 { layout.widths[bar::PET] * 0.5 }
                else { crate::paint::resident_width(&h.ctx, "0") + 2. };
            assert!(blank <= limit * scale + 1., "unexpected unused slot width {blank}");
            gaps[i] -= blank as i32;
        }
        let midlines: Vec<_> = visible.iter().map(|v| v.center().y).collect();
        eprintln!("{}% gaps={gaps:?} centers={midlines:?}", scale * 100.);
        let lo = *gaps.iter().min().unwrap() as f32;
        let hi = *gaps.iter().max().unwrap() as f32;
        assert!(
            // Pixel centres on either side of a fractional layout edge round independently.
            lo + 1. >= bar::GROUP_GAP * scale && hi <= 15. * scale + 1. && hi - lo <= 2.5 * scale + 1.,
            "painted inter-group spacing {gaps:?} @ {scale}"
        );
        let top = midlines.iter().copied().fold(f32::INFINITY, f32::min);
        let bottom = midlines.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        assert!(
            bottom - top <= 1.5 * scale + 0.5,
            "painted centerlines {midlines:?} @ {scale}"
        );
    }
}
