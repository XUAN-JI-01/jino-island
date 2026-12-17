use super::*;

#[test]
fn fluent_settings_keyboard_navigation_and_rendered_themes() {
    use crate::settings_theme::{windows_colors, ContrastColors, SettingsTheme};
    use crate::preview_raster::Raster;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    for (mode, width, height) in [("dark", 900, 700), ("light", 600, 450), ("contrast", 760, 600)] {
        let mut h = H::new();
        let size = egui::vec2(width as f32, height as f32);
        let mut raster = Raster::new(width, height);
        let mut colors = windows_colors(&h.ctx);
        if mode == "contrast" {
            colors.contrast = Some(ContrastColors {
                surface: egui::Color32::from_rgb(28, 30, 49),
                text: egui::Color32::from_rgb(250, 246, 211),
                highlight: egui::Color32::from_rgb(240, 192, 106),
                on_highlight: egui::Color32::BLACK,
            });
        }
        h.app.settings.settings_theme = if mode == "light" { SettingsTheme::Light } else { SettingsTheme::Dark };
        h.app.settings_tab = 2;
        h.app.open_settings();
        h.ctx.set_embed_viewports(false);
        let mut draw = |h: &mut H, events: Vec<egui::Event>, modifiers: egui::Modifiers, file: Option<&str>| {
            let capture = std::sync::Arc::new(Mutex::new(None));
            let child = capture.clone();
            egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
                let id = viewport.ids.this;
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("dabai-personalization"), (std::time::Instant::now(), colors)));
                let raw = egui::RawInput {
                    viewport_id: id, screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    viewports: std::iter::once((id, egui::ViewportInfo { native_pixels_per_point: Some(1.0), ..Default::default() })).collect(),
                    events: events.clone(), modifiers, focused: true, ..Default::default()
                };
                *child.lock().unwrap() = Some(ctx.run(raw, |ctx| (viewport.viewport_ui_cb)(ctx)));
            });
            let outer = h.ctx.run(Default::default(), |ctx| h.app.settings_ui(ctx, false));
            raster.update_textures(&outer.textures_delta);
            let out = capture.lock().unwrap().take().unwrap();
            raster.update_textures(&out.textures_delta);
            if let (Some(file), Some(dir)) = (file, std::env::var_os("CAPSULE_DESK_SHOTS")) {
                let atlas = h.ctx.fonts(|f| f.image());
                raster.update_textures(&egui::TexturesDelta { set: vec![(egui::TextureId::Managed(0), egui::epaint::ImageDelta::full(atlas, egui::TextureOptions::LINEAR))], free: vec![] });
                raster.buf.fill([0.; 4]);
                raster.draw(&h.ctx.tessellate(out.shapes.clone(), 1.0), 1.0);
                let mut pixels = Vec::new();
                raster.to_rgba8(&mut pixels);
                image::save_buffer(std::path::Path::new(&dir).join(file), &pixels, width as u32, height as u32, image::ColorType::Rgba8).unwrap();
            }
            out
        };
        let none = egui::Modifiers::NONE;
        for _ in 0..3 { draw(&mut h, vec![], none, None); }
        let out = draw(&mut h, vec![], none, Some(&format!("v30-settings-{mode}.png")));
        let visible = |out: &egui::FullOutput, label: &str| out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()==label && s.clip_rect.contains_rect(t.visual_bounding_rect())));
        assert!(visible(&out, crate::tr!("查找设置", "Find a setting")));
        let hint=out.shapes.iter().find_map(|s|match &s.shape {
            egui::Shape::Text(t) if t.galley.text()==crate::tr!("查找设置","Find a setting")=>Some(t.visual_bounding_rect()),
            _=>None,
        }).unwrap();
        let field=out.shapes.iter().find_map(|s|match &s.shape {
            egui::Shape::Rect(r) if r.rect.contains_rect(hint) && r.rect.height()<=38. && r.rect.width()>160.=>Some(r.rect),
            _=>None,
        }).expect("search field");
        assert!((field.center().y-hint.center().y).abs()<=1.,"{hint:?} {field:?}");
        if mode!="contrast" {
            for (tab,name) in [(crate::extras::SETTINGS_TAB_DOCK,"dock"),(0,"general")]{
                h.app.settings_tab=tab;
                for _ in 0..4 {draw(&mut h,vec![],none,None);}
                let frame=draw(&mut h,vec![],none,Some(&format!("jino-{name}-{mode}.png")));
                assert!(visible(&frame,crate::extras::settings_tab_group_for_tests(tab)));
                if tab==crate::extras::SETTINGS_TAB_DOCK {assert!(visible(&frame,crate::tr!("显示悬浮任务栏","Show floating dock")));}
            }
            h.app.settings_tab=2;
            draw(&mut h,vec![],none,None);
        }
        let ctrl = egui::Modifiers::CTRL;
        draw(&mut h, vec![key(egui::Key::F, ctrl)], ctrl, None);
        let results = draw(&mut h, vec![egui::Event::Text("即梦".into())], none, (mode=="dark").then_some("v30-settings-search.png"));
        assert!(visible(&results, crate::tr!("搜索结果", "Search results")));
        draw(&mut h, vec![key(egui::Key::Enter, none)], none, None);
        assert_eq!(h.app.settings_tab, 11);
        let alt = egui::Modifiers::ALT;
        draw(&mut h, vec![key(egui::Key::ArrowLeft, alt)], alt, None);
        assert_eq!(h.app.settings_tab, 2);
    }
}

