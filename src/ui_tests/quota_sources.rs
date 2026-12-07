use super::*;
use crate::quota::{Config, Provider, QuotaSource};

fn settings_frame(h: &mut H, width: f32, scale: f32, events: Vec<egui::Event>, modifiers: egui::Modifiers) {
    h.t += 0.02;
    let viewport = egui::ViewportInfo { native_pixels_per_point: Some(scale), focused: Some(true), ..Default::default() };
    let raw = egui::RawInput {
        time: Some(h.t), focused: true, modifiers, events,
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(width, 800.0))),
        viewports: [(egui::ViewportId::ROOT, viewport)].into_iter().collect(),
        ..Default::default()
    };
    let out = h.ctx.run(raw, |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| h.app.quota_settings(ui));
    });
    h.shapes = out.shapes;
}

fn grip(h: &H, source: &str) -> egui::Response {
    h.ctx.read_response(egui::Id::new(("quota-source-grip", source))).expect("each visible source has a grip")
}

fn text_bounds(h: &H, text: &str) -> Vec<Rect> {
    h.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect()),
        _ => None,
    }).collect()
}

#[test]
fn settings_grips_align_and_reorder_the_builtin_source_through_all_views() {
    use crate::side_dock::SideItem;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ids = ["@jimeng", "preview-0", "preview-1"];
    for (width, scale) in [(390.0,1.0), (560.0,1.5), (760.0,2.0)] {
        let mut h = H::new();
        h.quota_accounts(2);
        h.app.settings.dabai.jimeng_enabled = true;
        h.app.settings.dabai.jimeng_pinned = true;
        h.app.dabai.jimeng.balance = Some(898.0);
        h.app.dabai.jimeng.last = Some(std::time::Instant::now());
        for _ in 0..3 { settings_frame(&mut h, width, scale, vec![], egui::Modifiers::NONE); }
        let handles = ids.map(|id| grip(&h, id).rect);
        for adjacent in handles.windows(2) {
            assert_eq!(adjacent[0].x_range(), adjacent[1].x_range());
            assert_eq!(adjacent[0].size(), adjacent[1].size());
        }
        assert!(((handles[1].center().y - handles[0].center().y) - (handles[2].center().y - handles[1].center().y)).abs() < 1.0);
        let buttons = text_bounds(&h, "详情");
        assert_eq!(buttons.len(), handles.len());
        assert!(buttons.iter().all(|button| (button.right()-buttons[0].right()).abs() < 1.0/scale));
        let from = handles[0].center();
        let to = handles[2].center();
        let button = |position, down| egui::Event::PointerButton {
            pos: position, pressed: down, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE,
        };
        for events in [
            vec![egui::Event::PointerMoved(from),button(from,true)],
            vec![egui::Event::PointerMoved(from+egui::vec2(9.0,0.0))],
            vec![egui::Event::PointerMoved(to)], vec![button(to,false)], vec![],
        ] { settings_frame(&mut h, width, scale, events, egui::Modifiers::NONE); }
        assert_eq!(h.app.quota.config.jimeng_position, Some(2));
        let focused = grip(&h, "@jimeng").id;
        h.ctx.memory_mut(|memory| memory.request_focus(focused));
        let key = egui::Event::Key { key: egui::Key::ArrowUp, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::ALT };
        settings_frame(&mut h, width, scale, vec![key], egui::Modifiers::ALT);
        let expected = [QuotaSource::Account(0),QuotaSource::Jimeng,QuotaSource::Account(1)];
        assert_eq!(Config::load().jimeng_position, Some(1));
        assert_eq!(h.app.quota_bar_sources(), expected);
        let vertical: Vec<_> = h.app.side_items().into_iter().filter_map(|item| match item {
            SideItem::Quota(index,_) => Some(QuotaSource::Account(index)), SideItem::Jimeng => Some(QuotaSource::Jimeng), _ => None,
        }).collect();
        assert_eq!(vertical, expected);
        // The account tabs on the open card are interactive and ordered identically.
        h.app.show_page(6);
        h.hover(H::local(290.0,55.0), 0.8);
        let tabs = ["quota-account-preview-0","quota-jimeng","quota-account-preview-1"].map(|tab| {
            h.ctx.read_response(egui::Id::new(("card",true,tab))).expect(tab).rect.center().x
        });
        assert!(tabs[0]<tabs[1] && tabs[1]<tabs[2]);
        // The same order must survive rendering the Agent settings' actual controls.
        let out = h.ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| h.app.agent_quota_controls(ui));
        });
        h.shapes = out.shapes;
        let names = ["账号 1","即梦积分","账号 2"].map(|name| text_bounds(&h, name).into_iter().next().expect(name).center().y);
        assert!(names[0]<names[1] && names[1]<names[2]);
    }
}

#[test]
fn failed_refresh_keeps_previous_reading_visibly_dated() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.quota_accounts(1);
    let id = h.app.quota.config.accounts[0].id.clone();
    h.app.quota.config.accounts[0].provider = Provider::Codex;
    h.app.quota_event(crate::quota::Event {
        id: id.clone(), result: Err("fixture offline".into()),
    });
    assert!(h.app.quota.rows[&id].is_ok());
    for _ in 0..3 { settings_frame(&mut h, 750.0, 1.15, vec![], egui::Modifiers::NONE); }
    assert!(!text_bounds(&h, "上次 · 本周 剩余 100%").is_empty());
}

#[test]
fn official_sources_show_only_current_public_actions() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    for provider in [Provider::Doubao, Provider::Gemini, Provider::GrokBot, Provider::Kiro, Provider::Claude, Provider::Kimi] {
        let mut h = H::new();
        h.quota_accounts(1);
        let account = &mut h.app.quota.config.accounts[0];
        account.provider = provider;
        account.alias = provider.display_name().into();
        let id = account.id.clone();
        let url = account.official_usage_page().unwrap();
        h.app.quota.stale.insert(id.clone(), "fixture-old-result".into());
        for _ in 0..3 { settings_frame(&mut h, 620.0, 1.25, vec![], egui::Modifiers::NONE); }
        assert_eq!(text_bounds(&h, "前往官方查看").len(), 1);
        assert!(text_bounds(&h, "fixture-old-result").is_empty());
        let action = text_bounds(&h, "前往官方查看")[0].center();
        for pressed in [true, false] {
            let events=vec![egui::Event::PointerMoved(action), egui::Event::PointerButton {pos:action,button:egui::PointerButton::Primary,pressed,modifiers:Default::default()}];
            settings_frame(&mut h, 620.0, 1.25, events, egui::Modifiers::NONE);
        }
        assert!(h.app.pending.iter().any(|command| matches!(command,crate::app::Cmd::OpenUrl(target) if target==url)));
        h.app.quota.config.selected = id.clone();
        h.app.show_page(6);
        h.hover(H::local(290.0,55.0), 0.8);
        assert!(h.ctx.read_response(egui::Id::new(("card",true,("quota-official",&id)))).is_some());
        assert!(text_bounds(&h,"刷新").is_empty());
        assert!(text_bounds(&h,"fixture-old-result").is_empty());
    }
}
