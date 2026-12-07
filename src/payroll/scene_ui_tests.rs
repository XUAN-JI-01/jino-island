use super::*;
use crate::app::{Cmd, ShiftOccasion};

#[test]
fn both_native_preview_buttons_work_with_switches_off_and_keep_the_schedule() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut host = H::new();
    let saved = host.app.settings.dabai.payroll.clone();
    let mask = serde_json::to_value(&saved).unwrap();
    assert_eq!(mask["lunch_reminder"], false);
    assert_eq!(mask["offwork_fireworks"], false);
    let mut draw = |width: f32, events: Vec<egui::Event>| {
        host.t += 1. / 60.;
        let raw = egui::RawInput {
            focused: true,
            time: Some(host.t),
            events,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 1400.))),
            ..Default::default()
        };
        host.ctx
            .run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| host.app.payroll_settings(ui));
            })
            .shapes
    };
    for width in [320., 614.] {
        for (label, scene) in [
            ("预览午餐", ShiftOccasion::Lunch),
            ("预览烟花", ShiftOccasion::OffWork),
        ] {
            let _ = draw(width, vec![]);
            let shapes = draw(width, vec![]);
            let pos = shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("找不到{label}"));
            assert!((1.0..width - 35.).contains(&pos.x), "预览键不能叠在开关上");
            draw(width, vec![egui::Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                draw(
                    width,
                    vec![egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    }],
                );
            }
            let _ = scene;
        }
    }
    let actual: Vec<_> = host
        .app
        .pending
        .iter()
        .filter_map(|cmd| match cmd {
            Cmd::ShowShiftScene { occasion, .. } => Some(*occasion),
            _ => None,
        })
        .collect();
    assert_eq!(
        actual,
        [
            ShiftOccasion::Lunch,
            ShiftOccasion::OffWork,
            ShiftOccasion::Lunch,
            ShiftOccasion::OffWork
        ]
    );
    assert_eq!(host.app.settings.dabai.payroll, saved);
}
