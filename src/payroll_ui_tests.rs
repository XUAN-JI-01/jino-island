#[test]
fn capsule_desk_payroll_progress_uses_the_full_rail_and_live_dabai() {
    use chrono::{Datelike,Timelike};
    use crate::model::Skin;

    fn text_shapes<'a>(shape: &'a egui::Shape, list: &mut Vec<&'a egui::epaint::TextShape>) {
        match shape {
            egui::Shape::Text(text) => list.push(text),
            egui::Shape::Vec(items) => items.iter().for_each(|item| text_shapes(item, list)),
            _ => {}
        }
    }

    let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.preview_textures = Some(Default::default());
    h.app.settings.island_shape = crate::model::IslandShape::Pill;
    h.app.settings.visible_pages[crate::app::PAYROLL_PAGE] = true;
    h.app.settings.hide_page_arrows = false;
    let mut raster = crate::preview_raster::Raster::new(WIN_W as usize, WIN_H as usize);
    let now = chrono::Local::now();
    let clock = |minutes| (now + chrono::Duration::minutes(minutes)).format("%H:%M").to_string();
    // A completed real shift even when this test runs just after midnight.
    let finished = if now.hour() >= 8 { ("00:00", "08:00") } else { ("16:00", "00:00") };
    for skin in [Skin::GlassDark, Skin::GlassLight, Skin::Classic, Skin::Liquid] {
        h.app.settings.skin = skin;
        for (status, file) in [
            ("上班中", "v301-payroll-working.png"),
            ("休息中", "v301-payroll-break.png"),
            ("已下班", "v301-payroll-done.png"),
            ("休息日", "v301-payroll-0.png"),
        ] {
            let done = status == "已下班";
            let day_off = status == "休息日";
            let mut days = [true; 7];
            let (start, end) = if day_off {
                days = [false; 7];
                days[(now.weekday().num_days_from_monday() as usize + 1) % 7] = true;
                ("09:00".into(), "18:00".into())
            } else if done { (finished.0.into(), finished.1.into()) } else { (clock(-196), clock(204)) };
            let breaks = if status == "休息中" {
                serde_json::json!([{"from": clock(-25), "to": clock(35), "paid": false}])
            } else {
                serde_json::json!([])
            };
            h.app.settings.dabai.payroll = serde_json::from_value(serde_json::json!({
                "monthly": 7300., "start": start, "end": end, "days": days,
                "breaks": breaks, "payday": 15, "remind": false
            })).unwrap();
            h.app.show_page(crate::app::PAYROLL_PAGE);
            let snapshot = match (skin, status) {
                (Skin::GlassDark, _) => file,
                (Skin::GlassLight, "上班中") => "payroll-light-49.png",
                (Skin::Classic, "上班中") => "v301-payroll-classic.png",
                (Skin::Liquid, "上班中") => "v301-payroll-liquid.png",
                (Skin::Liquid, "已下班") => "v301-payroll-100.png",
                _ => "",
            };
            capture_at(&mut h, &mut raster, snapshot, None);
            let mut labels = Vec::new();
            h.shapes.iter().for_each(|entry| text_shapes(&entry.shape, &mut labels));
            let label_rect = |label: &str| labels.iter().rev().find(|t| t.galley.text() == label)
                .unwrap_or_else(|| panic!("missing {label} in {file} / {skin:?}")).visual_bounding_rect();
            let state = label_rect(status);
            assert!((state.center().y - label_rect("今日已赚").center().y).abs() < 2.);
            for label in [if done || day_off { "距离上班" } else { "距离下班" }, "发薪日"] { label_rect(label); }
            let shift_readout = labels.iter().any(|t| t.galley.text().starts_with("班次") && t.galley.text().ends_with('%'));
            assert_eq!(shift_readout, !day_off);
            let target = h.ctx.read_response(egui::Id::new(("card", true, "payroll-dabai"))).unwrap().interact_rect;
            assert!(!target.intersects(state) && target.height() >= 24.);
            if !done && !day_off {
                let rate = labels.iter().rev().find(|t|t.galley.text().starts_with("时薪")).unwrap().visual_bounding_rect();
                let countdown = label_rect("距离下班");
                let payday = label_rect("发薪日");
                assert!((countdown.center().y - rate.center().y).abs() < 1.5);
                assert!((payday.center().y - rate.center().y).abs() < 1.5);
                assert!(countdown.right() < rate.left() && rate.right() < payday.left());
            }
            let rail = h.shapes.iter().filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if (3.0..7.0).contains(&r.rect.height()) && r.rect.width() > 310. => Some(r.rect),
                _ => None,
            }).next().expect("full width progress track");
            assert!((rail.right() - state.right()).abs() < 4.);
            let body = h.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if (37.0..40.0).contains(&r.rect.width()) && r.rect.height() >= 19. &&
                    (r.rect.center().y - rail.center().y).abs() < 0.5 => Some(r.rect),
                _ => None,
            }).expect("the horizontal centerline of Dabai must meet the green rail");
            let card_left = rail.left() - 44.;
            assert!(target.contains_rect(body) && body.left() > card_left && body.right() < card_left + crate::app::PW);
            assert!(target.center().distance(body.center()) < 0.5);
            for arrow_id in ["nav-l", "nav-r"] {
                let arrow = h.ctx.read_response(egui::Id::new(("card", true, arrow_id))).unwrap().interact_rect;
                assert!(!target.intersects(arrow), "the runner must not capture a page arrow");
            }
            let tip = if done { rail.right() } else if day_off { rail.left() } else {
                let fill = h.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if (r.rect.left()-rail.left()).abs()<0.1 &&
                        (r.rect.height()-rail.height()).abs()<0.1 && (25.0..300.0).contains(&r.rect.width()) => Some(r.rect),
                    _ => None,
                }).expect("green completed track");
                fill.right()
            };
            assert!((body.center().x - tip).abs() < 0.2, "the fill tip stays at the body center even at 0/100%");
            let feet = h.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::Rect(r)
                if (4.0..5.0).contains(&r.rect.width()) && r.rect.height() < 2.0 && body.contains_rect(r.rect) &&
                r.rect.top() > body.center().y)).count();
            assert_eq!(feet, 0, "the face must not overlap extra strokes inside the shell");
            let countdown_label = label_rect(if done || day_off { "距离上班" } else { "距离下班" });
            assert!(body.bottom() + 1.0 < countdown_label.top() && target.bottom() <= countdown_label.top() + 0.5,
                "the runner must leave room for the countdown");
        }
    }
}