#[test]
fn interface_language_switches_and_survives_restart() {
    use crate::locale::Language;
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let path = crate::model::config_dir().join("settings.txt");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "pet=0\n").unwrap();
    assert_eq!(crate::model::Settings::load().language, Language::Chinese);
    std::fs::write(&path, "language=unknown\n").unwrap();
    assert_eq!(crate::model::Settings::load().language, Language::Chinese);

    h.app.alert("待办到时间了", "阅读邮件", crate::app::TODO_PAGE, false);
    let reminder = h.app.history.front().unwrap().clone();
    let external = crate::extras::Alert {
        source: crate::extras::AlertSource::External("test.app".into()),
        ..reminder.clone()
    };
    assert_eq!(reminder.display_title(), "待办到时间了");
    h.app.open_settings();
    h.ctx.set_embed_viewports(false);
    let output = std::sync::Arc::new(Mutex::new(None));
    let capture = output.clone();
    let events = std::sync::Arc::new(Mutex::new(Vec::new()));
    let input = events.clone();
    egui::Context::set_immediate_viewport_renderer(move |ctx, mut viewport| {
        let id = viewport.ids.this;
        let raw = egui::RawInput {
            viewport_id: id,
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(600.0, 450.0))),
            viewports: std::iter::once((id, egui::ViewportInfo::default())).collect(),
            events: std::mem::take(&mut *input.lock().unwrap()),
            ..Default::default()
        };
        *capture.lock().unwrap() = Some(ctx.run(raw, |ctx| (viewport.viewport_ui_cb)(ctx)));
    });
    let frame = |h: &mut H| {
        let _ = h.ctx.run(Default::default(), |ctx| h.app.settings_ui(ctx, false));
        output.lock().unwrap().take().unwrap()
    };
    let label = |frame: &egui::FullOutput, text: &str| {
        frame.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(t) if t.galley.text() == text
                && shape.clip_rect.contains_rect(t.visual_bounding_rect()) => Some(t.visual_bounding_rect().center()),
            _ => None,
        })
    };
    let _ = frame(&mut h);
    let chinese = frame(&mut h);
    assert!(label(&chinese, "界面语言").is_some());
    let click = |h: &mut H, pos| {
        for pressed in [true, false] {
            *events.lock().unwrap() = vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE },
            ];
            let _ = frame(h);
        }
        frame(h)
    };
    let english = click(&mut h, label(&chinese, "English").unwrap());
    assert!(label(&english, "Language").is_some());
    assert!(label(&english, "General").is_some());
    assert_eq!(h.app.navigation_page_name(crate::app::MUSIC_PAGE), "Music");
    assert_eq!(reminder.display_title(), "Task Due");
    assert_eq!(reminder.display_body(), "阅读邮件");
    assert_eq!(external.display_title(), "待办到时间了");
    assert_eq!(external.display_body(), "阅读邮件");
    assert_eq!(crate::model::Settings::load().language, Language::English);
    let restarted = App::new(&egui::Context::default(), Options { fetch_lyrics: false, pet_idle: 1e9 });
    assert_eq!(restarted.navigation_page_name(crate::app::MUSIC_PAGE), "Music");

    let chinese = click(&mut h, label(&english, "简体中文").unwrap());
    assert!(label(&chinese, "界面语言").is_some());
    assert_eq!(reminder.display_title(), "待办到时间了");
    assert_eq!(crate::model::Settings::load().language, Language::Chinese);
}

