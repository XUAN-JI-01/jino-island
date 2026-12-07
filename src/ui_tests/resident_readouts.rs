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
