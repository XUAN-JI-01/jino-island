use super::{egui, ENV_LOCK, H};
use crate::{
    bt::{Device, DeviceKind},
    paint::{self, Card},
};

#[test]
fn moving_a_device_to_another_slot_keeps_its_own_digits_in_the_resident_row() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.settings.bluetooth_resident_style = 0;
    for (id, level) in [("fixture-mouse", 62), ("fixture-headset", 74)] {
        h.app.wireless_devices.push(Device {
            id: id.into(),
            name: id.into(),
            battery: Some(level),
            connected: true,
            kind: DeviceKind::Mouse,
            ..Default::default()
        });
    }
    let render = |h: &mut H, now, order: [usize; 2], clock| {
        let stage = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(330., 68.));
        let raw = egui::RawInput {
            screen_rect: Some(stage),
            time: Some(now),
            ..Default::default()
        };
        let frame = h.ctx.run(raw, |ctx| {
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    let card = Card::new(ui, egui::pos2(0., 9.), stage);
                    paint::resident_clock(&card, 10., 15., clock);
                    for (center, which) in [120., 240.].into_iter().zip(order) {
                        h.app.draw_resident_device(&card, center, 66., which);
                    }
                });
        });
        frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((
                    t.visual_bounding_rect().center().x,
                    t.galley.text().to_owned(),
                )),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let text_in = |labels: &[(f32, String)], window: std::ops::Range<f32>, value: &str| {
        labels.iter().any(|(x, t)| window.contains(x) && t == value)
    };
    let initial = render(&mut h, 1., [0, 1], "12:11");
    assert!(
        text_in(&initial, 0.0..80., "12:11")
            && text_in(&initial, 80.0..165., "62%")
            && text_in(&initial, 200.0..300., "74%")
    );

    h.app.wireless_devices[0].battery = Some(63);
    let moving = render(&mut h, 1.08, [1, 0], "12:12");
    assert!(
        text_in(&moving, 80.0..165., "74%"),
        "the untouched device must keep its whole label after reordering"
    );
    for glyph in ["2", "3", "%"] {
        assert!(
            text_in(&moving, 200.0..300., glyph),
            "absent transitioning mouse digit {glyph}"
        );
    }
    assert!(
        !text_in(&moving, 200.0..300., "4"),
        "the mouse must never roll from the other device's value"
    );
    assert!(text_in(&moving, 0.0..80., ":") && !text_in(&moving, 0.0..80., "12:12"));

    let settled = render(&mut h, 1.5, [1, 0], "12:12");
    assert!(
        text_in(&settled, 0.0..80., "12:12")
            && text_in(&settled, 80.0..165., "74%")
            && text_in(&settled, 200.0..300., "63%")
    );
}

#[test]
fn points_badge_keeps_settled_and_rolling_ink_inside_the_rim() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let viewport = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(80., 40.));
    let centers = [egui::pos2(23.25, 20.25), egui::pos2(56.25, 20.25)];
    for (index, ppp) in [1., 1.25, 1.5, 1.75, 2.].into_iter().enumerate() {
        let mut h = H::new();
        h.app.quota.config.connect_workbuddy("fixture".into(), "WorkBuddy".into());
        let account = h.app.quota.config.accounts.iter().find(|a| a.provider == crate::quota::Provider::WorkBuddy).unwrap();
        let base = 10. * index as f64;
        let mut raster = crate::preview_raster::Raster::new((80. * ppp) as usize, (40. * ppp) as usize);
        for (step, time, values, labels) in [
            (0, 1., [Some(3_800.), Some(13_900.)], ["3.8k", "13.9k"]),
            (1, 1.1, [Some(99_900.), Some(999_900_000.)], ["99.9k", "999.9M"]),
            (2, 1.18, [Some(99_900.), Some(999_900_000.)], ["99.9k", "999.9M"]),
            (3, 1.6, [Some(99_900.), Some(999_900_000.)], ["99.9k", "999.9M"]),
            (4, 4., [Some(0.), None], ["0", "—"]),
            (5, 7., [Some(f64::MAX), Some(999.9)], ["2e308", "999.9"]),
        ] {
            let mut raw = egui::RawInput { screen_rect: Some(viewport), time: Some(base + time), ..Default::default() };
            raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(ppp);
            let frame = h.ctx.run(raw, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| {
                    let card = Card::new(ui, egui::Pos2::ZERO, viewport);
                    for (i, center) in centers.iter().enumerate() {
                        h.app.draw_points_badge(&card, center.x, center.y, (i == 0).then_some(account), values[i]);
                    }
                });
            });
            let rolling = matches!(step, 1 | 2);
            let mut seen = [0; 2];
            for shape in &frame.shapes {
                let egui::Shape::Text(text) = &shape.shape else { continue };
                let ink = text.visual_bounding_rect();
                let i = usize::from(ink.center().x > 40.);
                if !rolling {
                    assert_eq!(text.galley.text(), labels[i]);
                    assert!(shape.clip_rect.expand(0.001).contains_rect(ink), "clipped stationary label {labels:?} at {ppp}");
                }
                let visible = shape.clip_rect.intersect(ink);
                if !visible.is_positive() { continue; }
                seen[i] += 1;
                for corner in [visible.left_top(), visible.right_top(), visible.left_bottom(), visible.right_bottom()] {
                    assert!(corner.distance(centers[i]) <= 9.01, "{labels:?} at {ppp}, step {step}");
                }
            }
            if !rolling { assert_eq!(seen, [1, 1]); }
            if step == 2 { assert!(seen.iter().all(|&count| count > 1)); }
            raster.update_textures(&frame.textures_delta);
            if step == 0 {
                let meshes = h.ctx.tessellate(frame.shapes, ppp);
                raster.buf.fill([0.07, 0.09, 0.12, 1.]);
                raster.draw(&meshes, ppp);
                if let Some(dir) = std::env::var_os("CAPSULE_DESK_SHOTS") {
                    let mut rgba = Vec::new();
                    raster.to_rgba8(&mut rgba);
                    let path = std::path::Path::new(&dir).join(format!("points-rings-{}.png", (100. * ppp) as u32));
                    image::save_buffer(path, &rgba, raster.w as u32, raster.h as u32, image::ColorType::Rgba8).unwrap();
                }
            }
            raster.free_textures(&frame.textures_delta);
        }
    }
}