/// 旧版「新邮件提醒」关着的用户：升级后邮箱模块关闭，内部开关恢复为开，不会突然开始收信。
#[test]
fn merged_mail_switch_migrates_old_off_to_module_off(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();h.frame(vec![]);
    h.app.settings.visible_pages[crate::app::MAIL_PAGE]=true;h.app.settings.mail_enabled=false;
    assert!(!h.app.mail_active());
    h.app.migrate_merged_switches();
    assert!(!h.app.settings.visible_pages[crate::app::MAIL_PAGE],"旧的新邮件提醒关闭，迁移为邮箱模块关闭");
    assert!(h.app.settings.mail_enabled,"内部开关恢复为开，以后只由模块开关控制");
    assert!(!h.app.mail_active(),"迁移前后都不收信");
    assert!(crate::model::Settings::load().mail_enabled,"迁移结果要保存");
    h.app.set_page_visible(crate::app::MAIL_PAGE,true);
    assert!(h.app.mail_active(),"重新打开模块即恢复收信，不再需要第二个开关");
}

#[test]
fn merged_quota_switch_migrates_old_off_to_module_off(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();h.frame(vec![]);
    h.app.settings.visible_pages[crate::app::QUOTA_PAGE]=true;h.app.quota.config.enabled=false;
    h.app.migrate_merged_switches();
    assert!(!h.app.settings.visible_pages[crate::app::QUOTA_PAGE]);
    assert!(h.app.quota.config.enabled);
    assert!(!h.app.quota_active());
}

/// 已经开着的用户不受影响。
#[test]
fn merged_switches_keep_enabled_users_unchanged(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();h.frame(vec![]);
    let pages=h.app.settings.visible_pages;
    h.app.settings.mail_enabled=true;h.app.quota.config.enabled=true;
    h.app.migrate_merged_switches();
    assert_eq!(h.app.settings.visible_pages,pages);
    assert!(h.app.settings.mail_enabled && h.app.quota.config.enabled);
}

/// 只剩邮箱一个页面时模块关不掉：保持原来的“页面在、不收信”，不改变行为。
#[test]
fn merged_mail_switch_keeps_last_page_behavior(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());let mut h=H::new();h.frame(vec![]);
    h.app.settings.visible_pages=[false;12];h.app.settings.visible_pages[crate::app::MAIL_PAGE]=true;
    h.app.settings.mail_enabled=false;
    h.app.migrate_merged_switches();
    assert!(h.app.settings.visible_pages[crate::app::MAIL_PAGE]);
    assert!(!h.app.settings.mail_enabled,"关不掉模块时保留旧的内部开关");
    assert!(!h.app.mail_active());
}

/// 旧的分页序号（岛上入口、更新提示等按序号跳转）仍能打开合并后的页面，每个序号只属于一个侧栏项。
#[test]
fn settings_old_tab_numbers_open_merged_pages(){
    use crate::extras::settings_tab_group_for_tests as group;
    assert_eq!(group(2),"专注");assert_eq!(group(3),"健康");
    assert_eq!(group(crate::extras::SETTINGS_TAB_HOME),"主页");
    assert_eq!(group(4),"待办");assert_eq!(group(5),"中转站");
    assert_eq!(group(crate::extras::SETTINGS_TAB_CLIPBOARD),"剪贴板");
    assert_eq!(group(6),"消息提醒");assert_eq!(group(7),"消息提醒");assert_eq!(group(8),"日程");
    assert_eq!(group(0),"通用");assert_eq!(group(13),"外观");assert_eq!(group(14),"位置");
    assert_eq!(group(10),"灵动岛");assert_eq!(group(9),"关于");
}

#[test]
fn focus_and_health_have_independent_settings_controls_and_routes() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.ctx.set_embed_viewports(false);
    h.app.settings.focus_minutes = 47;
    h.app.settings.sit_minutes = 64;
    h.app.open_feature_settings(crate::app::FOCUS_PAGE);
    for _ in 0..3 { draw_page_management(&mut h, vec![]); }
    assert_eq!(h.app.settings_tab, 2);
    let visible = |h: &H, label: &str| page_management_text_rects(h, label).next().is_some();
    assert!(visible(&h, "番茄钟与休息计时") && visible(&h, "47 分钟"));
    assert!(!visible(&h, "喝水提醒") && !visible(&h, "久坐提醒"));
    let health = page_management_text_rects(&h, "健康").find(|r| r.left()<190.0).unwrap().center();
    click_page_management(&mut h, health);
    draw_page_management(&mut h, vec![]);
    assert_eq!(h.app.settings_tab, 3);
    assert!(visible(&h, "喝水提醒") && visible(&h, "久坐提醒"));
    assert!(!visible(&h, "番茄钟与休息计时") && !visible(&h, "47 分钟"));
    h.app.settings_open = false;
    h.app.open_feature_settings(crate::app::WATER_PAGE);
    assert!(h.app.settings_open && h.app.settings_tab == 3);
    assert_eq!((h.app.settings.focus_minutes, h.app.settings.sit_minutes), (47,64));
}

fn shortcut_grip(h: &H, label: &str) -> Pos2 {
    let title = page_management_text_rects(h, label).next().expect(label);
    let dots: Vec<_> = h.shapes.iter().filter_map(|shape| match &shape.shape {
        egui::Shape::Circle(dot) if (dot.radius - 1.25).abs() < 0.05
            && (26.0..74.0).contains(&(title.left() - dot.center.x)) // 26 pt app icon between the grip and title
            && (title.center().y - dot.center.y).abs() < 24.0
            && shape.clip_rect.contains(dot.center) => Some(dot.center),
        _ => None,
    }).collect();
    assert_eq!(dots.len(), 6, "{label} should have six grip dots to the left of its name");
    dots[0]
}

fn shortcut_pointer_button(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, pressed, button: egui::PointerButton::Primary, modifiers: Default::default() }
}

fn begin_shortcut_drag(h: &mut H, from: Pos2, to: Pos2) {
    draw_page_management(h, vec![egui::Event::PointerMoved(from), shortcut_pointer_button(from, true)]);
    draw_page_management(h, vec![egui::Event::PointerMoved(to)]);
}

#[test]
fn home_shortcut_settings_gear_edit_order_remove_and_reopen() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.settings.dabai.auto_edge = false;
    h.app.settings.island_shape = crate::model::IslandShape::Pill;
    for _ in 0..75 { h.frame(vec![]); }
    let face = h.region.center() + egui::vec2(h.app.resident.position(crate::bar_layout::PET), 0.0);
    h.hover(face, 1.5);
    assert!(h.app.open && h.app.desk.view == crate::capsule_desk::View::Home);
    h.app.forced_open_until = h.t + 15.0;
    h.hover(H::local(310.0,74.0), 0.4);
    let gear = h.ctx.read_response(egui::Id::new(("card",true,"desk-settings"))).unwrap().rect.center();
    h.hover(gear, 0.25);
    h.click(gear);
    assert!(h.app.settings_open, "gear at {gear:?}, shell {:?}, view {:?}",h.region,h.app.desk.view);
    assert_eq!(h.app.settings_tab, crate::extras::SETTINGS_TAB_HOME);
    assert_eq!(h.app.desk.view, crate::capsule_desk::View::Home);
    let target = std::env::temp_dir().join("Sketch.LNK");
    let other = std::env::temp_dir().join("another folder").join("Sketch.LNK");
    h.app.settings.dabai.home_apps.clear();
    h.app.add_home_shortcuts(vec![target.clone(), target.clone(), target.with_extension("txt"), other.clone()]);
    assert_eq!(h.app.settings.dabai.home_apps.len(), 2);
    h.app.settings.dabai.home_apps[1].label = "便笺".into();
    h.ctx.set_embed_viewports(false);
    for _ in 0..3 { draw_page_management(&mut h, vec![]); }
    let controls: Vec<_> = page_management_text_rects(&h, "\u{e74d}")
        .chain(page_management_text_rects(&h, "×")).collect();
    assert_eq!(controls.len(), 2);
    assert!((controls[0].right()-controls[1].right()).abs()<1.0, "Shortcut row actions should share a right edge");
    for arrow in ["\u{e74a}", "\u{e74b}", "↑", "↓"] {
        assert!(page_management_text_rects(&h, arrow).next().is_none());
    }
    for (row, (name, path)) in [("Sketch", &target), ("便笺", &other)].into_iter().enumerate() {
        let filename=path.to_string_lossy();
        assert!(!h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
            if t.galley.text().contains(filename.as_ref()))), "Paths should stay out of the resting row");
        let text=page_management_text_rects(&h,name).next().unwrap();
        assert!(text.right()<controls[row].left());
        for _ in 0..45 {
            draw_page_management(&mut h,vec![egui::Event::PointerMoved(text.center())]);
        }
        assert!(h.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t)
            if t.galley.text().contains(filename.as_ref()))), "The hovered shortcut must expose its full path");
        for _ in 0..12 { draw_page_management(&mut h,vec![egui::Event::PointerGone]); }
    }
    let click_action = |h: &mut H, glyph: &str, fallback: &str, row: usize| {
        let pos = page_management_text_rects(h, glyph).nth(row)
            .or_else(||page_management_text_rects(h, fallback).nth(row)).unwrap().center();
        click_page_management(h, pos);
        draw_page_management(h, vec![]);
    };
    let title = page_management_text_rects(&h, "Sketch").next().unwrap().center();
    let to = page_management_text_rects(&h, "便笺").next().unwrap().center();
    begin_shortcut_drag(&mut h, title, to);
    draw_page_management(&mut h, vec![shortcut_pointer_button(to, false)]);
    assert_eq!(h.app.settings.dabai.home_apps[0].target, target, "only the grip starts a reorder");
    let from = shortcut_grip(&h, "Sketch");
    begin_shortcut_drag(&mut h, from, to);
    assert_eq!(h.app.settings.dabai.home_apps[0].target, target);
    draw_page_management(&mut h, vec![shortcut_pointer_button(to, false)]);
    assert_eq!(h.app.settings.dabai.home_apps[0].target, other);
    assert_eq!(crate::model::Settings::load().dabai.home_apps[0].target, other);
    h.frame(vec![]);
    let [first,second]=[0usize,1].map(|i|h.ctx.read_response(egui::Id::new(("card",true,("home-app",i)))).unwrap().interact_rect);
    assert!(["便笺","Sketch"].iter().all(|name|page_management_text_rects(&h,name).next().is_none()));
    assert!(first.right() < second.left(), "Home should show the saved order immediately");
    draw_page_management(&mut h, vec![]);
    click_action(&mut h, "\u{e70f}", "✎", 0);
    let key = |key, modifiers| egui::Event::Key {key, physical_key:None, pressed:true, repeat:false, modifiers};
    draw_page_management(&mut h, vec![key(egui::Key::A,egui::Modifiers::COMMAND), egui::Event::Text("写作".into())]);
    draw_page_management(&mut h, vec![key(egui::Key::Enter,egui::Modifiers::NONE)]);
    draw_page_management(&mut h, vec![]);
    assert_eq!(h.app.settings.dabai.home_apps[0].label, "写作");
    click_action(&mut h, "\u{e74d}", "×", 1);
    let stored = crate::model::Settings::load().dabai.home_apps;
    assert_eq!(stored.len(), 1);
    assert_eq!((&stored[0].target, stored[0].label.as_str()), (&other, "写作"));
    h.app.settings_open = false;
    for _ in 0..3 { h.frame(vec![]); }
    h.click_card_control(("home-app",0usize));
    assert!(h.cmds.iter().any(|c|matches!(c,crate::app::Cmd::Open(path) if path==&other)));
    h.app.settings.dabai.home_apps.clear();
    h.frame(vec![]);
    h.click_text("＋ 添加快捷应用");
    assert!(h.app.settings_open && h.app.settings_tab == crate::extras::SETTINGS_TAB_HOME);
}

#[test]
fn home_shortcut_drag_cancels_and_reorders_across_offscreen_rows() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let names: Vec<_> = (0..36).map(|n| format!("应用{n:02}")).collect();
    let paths: Vec<_> = names.iter().map(|name| std::env::temp_dir().join(format!("{name}.lnk"))).collect();
    h.app.settings.dabai.home_apps.clear();
    h.app.add_home_shortcuts(paths.clone());
    h.app.settings.save();
    h.app.open_home_shortcut_settings();
    h.ctx.set_embed_viewports(false);
    for _ in 0..3 { draw_page_management(&mut h, vec![]); }
    let targets = |apps: &[crate::island_home::Shortcut]| apps.iter().map(|app| app.target.clone()).collect::<Vec<_>>();
    let from = shortcut_grip(&h, &names[6]);
    let to = page_management_text_rects(&h, &names[1]).next().unwrap().center();
    begin_shortcut_drag(&mut h, from, to);
    draw_page_management(&mut h, vec![egui::Event::Key {
        key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default(),
    }]);
    draw_page_management(&mut h, vec![shortcut_pointer_button(to, false)]);
    assert_eq!(targets(&h.app.settings.dabai.home_apps), paths);
    begin_shortcut_drag(&mut h, from, to);
    let outside = egui::pos2(12.0, to.y);
    draw_page_management(&mut h, vec![egui::Event::PointerMoved(outside), shortcut_pointer_button(outside, false)]);
    assert_eq!(targets(&h.app.settings.dabai.home_apps), paths);
    assert_eq!(targets(&crate::model::Settings::load().dabai.home_apps), paths);

    begin_shortcut_drag(&mut h, from, to);
    draw_page_management(&mut h, vec![shortcut_pointer_button(to, false)]);
    let mut expected = paths;
    let moved = expected.remove(6);
    expected.insert(1, moved);
    assert_eq!(targets(&h.app.settings.dabai.home_apps), expected);
    assert_eq!(targets(&crate::model::Settings::load().dabai.home_apps), expected);
    draw_page_management(&mut h, vec![]);

    let first_hidden = names.iter().position(|name| page_management_text_rects(&h, name).next().is_none()).unwrap();
    let target_index = first_hidden + 2;
    let target_name = &names[target_index];
    let clip = h.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(t) if t.galley.text() == names[0] => Some(shape.clip_rect),
        _ => None,
    }).unwrap();
    let start = shortcut_grip(&h, &names[0]);
    let edge = egui::pos2(start.x, clip.bottom() - 5.0);
    begin_shortcut_drag(&mut h, start, edge);
    let mut destination = None;
    for _ in 0..120 {
        draw_page_management(&mut h, vec![]);
        destination = page_management_text_rects(&h, target_name).next()
            .filter(|rect| rect.bottom() < clip.bottom() - 28.0).map(|rect| rect.center());
        if destination.is_some() { break; }
    }
    let destination = destination.expect("holding the shortcut grip at the edge should reveal later apps");
    assert_eq!(targets(&h.app.settings.dabai.home_apps), expected);
    draw_page_management(&mut h, vec![egui::Event::PointerMoved(destination)]);
    draw_page_management(&mut h, vec![shortcut_pointer_button(destination, false)]);
    let moved = expected.remove(0);
    expected.insert(target_index, moved);
    assert_eq!(targets(&h.app.settings.dabai.home_apps), expected);
    assert_eq!(targets(&crate::model::Settings::load().dabai.home_apps), expected);
}

#[test]
fn home_shortcut_focused_grip_reorders_with_alt_arrows() {
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    let paths = ["甲", "乙", "丙"].map(|name| std::env::temp_dir().join(format!("{name}.lnk")));
    h.app.settings.dabai.home_apps.clear();
    h.app.add_home_shortcuts(paths.to_vec());
    h.app.open_home_shortcut_settings();
    h.ctx.set_embed_viewports(false);
    for _ in 0..3 { draw_page_management(&mut h, vec![]); }
    let key = |h: &mut H, key, modifiers| {
        for pressed in [true, false] {
            draw_page_management(h, vec![egui::Event::Key {
                key, physical_key: None, pressed, repeat: false, modifiers,
            }]);
        }
    };
    let focused = |h: &H| {
        let dot = shortcut_grip(h, "乙");
        h.shapes.iter().any(|shape| matches!(&shape.shape, egui::Shape::Rect(r)
            if r.rect.contains(dot) && r.stroke.width > 0.0 && r.rect.size() == egui::vec2(22.0, 32.0)))
    };
    for _ in 0..64 {
        key(&mut h, egui::Key::Tab, egui::Modifiers::NONE);
        if focused(&h) { break; }
    }
    assert!(focused(&h), "Tab should put visible focus on the shortcut grip");
    for (arrow, expected) in [
        (egui::Key::ArrowDown, [0, 2, 1]), (egui::Key::ArrowDown, [0, 2, 1]),
        (egui::Key::ArrowUp, [0, 1, 2]), (egui::Key::ArrowUp, [1, 0, 2]),
        (egui::Key::ArrowUp, [1, 0, 2]),
    ] {
        key(&mut h, arrow, egui::Modifiers::ALT);
        let expected = expected.map(|index: usize| &paths[index]);
        let saved = crate::model::Settings::load().dabai.home_apps;
        assert!(h.app.settings.dabai.home_apps.iter().map(|app| &app.target).eq(expected));
        assert!(saved.iter().map(|app| &app.target).eq(expected));
        assert!(focused(&h), "focus should follow the moved app, including at the list bounds");
    }
    key(&mut h, egui::Key::Tab, egui::Modifiers::NONE);
    assert!(!focused(&h));
    key(&mut h, egui::Key::ArrowDown, egui::Modifiers::ALT);
    assert_eq!(h.app.settings.dabai.home_apps[0].target, paths[1], "a different control has focus");
}

/// 每个分页都能正常绘制（含功能关闭时的提示），不会因为挪动布局而崩溃。
#[test]
fn settings_every_tab_renders_with_modules_on_and_off(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    for on in [true,false] {
        let mut h=H::new();h.app.open_settings();h.ctx.set_embed_viewports(true);
        if !on {for page in 0..9 {if page!=crate::app::MUSIC_PAGE {h.app.settings.visible_pages[page]=false;}}}
        if on {h.app.set_page_visible(crate::app::PERFORMANCE_PAGE,true);}
        for tab in (0..=16).chain([19, 20, crate::extras::SETTINGS_TAB_HOME, crate::extras::SETTINGS_TAB_PRIVACY, crate::extras::SETTINGS_TAB_MARKET, crate::extras::SETTINGS_TAB_DOCK,crate::extras::SETTINGS_TAB_CLIPBOARD]) {
            h.app.settings_tab=tab;
            for _ in 0..2 {let _=h.ctx.run(egui::RawInput::default(),|ctx|h.app.settings_ui(ctx,false));}
            assert_eq!(h.app.settings_tab,if tab==7 {6}else{tab},"旧邮箱入口应合并到通知来源，其他分页应保持不变 {tab}");
        }
    }
}

#[test]
fn privacy_route_edits_colors_keeps_unread_independent_and_persists() {
    use crate::dabai::IndicatorColors;
    use crate::extras::{SETTINGS_TAB_POSITION, SETTINGS_TAB_PRIVACY};
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.open_settings();
    h.ctx.set_embed_viewports(false);
    h.app.settings_tab = SETTINGS_TAB_POSITION;
    for _ in 0..3 { draw_page_management(&mut h, vec![]); }
    assert!(page_management_text_rects(&h, "权限指示点").next().is_none());
    let entry = page_management_text_rects(&h, "隐私指示").find(|r| r.left() < 190.0).unwrap();
    click_page_management(&mut h, entry.center());
    draw_page_management(&mut h, vec![]);
    assert_eq!(h.app.settings_tab, SETTINGS_TAB_PRIVACY);
    let content = |h: &H, label: &str| page_management_text_rects(h,label)
        .find(|r| r.left() > 190.0).unwrap_or_else(|| panic!("missing privacy control {label}"));
    let toggle = |h: &H, label: &str| {
        let y = content(h, label).center().y;
        h.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.size()==egui::vec2(40.,20.) && (r.rect.center().y-y).abs()<18. => Some(r.rect),
            _ => None,
        }).min_by(|a,b|(a.center().y-y).abs().total_cmp(&(b.center().y-y).abs())).unwrap().center()
    };
    let orange = content(&h, "橙色").center();
    click_page_management(&mut h, orange);
    draw_page_management(&mut h, vec![]);
    let square = h.shapes.iter().find_map(|s| if let egui::Shape::Mesh(m)=&s.shape {
        let r=m.calc_bounds();
        ((r.width()-205.).abs()<2. && (r.height()-205.).abs()<2.).then_some(r)
    } else { None }).expect("the camera color button opens the RGB picker");
    let original=IndicatorColors::default();
    click_page_management(&mut h, square.lerp_inside(egui::vec2(0.32,0.76)));
    assert_ne!(h.app.settings.dabai.indicator_colors.camera,original.camera);
    assert_eq!(h.app.settings.dabai.indicator_colors.microphone,original.microphone);
    assert_eq!(crate::model::Settings::load().dabai.indicator_colors,h.app.settings.dabai.indicator_colors);
    draw_page_management(&mut h, vec![egui::Event::Key {
        key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    draw_page_management(&mut h,vec![]);
    let master=toggle(&h,"权限指示点");click_page_management(&mut h,master);
    assert!(!h.app.settings.dabai.privacy_lights);
    assert!(h.app.settings.dabai.unread_light && h.app.settings.dabai.camera_light);
    let camera=toggle(&h,"摄像头");click_page_management(&mut h,camera);
    assert!(h.app.settings.dabai.camera_light, "disabled child retains its saved setting");
    let unread=toggle(&h,"未读消息");click_page_management(&mut h,unread);
    let restore=content(&h,"恢复默认颜色").center();click_page_management(&mut h,restore);
    let saved=crate::model::Settings::load().dabai;
    assert!(!saved.unread_light && !saved.privacy_lights && saved.camera_light);
    assert_eq!(saved.indicator_colors, original);
}

#[cfg(windows)]
#[test]
fn privacy_switches_expose_names_values_and_disabled_children_to_windows() {
    use egui::accesskit::{Role, Toggled};
    let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = H::new();
    h.app.settings.dabai.unread_light = true;
    h.app.settings.dabai.privacy_lights = false;
    h.app.settings.dabai.camera_light = true;
    h.app.settings.dabai.mic_light = false;
    h.ctx.enable_accesskit();
    let frame = h.ctx.run(Default::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| h.app.privacy_indicator_settings(ui));
    });
    let tree = frame.platform_output.accesskit_update.expect("Windows accessibility tree");
    for (label, state, disabled) in [
        ("未读消息", Toggled::True, false), ("权限指示点", Toggled::False, false),
        ("摄像头", Toggled::True, true), ("麦克风", Toggled::False, true),
    ] {
        let (_, node) = tree.nodes.iter().find(|(_, node)| node.role() == Role::Switch && node.label() == Some(label))
            .unwrap_or_else(|| panic!("missing named switch {label}"));
        assert_eq!(node.toggled(), Some(state), "{label}");
        assert_eq!(node.is_disabled(), disabled, "{label}");
    }
}

/// 小窗口中间区域可滚动，皮肤市场和关于固定在底部。
#[test]
fn settings_sidebar_keeps_about_visible_at_minimum_height(){
    let _g=ENV_LOCK.lock().unwrap_or_else(|e|e.into_inner());
    let mut h=H::new();h.app.open_settings();h.ctx.set_embed_viewports(false);
    let output=std::sync::Arc::new(Mutex::new(None));let capture=output.clone();
    egui::Context::set_immediate_viewport_renderer(move|ctx,mut viewport|{
        let id=viewport.ids.this;
        let raw=egui::RawInput{viewport_id:id,screen_rect:Some(Rect::from_min_size(Pos2::ZERO,egui::vec2(600.0,450.0))),
            viewports:std::iter::once((id,egui::ViewportInfo::default())).collect(),..Default::default()};
        *capture.lock().unwrap()=Some(ctx.run(raw,|ctx|(viewport.viewport_ui_cb)(ctx)));
    });
    for _ in 0..3 {let _=h.ctx.run(Default::default(),|ctx|h.app.settings_ui(ctx,false));}
    let frame=output.lock().unwrap().take().unwrap();
    for label in ["通用","皮肤市场","关于"] {
        let rect=frame.shapes.iter().find_map(|s|match &s.shape{egui::Shape::Text(t) if t.galley.text()==label && t.pos.x<180.0=>Some(t.visual_bounding_rect()),_=>None})
            .unwrap_or_else(||panic!("侧栏缺少 {label}"));
        assert!(rect.bottom()<=450.0,"{label} 超出窗口底部：{rect:?}");
    }
}
